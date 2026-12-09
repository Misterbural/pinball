/**
 * WebAssembly C-ABI Bridge for pinball-wasm (docs/WASM_ABI.md).
 * Manages linear memory UTF-8 marshalling, table package loading,
 * fixed 10 kHz stepping, and snapshot decoding.
 */

export const DT_US = 100;
export const MAX_FRAME_DT_S = 0.033;

export const TABLE_CATALOG = [
  {
    id: 'showcase-reef',
    fallbackLabel: 'Coral Drift (showcase-reef)',
    url: '/tables/showcase-reef/bundle.json',
  },
  {
    id: 'jaws-premium',
    fallbackLabel: 'Greybox Reference (jaws-premium)',
    url: '/tables/jaws-premium/bundle.json',
  },
  {
    id: 'test-bench',
    fallbackLabel: 'Test Bench (test-bench)',
    url: '/tables/test-bench/bundle.json',
  },
];

export class WasmBridgeError extends Error {
  constructor(message, code = 'WASM_ERROR') {
    super(message);
    this.name = 'WasmBridgeError';
    this.code = code;
  }
}

export class WasmSimBridge {
  constructor() {
    this.instance = null;
    this.exports = null;
    this.handle = 0;
    this.wasmReady = false;
    this.currentTable = null;
    this.currentTableId = null;
    this.accumUs = 0;
    this.slowMoScale = 1.0;
    this.paused = false;
    this.encoder = new TextEncoder();
    this.decoder = new TextDecoder();
    this.lastSnapshot = null;
    this.tableMetadataCache = new Map();
  }

  /**
   * Loads /wasm/pinball_wasm.wasm using instantiateStreaming with fetch+ArrayBuffer fallback.
   */
  async initWasm(wasmUrl = '/wasm/pinball_wasm.wasm') {
    let response;
    try {
      response = await fetch(wasmUrl, { cache: 'no-cache' });
    } catch (err) {
      throw new WasmBridgeError(
        `Network error fetching ${wasmUrl}: ${err.message}`,
        'WASM_FETCH_FAILED'
      );
    }

    if (!response.ok) {
      throw new WasmBridgeError(
        `WASM binary not found at ${wasmUrl} (HTTP ${response.status}). Waiting for ffi-godot build to emit clients/web/public/wasm/pinball_wasm.wasm.`,
        'WASM_NOT_FOUND'
      );
    }

    const contentType = (response.headers.get('content-type') || '').toLowerCase();
    let result = null;

    if (
      typeof WebAssembly.instantiateStreaming === 'function' &&
      contentType.includes('application/wasm')
    ) {
      try {
        result = await WebAssembly.instantiateStreaming(Promise.resolve(response), {});
      } catch (streamErr) {
        // Retry below via fresh arrayBuffer fetch if streaming fails
        result = null;
      }
    }

    if (!result) {
      const retryRes = response.bodyUsed
        ? await fetch(wasmUrl, { cache: 'no-cache' })
        : response;
      const bytes = await retryRes.arrayBuffer();
      const header = new Uint8Array(bytes, 0, Math.min(4, bytes.byteLength));
      const isWasmMagic =
        header.length === 4 &&
        header[0] === 0x00 &&
        header[1] === 0x61 &&
        header[2] === 0x73 &&
        header[3] === 0x6d;

      if (!isWasmMagic) {
        throw new WasmBridgeError(
          `File at ${wasmUrl} is not a valid WASM binary (likely SPA HTML fallback while WASM build is pending).`,
          'WASM_INVALID_MAGIC'
        );
      }
      result = await WebAssembly.instantiate(bytes, {});
    }

    this.instance = result.instance;
    this.exports = result.instance.exports;

    const requiredExports = [
      'memory',
      'wasm_alloc',
      'wasm_free',
      'sim_create',
      'sim_destroy',
      'sim_load_table_json',
      'sim_start_game',
      'sim_push_input_json',
      'sim_step_us',
      'sim_get_snapshot_json',
      'sim_command_json',
      'sim_out_ptr',
      'sim_out_len',
      'sim_last_error_ptr',
      'sim_last_error_len',
    ];
    for (const fn of requiredExports) {
      if (!(fn in this.exports)) {
        throw new WasmBridgeError(
          `WASM module missing required ABI export: ${fn}`,
          'WASM_ABI_MISMATCH'
        );
      }
    }

    this.wasmReady = true;
    this.createSim(42n);
    return true;
  }

  createSim(seed = 42n) {
    if (!this.wasmReady) return 0;
    if (this.handle > 0) {
      this.exports.sim_destroy(this.handle);
      this.handle = 0;
    }
    const seedBig = typeof seed === 'bigint' ? seed : BigInt(Math.trunc(seed));
    const handle = this.exports.sim_create(seedBig);
    if (!handle || handle < 1) {
      throw new WasmBridgeError('sim_create failed to allocate instance', 'SIM_CREATE_FAILED');
    }
    this.handle = handle;
    this.accumUs = 0;
    return handle;
  }

  _writeUtf8(str) {
    const bytes = this.encoder.encode(str);
    if (bytes.length === 0) {
      return [0, 0];
    }
    const ptr = this.exports.wasm_alloc(bytes.length);
    if (!ptr) {
      throw new WasmBridgeError(`wasm_alloc(${bytes.length}) returned null`, 'WASM_OOM');
    }
    new Uint8Array(this.exports.memory.buffer, ptr, bytes.length).set(bytes);
    return [ptr, bytes.length];
  }

  _freeUtf8(ptr, len) {
    if (ptr && len > 0) {
      this.exports.wasm_free(ptr, len);
    }
  }

  _readOutString() {
    const ptr = this.exports.sim_out_ptr(this.handle);
    const len = this.exports.sim_out_len(this.handle);
    if (!ptr || len === 0) return '';
    const view = new Uint8Array(this.exports.memory.buffer, ptr, len);
    return this.decoder.decode(view);
  }

  _readLastError() {
    const ptr = this.exports.sim_last_error_ptr(this.handle);
    const len = this.exports.sim_last_error_len(this.handle);
    if (!ptr || len === 0) return 'Unknown WASM error';
    const view = new Uint8Array(this.exports.memory.buffer, ptr, len);
    return this.decoder.decode(view);
  }

  /**
   * Probes known table bundle URLs to gather dynamic meta.name / is_showcase labels.
   */
  async probeTableCatalog() {
    const results = [];
    for (const entry of TABLE_CATALOG) {
      try {
        const res = await fetch(entry.url, { cache: 'no-cache' });
        if (!res.ok) continue;
        const ctype = (res.headers.get('content-type') || '').toLowerCase();
        if (ctype.includes('text/html')) continue;
        const text = await res.text();
        if (text.trimStart().startsWith('<')) continue;
        const pkg = JSON.parse(text);
        if (pkg && pkg.meta && pkg.dimensions) {
          this.tableMetadataCache.set(entry.id, {
            id: entry.id,
            name: pkg.meta.name || entry.fallbackLabel,
            isShowcase: Boolean(pkg.meta.is_showcase),
            version: pkg.meta.version || '1.0.0',
          });
          results.push(this.tableMetadataCache.get(entry.id));
        }
      } catch {
        // Ignore unavailable bundles during probe
      }
    }
    return results;
  }

  async fetchTableBundle(tableId) {
    const entry = TABLE_CATALOG.find((t) => t.id === tableId);
    const url = entry ? entry.url : `/tables/${encodeURIComponent(tableId)}/bundle.json`;

    let res;
    try {
      res = await fetch(url, { cache: 'no-cache' });
    } catch (err) {
      throw new WasmBridgeError(
        `Network error fetching table bundle ${url}: ${err.message}`,
        'TABLE_FETCH_FAILED'
      );
    }

    if (!res.ok) {
      throw new WasmBridgeError(
        `Table bundle not found at ${url} (HTTP ${res.status}). Waiting for table bundle placement in clients/web/public/tables/${tableId}/bundle.json.`,
        'TABLE_NOT_FOUND'
      );
    }

    const text = await res.text();
    if (text.trimStart().startsWith('<')) {
      throw new WasmBridgeError(
        `Received HTML instead of JSON from ${url}. Table bundle not yet generated.`,
        'TABLE_INVALID_JSON'
      );
    }

    let parsed;
    try {
      parsed = JSON.parse(text);
    } catch (err) {
      throw new WasmBridgeError(`Invalid JSON in ${url}: ${err.message}`, 'TABLE_INVALID_JSON');
    }

    if (!parsed || !parsed.meta || !parsed.dimensions) {
      throw new WasmBridgeError(
        `Bundle at ${url} does not conform to TablePackage schema.`,
        'TABLE_SCHEMA_ERROR'
      );
    }

    this.loadTableFromJsonString(text, parsed);
    return parsed;
  }

  loadTableFromJsonString(jsonStr, preParsed = null) {
    const pkg = preParsed || JSON.parse(jsonStr);
    this.currentTable = pkg;
    this.currentTableId = pkg.meta?.id || 'custom';
    this.tableMetadataCache.set(this.currentTableId, {
      id: this.currentTableId,
      name: pkg.meta?.name || this.currentTableId,
      isShowcase: Boolean(pkg.meta?.is_showcase),
      version: pkg.meta?.version || '1.0.0',
    });

    if (!this.wasmReady || !this.handle) {
      return { loadedInWasm: false, table: pkg };
    }

    const [ptr, len] = this._writeUtf8(jsonStr);
    try {
      const rc = this.exports.sim_load_table_json(this.handle, ptr, len);
      if (rc < 0) {
        throw new WasmBridgeError(
          `sim_load_table_json failed (${rc}): ${this._readLastError()}`,
          'LOAD_TABLE_FAILED'
        );
      }
    } finally {
      this._freeUtf8(ptr, len);
    }

    this.accumUs = 0;
    this.lastSnapshot = this.fetchSnapshot(0.0);
    return { loadedInWasm: true, table: pkg };
  }

  startGame(numPlayers = 1, tournament = false) {
    if (!this.wasmReady || !this.handle) return;
    const rc = this.exports.sim_start_game(
      this.handle,
      Math.max(1, Math.min(4, numPlayers | 0)),
      tournament ? 1 : 0
    );
    if (rc < 0) {
      throw new WasmBridgeError(
        `sim_start_game failed (${rc}): ${this._readLastError()}`,
        'START_GAME_FAILED'
      );
    }
  }

  pushInput(inputEvent) {
    if (!this.wasmReady || !this.handle) return;
    const payload = JSON.stringify(inputEvent);
    const [ptr, len] = this._writeUtf8(payload);
    try {
      const rc = this.exports.sim_push_input_json(this.handle, ptr, len);
      if (rc < 0) {
        throw new WasmBridgeError(
          `sim_push_input_json failed (${rc}): ${this._readLastError()}`,
          'INPUT_FAILED'
        );
      }
    } finally {
      this._freeUtf8(ptr, len);
    }
  }

  sendCommand(commandObj) {
    if (!this.wasmReady || !this.handle) return null;
    if (commandObj.type === 'SetSlowMo' && typeof commandObj.scale === 'number') {
      this.slowMoScale = Math.max(0.05, Math.min(2.0, commandObj.scale));
    }
    if (commandObj.type === 'SetPaused' && typeof commandObj.paused === 'boolean') {
      this.paused = commandObj.paused;
    }

    const payload = JSON.stringify(commandObj);
    const [ptr, len] = this._writeUtf8(payload);
    try {
      const rc = this.exports.sim_command_json(this.handle, ptr, len);
      if (rc < 0) {
        throw new WasmBridgeError(
          `sim_command_json(${commandObj.type}) failed (${rc}): ${this._readLastError()}`,
          'COMMAND_FAILED'
        );
      }
      const out = this._readOutString();
      if (!out) return null;
      try {
        return JSON.parse(out);
      } catch {
        return out;
      }
    } finally {
      this._freeUtf8(ptr, len);
    }
  }

  stepSingleSteps(steps = 1) {
    if (!this.wasmReady || !this.handle) return null;
    const beforeTick = this.lastSnapshot ? this.lastSnapshot.tick : 0;
    this.sendCommand({ type: 'StepFrames', steps });
    let snap = this.fetchSnapshot(0.0);
    if (snap && snap.tick === beforeTick && steps > 0) {
      // Fallback if core pauses sim_step_us internally or StepFrames is no-op
      const dtUs = BigInt(steps * DT_US);
      this.exports.sim_step_us(this.handle, dtUs);
      snap = this.fetchSnapshot(0.0);
    }
    this.lastSnapshot = snap;
    return snap;
  }

  stepFrame(rawDtSeconds) {
    if (!this.wasmReady || !this.handle) return null;

    const clampedDt = Math.max(0, Math.min(MAX_FRAME_DT_S, rawDtSeconds));
    if (!this.paused) {
      const scaledUs = clampedDt * 1_000_000 * this.slowMoScale;
      this.accumUs = Math.min(500_000, this.accumUs + scaledUs);
      const ticks = Math.floor(this.accumUs / DT_US);
      const stepUs = ticks * DT_US;
      if (stepUs > 0) {
        const rc = this.exports.sim_step_us(this.handle, BigInt(stepUs));
        if (rc < 0) {
          throw new WasmBridgeError(
            `sim_step_us failed (${rc}): ${this._readLastError()}`,
            'STEP_FAILED'
          );
        }
        this.accumUs -= stepUs;
      }
    }

    const alpha = Math.max(0, Math.min(1, this.accumUs / DT_US));
    const snap = this.fetchSnapshot(alpha);
    this.lastSnapshot = snap;
    return snap;
  }

  fetchSnapshot(interpAlpha = 0.0) {
    if (!this.wasmReady || !this.handle) return null;
    const rc = this.exports.sim_get_snapshot_json(this.handle, interpAlpha);
    if (rc < 0) {
      throw new WasmBridgeError(
        `sim_get_snapshot_json failed (${rc}): ${this._readLastError()}`,
        'SNAPSHOT_FAILED'
      );
    }
    const json = this._readOutString();
    if (!json) return null;
    return JSON.parse(json);
  }

  dispose() {
    if (this.wasmReady && this.handle > 0) {
      this.exports.sim_destroy(this.handle);
      this.handle = 0;
    }
  }
}
