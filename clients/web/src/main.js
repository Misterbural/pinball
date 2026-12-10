import { PinballAudio } from './audio.js';
import { CameraRig } from './cameras.js';
import { PhysicsDebugOverlay, ServiceMatrixView } from './debug_overlay.js';
import {
  LcdBroadcaster,
  LcdDisplay,
  openPopoutLcdWindow,
  startPopoutLcdReceiver,
} from './lcd_display.js';
import { PinballRenderer3D, readVec3 } from './renderer3d.js';
import { InputController, TrainingWorkbenchUI } from './training_ui.js';
import { TABLE_CATALOG, WasmSimBridge } from './wasm_bridge.js';

function bootPopoutLcdMode() {
  document.getElementById('app-shell').classList.add('hidden');
  document.getElementById('popout-lcd-shell').classList.remove('hidden');

  const canvas = document.getElementById('popout-lcd-canvas');
  const titleEl = document.getElementById('popout-table-title');
  const statusEl = document.getElementById('popout-sync-status');
  const ledEl = document.getElementById('popout-sync-led');
  const fsBtn = document.getElementById('popout-fullscreen-btn');

  const display = new LcdDisplay(canvas);
  startPopoutLcdReceiver(display, ({ tableName, isShowcase, connected }) => {
    if (tableName) {
      titleEl.textContent = `${tableName.toUpperCase()} — BACKBOX LCD`;
    }
    statusEl.textContent = connected
      ? isShowcase
        ? 'LIVE SYNC · SHOWCASE'
        : 'LIVE SYNC · GREYBOX'
      : 'WAITING FOR MAIN WINDOW';
    ledEl.classList.toggle('active', connected);
  });

  fsBtn.addEventListener('click', () => {
    if (!document.fullscreenElement) {
      document.documentElement.requestFullscreen?.();
    } else {
      document.exitFullscreen?.();
    }
  });
}

async function bootWorkbenchApp() {
  const playfieldCanvas = document.getElementById('playfield-canvas');
  const viewportWrap = document.getElementById('viewport-wrap');
  const lcdCanvas = document.getElementById('backbox-lcd-canvas');

  const bridge = new WasmSimBridge();
  const cameraRig = new CameraRig(playfieldCanvas);
  const renderer3d = new PinballRenderer3D(playfieldCanvas, cameraRig);
  const debugOverlay = new PhysicsDebugOverlay(renderer3d.cabinetRoot);
  const lcdDisplay = new LcdDisplay(lcdCanvas);
  const lcdBroadcaster = new LcdBroadcaster();
  const audio = new PinballAudio();

  const serviceMatrix = new ServiceMatrixView({
    switchListEl: document.getElementById('service-switch-list'),
    coilListEl: document.getElementById('service-coil-list'),
    lampListEl: document.getElementById('service-lamp-list'),
    faultListEl: document.getElementById('service-fault-list'),
    onCommand: (cmd) => bridge.sendCommand(cmd),
  });

  const hudPills = {
    leftFlip: document.getElementById('hud-left-flip'),
    rightFlip: document.getElementById('hud-right-flip'),
    action: document.getElementById('hud-action'),
    plunge: document.getElementById('hud-plunge'),
    plunger: document.getElementById('hud-plunge'),
  };

  let ui = null;

  const input = new InputController({
    bridge,
    onVisualInput: (key, active) => {
      hudPills[key]?.classList.toggle('active', active);
      if (key === 'action') {
        renderer3d.setActionPressed(active);
      }
    },
    onUiAction: (action) => {
      if (action === 'keymapChanged') {
        ui?.renderKeymapList();
      } else if (action === 'videoFire') {
        lcdDisplay.triggerVideoFireVisual();
      } else if (action === 'startGame') {
        audio.ensureUnlocked();
        const players = Number(document.getElementById('players-select').value);
        const tournament = document.getElementById('preset-select').value === 'tournament';
        bridge.startGame(players, tournament);
      } else if (action === 'escapeOrService') {
        if (ui?.clickPlaceMode) {
          document.getElementById('btn-click-place').click();
        } else {
          bridge.pushInput('ServiceKey');
        }
      } else if (action === 'togglePause') {
        ui?.togglePause?.();
      } else if (action === 'toggleDebug') {
        ui?.toggleDebug?.();
      }
    },
  });

  ui = new TrainingWorkbenchUI({
    bridge,
    renderer3d,
    cameraRig,
    audio,
    debugOverlay,
    serviceMatrix,
    input,
    lcdDisplay,
  });

  // Topbar Controls
  const audioBtn = document.getElementById('audio-mute-btn');
  const audioStateLabel = document.getElementById('audio-state-label');
  const refreshAudioLabel = () => {
    if (audio.muted) audioStateLabel.textContent = 'MUTED';
    else if (audio.isRunning()) audioStateLabel.textContent = 'LIVE';
    else audioStateLabel.textContent = 'CLICK';
  };
  audioBtn.addEventListener('click', async () => {
    if (!audio.isRunning()) {
      await audio.ensureUnlocked();
      audio.setMuted(false);
    } else {
      audio.setMuted(!audio.muted);
    }
    refreshAudioLabel();
  });

  const unlockOnce = async () => {
    const ok = await audio.ensureUnlocked();
    if (ok) {
      refreshAudioLabel();
      window.removeEventListener('pointerdown', unlockOnce);
      window.removeEventListener('keydown', unlockOnce);
    }
  };
  window.addEventListener('pointerdown', unlockOnce);
  window.addEventListener('keydown', unlockOnce);

  const lcdDock = document.getElementById('lcd-dock');
  document.getElementById('toggle-lcd-dock-btn').addEventListener('click', () => {
    lcdDock.classList.toggle('hidden');
    setTimeout(syncCanvasSize, 40);
  });

  document.getElementById('popout-lcd-btn').addEventListener('click', () => {
    openPopoutLcdWindow();
  });

  // Viewport Resize Observer
  const syncCanvasSize = () => {
    const w = viewportWrap.clientWidth;
    const h = viewportWrap.clientHeight;
    if (w > 0 && h > 0) {
      renderer3d.resize(w, h);
    }
  };
  const ro = new ResizeObserver(syncCanvasSize);
  ro.observe(viewportWrap);
  window.addEventListener('resize', syncCanvasSize);
  syncCanvasSize();

  // Status Banner Helpers
  const banner = document.getElementById('engine-status-banner');
  const bannerTitle = document.getElementById('status-banner-title');
  const bannerMsg = document.getElementById('status-banner-message');
  const wasmLed = document.getElementById('wasm-status-led');
  const tableBadgeName = document.getElementById('active-table-name');
  const phaseBadge = document.getElementById('sim-phase-badge');

  const showStatusBanner = (title, message) => {
    bannerTitle.textContent = title;
    bannerMsg.textContent = message;
    banner.classList.remove('hidden');
  };

  const hideStatusBanner = () => {
    banner.classList.add('hidden');
  };

  const applyTableToClients = (pkg) => {
    renderer3d.loadTable(pkg);
    debugOverlay.setDimensions(pkg.dimensions?.width, pkg.dimensions?.length);
    audio.setTableWidth(pkg.dimensions?.width);
    ui.bindTable(pkg);
    tableBadgeName.textContent = (pkg.meta?.name || pkg.meta?.id || 'TABLE').toUpperCase();
    // Update matching selector option text dynamically from TablePackage.meta.name
    const sel = document.getElementById('table-select');
    for (const opt of sel.options) {
      if (opt.value === pkg.meta?.id) {
        opt.textContent = pkg.meta.name;
      }
    }
  };

  const refreshTableSelectorLabels = async () => {
    const discovered = await bridge.probeTableCatalog();
    const sel = document.getElementById('table-select');
    for (const info of discovered) {
      for (const opt of sel.options) {
        if (opt.value === info.id && info.name) {
          opt.textContent = info.isShowcase ? `${info.name} (Showcase)` : info.name;
        }
      }
    }
  };

  const loadWasmAndTable = async (tableId) => {
    let wasmErr = null;
    if (!bridge.wasmReady) {
      try {
        await bridge.initWasm('/wasm/pinball_wasm.wasm');
      } catch (err) {
        wasmErr = err;
      }
    }

    let tableErr = null;
    try {
      const pkg = await bridge.fetchTableBundle(tableId);
      applyTableToClients(pkg);
    } catch (err) {
      tableErr = err;
    }

    if (bridge.wasmReady && !tableErr) {
      wasmLed.className = 'status-led active';
      phaseBadge.textContent = '10 KHZ READY';
      hideStatusBanner();
      bridge.sendCommand({ type: 'SetPaused', paused: false });
      bridge.sendCommand({ type: 'SetSlowMo', scale: bridge.slowMoScale });
      bridge.sendCommand({ type: 'UpdateTuning', tuning: ui.tuning });
      const players = Number(document.getElementById('players-select').value);
      const tournament = document.getElementById('preset-select').value === 'tournament';
      bridge.startGame(players, tournament);
    } else if (!bridge.wasmReady && !tableErr) {
      wasmLed.className = 'status-led warn';
      phaseBadge.textContent = 'WASM PENDING (3D PREVIEW)';
      showStatusBanner(
        'WebAssembly Core Not Generated Yet',
        `${wasmErr?.message || 'pinball_wasm.wasm unavailable.'}\n\nTable geometry loaded cleanly in 3D preview mode. Once pinball_wasm.wasm is built at /wasm/pinball_wasm.wasm, click Retry Fetch.`
      );
    } else {
      wasmLed.className = bridge.wasmReady ? 'status-led warn' : 'status-led error';
      phaseBadge.textContent = bridge.wasmReady ? 'AWAITING BUNDLE' : 'AWAITING WASM + BUNDLE';
      const lines = [];
      if (wasmErr) lines.push(`• WASM: ${wasmErr.message}`);
      if (tableErr) lines.push(`• Table (${tableId}): ${tableErr.message}`);
      lines.push('\nPlace compiled artifacts in clients/web/public/ or load a local bundle.json below.');
      showStatusBanner('Awaiting Simulation Artifacts', lines.join('\n'));
    }
  };

  ui.onRequestLoadTable = async (tableId) => {
    await loadWasmAndTable(tableId);
  };

  document.getElementById('retry-load-btn').addEventListener('click', () => {
    const selected = document.getElementById('table-select').value;
    loadWasmAndTable(selected);
  });

  document.getElementById('local-bundle-input').addEventListener('change', async (ev) => {
    const file = ev.target.files?.[0];
    if (!file) return;
    try {
      const text = await file.text();
      const { loadedInWasm, table } = bridge.loadTableFromJsonString(text);
      applyTableToClients(table);
      if (loadedInWasm) {
        wasmLed.className = 'status-led active';
        phaseBadge.textContent = '10 KHZ READY';
        hideStatusBanner();
        bridge.startGame(1, false);
      } else {
        phaseBadge.textContent = '3D PREVIEW (LOCAL)';
        hideStatusBanner();
      }
    } catch (err) {
      showStatusBanner('Invalid Local Bundle', err.message);
    }
    ev.target.value = '';
  });

  // Initial load sequence
  await refreshTableSelectorLabels();
  const initialTableId = document.getElementById('table-select').value || TABLE_CATALOG[0].id;
  await loadWasmAndTable(initialTableId);

  // Main 10 kHz-coupled Presentation Loop
  let lastTimeMs = performance.now();
  let fpsAccum = 0;
  let fpsFrames = 0;

  const telemFps = document.getElementById('telem-fps');
  const telemTick = document.getElementById('telem-tick');
  const telemSpeed = document.getElementById('telem-speed');
  const telemSpin = document.getElementById('telem-spin');
  const telemGamepad = document.getElementById('telem-gamepad');
  const tiltWarnPill = document.getElementById('hud-tilt-warn');
  const plungerGauge = document.getElementById('plunger-gauge');
  const plungerGaugeFill = document.getElementById('plunger-gauge-fill');
  const plungerGaugePct = document.getElementById('plunger-gauge-pct');

  const frame = (nowMs) => {
    requestAnimationFrame(frame);

    const rawDt = Math.max(0, (nowMs - lastTimeMs) / 1000);
    lastTimeMs = nowMs;

    fpsAccum += rawDt;
    fpsFrames++;
    if (fpsAccum >= 0.4) {
      telemFps.textContent = String(Math.round(fpsFrames / fpsAccum));
      fpsAccum = 0;
      fpsFrames = 0;
    }

    let snap = bridge.lastSnapshot;
    if (bridge.wasmReady && bridge.currentTable) {
      try {
        input.pollPerFrame(rawDt, snap);
        snap = bridge.stepFrame(rawDt);
      } catch (err) {
        phaseBadge.textContent = 'SIM ERROR';
        wasmLed.className = 'status-led error';
        console.error(err);
      }
    } else {
      input.pollPerFrame(rawDt, null);
    }

    // Live vertical plunger power gauge
    const pull = input.getPlungerPull();
    if (plungerGauge && plungerGaugeFill && plungerGaugePct) {
      const pct = Math.round(pull * 100);
      plungerGauge.classList.toggle('active', pull > 0.01);
      plungerGaugeFill.style.height = `${pct}%`;
      plungerGaugePct.textContent = `${pct}%`;
    }

    const tableName = bridge.currentTable?.meta?.name || 'PINBALL 10KHZ';
    const isShowcase = Boolean(bridge.currentTable?.meta?.is_showcase);

    if (snap) {
      renderer3d.updateFromSnapshot(snap);
      debugOverlay.update(snap);
      audio.processSnapshot(snap);
      ui.updateFromSnapshot(snap);

      lcdDisplay.render(snap.lcd, {
        tableName,
        isShowcase,
        cabinet: snap.cabinet,
      });
      lcdBroadcaster.broadcast(snap.lcd, {
        tableName,
        isShowcase,
        cabinet: snap.cabinet,
      });

      // Telemetry strip
      telemTick.textContent = Number(snap.tick || 0).toLocaleString('en-US');
      const b0 = snap.balls?.[0];
      if (b0) {
        const v = readVec3(b0.vel);
        const w = readVec3(b0.omega);
        telemSpeed.textContent = `${Math.hypot(v.x, v.y, v.z).toFixed(2)} m/s`;
        telemSpin.textContent = `${Math.round(Math.hypot(w.x, w.y, w.z))} rad/s`;
      } else {
        telemSpeed.textContent = '0.00 m/s';
        telemSpin.textContent = '0 rad/s';
      }

      if (snap.lcd?.game_state) {
        phaseBadge.textContent = String(snap.lcd.game_state).toUpperCase();
      }

      const warned = (snap.cabinet?.tilt_warnings || 0) > 0 || snap.cabinet?.tilted;
      tiltWarnPill.classList.toggle('hidden', !warned);
      tiltWarnPill.classList.toggle('danger', Boolean(warned));
      tiltWarnPill.textContent = snap.cabinet?.tilted
        ? 'TILTED'
        : `WARN x${snap.cabinet?.tilt_warnings || 0}`;
    } else {
      lcdDisplay.render(null, { tableName, isShowcase });
      lcdBroadcaster.broadcast(null, { tableName, isShowcase });
    }

    telemGamepad.textContent = input.gpState.connectedName;

    renderer3d.render();
  };

  requestAnimationFrame(frame);
}

const params = new URLSearchParams(window.location.search);
if (params.get('view') === 'lcd') {
  bootPopoutLcdMode();
} else {
  bootWorkbenchApp();
}
