import * as THREE from 'three';

export function readVec3(v, fallback = { x: 0, y: 0, z: 0 }) {
  if (!v) return fallback;
  if (Array.isArray(v)) {
    return { x: Number(v[0]) || 0, y: Number(v[1]) || 0, z: Number(v[2]) || 0 };
  }
  return { x: Number(v.x) || 0, y: Number(v.y) || 0, z: Number(v.z) || 0 };
}

export function readQuat(q) {
  if (!q) return { x: 0, y: 0, z: 0, w: 1 };
  if (Array.isArray(q)) {
    return {
      x: Number(q[0]) || 0,
      y: Number(q[1]) || 0,
      z: Number(q[2]) || 0,
      w: q[3] !== undefined ? Number(q[3]) : 1,
    };
  }
  return {
    x: Number(q.x) || 0,
    y: Number(q.y) || 0,
    z: Number(q.z) || 0,
    w: q.w !== undefined ? Number(q.w) : 1,
  };
}

/**
 * Canonical playfield-local -> Three.js right-handed coordinates (det = +1):
 *   X_3d = px - W / 2
 *   Y_3d = pz
 *   Z_3d = L / 2 - py
 */
export function pfTo3D(v, width, length, out = new THREE.Vector3()) {
  const p = readVec3(v);
  return out.set(p.x - 0.5 * width, p.z, 0.5 * length - p.y);
}

export function pfVecTo3D(v, out = new THREE.Vector3()) {
  const d = readVec3(v);
  return out.set(d.x, d.z, -d.y);
}

export function pfQuatTo3D(q, out = new THREE.Quaternion()) {
  const rq = readQuat(q);
  return out.set(rq.x, rq.z, -rq.y, rq.w).normalize();
}

function colorFromHint(hint, fallbackHex = 0x7a8699) {
  if (Array.isArray(hint) && hint.length >= 3) {
    return new THREE.Color(hint[0], hint[1], hint[2]);
  }
  return new THREE.Color(fallbackHex);
}

function createMicroScuffRoughnessTexture() {
  const size = 256;
  const canvas = document.createElement('canvas');
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext('2d');

  // Base ultra-polished chrome roughness (~0.04 -> ~10/255)
  ctx.fillStyle = 'rgb(11, 11, 11)';
  ctx.fillRect(0, 0, size, size);

  // Subtle deterministic hairline polish swirls so spin/english is readable in reflections
  let s = 1337;
  const rand = () => {
    s = (s * 1664525 + 1013904223) >>> 0;
    return s / 4294967296;
  };

  for (let i = 0; i < 160; i++) {
    const x = rand() * size;
    const y = rand() * size;
    const r = 10 + rand() * 36;
    const a0 = rand() * Math.PI * 2;
    const a1 = a0 + 0.4 + rand() * 1.1;
    const lum = Math.floor(24 + rand() * 34);
    ctx.strokeStyle = `rgba(${lum}, ${lum}, ${lum}, 0.45)`;
    ctx.lineWidth = 0.8 + rand() * 1.2;
    ctx.beginPath();
    ctx.arc(x, y, r, a0, a1);
    ctx.stroke();
  }

  // Faint longitudinal specular streaks
  for (let i = 0; i < 40; i++) {
    const x = rand() * size;
    const y = rand() * size;
    const len = 14 + rand() * 26;
    const ang = rand() * Math.PI;
    const lum = Math.floor(32 + rand() * 28);
    ctx.strokeStyle = `rgba(${lum}, ${lum}, ${lum}, 0.35)`;
    ctx.lineWidth = 1.0;
    ctx.beginPath();
    ctx.moveTo(x, y);
    ctx.lineTo(x + Math.cos(ang) * len, y + Math.sin(ang) * len);
    ctx.stroke();
  }

  const tex = new THREE.CanvasTexture(canvas);
  tex.wrapS = THREE.RepeatWrapping;
  tex.wrapT = THREE.RepeatWrapping;
  return tex;
}

function createHaloTexture() {
  const size = 128;
  const canvas = document.createElement('canvas');
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext('2d');
  const grad = ctx.createRadialGradient(64, 64, 4, 64, 64, 64);
  grad.addColorStop(0, 'rgba(255, 255, 255, 0.95)');
  grad.addColorStop(0.35, 'rgba(255, 255, 255, 0.42)');
  grad.addColorStop(1, 'rgba(255, 255, 255, 0.0)');
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, size, size);
  const tex = new THREE.CanvasTexture(canvas);
  return tex;
}

function createPlayfieldArtworkTexture(table) {
  const wPx = 1024;
  const hPx = 2048;
  const canvas = document.createElement('canvas');
  canvas.width = wPx;
  canvas.height = hPx;
  const ctx = canvas.getContext('2d');

  const W = table?.dimensions?.width || 0.51435;
  const L = table?.dimensions?.length || 1.0668;
  const isShowcase = Boolean(table?.meta?.is_showcase);

  const toCx = (px) => (px / W) * wPx;
  const toCy = (py) => (1.0 - py / L) * hPx;

  if (isShowcase) {
    // Rich vibrant Coral Reef procedural canvas art (PI-3 original showcase aesthetic)
    const bgGrad = ctx.createLinearGradient(0, 0, 0, hPx);
    bgGrad.addColorStop(0, '#072436');
    bgGrad.addColorStop(0.35, '#0b394f');
    bgGrad.addColorStop(0.68, '#10495e');
    bgGrad.addColorStop(1, '#122938');
    ctx.fillStyle = bgGrad;
    ctx.fillRect(0, 0, wPx, hPx);

    // Subtle lacquered maple grain peeking through translucent reef stain
    ctx.strokeStyle = 'rgba(255, 224, 178, 0.045)';
    ctx.lineWidth = 2;
    for (let x = 0; x < wPx; x += 9) {
      ctx.beginPath();
      ctx.moveTo(x, 0);
      ctx.bezierCurveTo(
        x + Math.sin(x * 0.04) * 14,
        hPx * 0.33,
        x - Math.cos(x * 0.03) * 16,
        hPx * 0.66,
        x,
        hPx
      );
      ctx.stroke();
    }

    // Sunlit oceanic caustic arcs & currents
    for (let i = 0; i < 7; i++) {
      const cy = 260 + i * 230;
      const rad = ctx.createRadialGradient(wPx * 0.48, cy, 40, wPx * 0.48, cy, 480);
      rad.addColorStop(0, i % 2 === 0 ? 'rgba(34, 211, 238, 0.14)' : 'rgba(251, 146, 60, 0.10)');
      rad.addColorStop(1, 'rgba(0, 0, 0, 0)');
      ctx.fillStyle = rad;
      ctx.beginPath();
      ctx.arc(wPx * 0.48, cy, 480, 0, Math.PI * 2);
      ctx.fill();
    }

    // Vibrant coral silhouettes along left & upper reef arches
    const drawCoralFan = (cx, cy, radius, hueA, hueB, branches = 9) => {
      for (let b = 0; b < branches; b++) {
        const ang = -Math.PI * 0.85 + (b / (branches - 1)) * Math.PI * 0.7;
        const ex = cx + Math.cos(ang) * radius;
        const ey = cy + Math.sin(ang) * radius;
        const g = ctx.createLinearGradient(cx, cy, ex, ey);
        g.addColorStop(0, hueA);
        g.addColorStop(1, hueB);
        ctx.strokeStyle = g;
        ctx.lineWidth = 16 - (b % 3) * 3;
        ctx.lineCap = 'round';
        ctx.beginPath();
        ctx.moveTo(cx, cy);
        ctx.quadraticCurveTo(
          cx + Math.cos(ang + 0.18) * radius * 0.55,
          cy + Math.sin(ang + 0.18) * radius * 0.55,
          ex,
          ey
        );
        ctx.stroke();
      }
    };
    drawCoralFan(160, 520, 210, '#f97316', '#fb7185', 8);
    drawCoralFan(820, 460, 195, '#fbbf24', '#f97316', 7);
    drawCoralFan(220, 1340, 180, '#2dd4bf', '#38bdf8', 7);

    // Sweeping center reef current chevrons
    ctx.strokeStyle = 'rgba(253, 224, 71, 0.45)';
    ctx.lineWidth = 6;
    for (let k = 0; k < 5; k++) {
      const y = 1380 - k * 140;
      ctx.beginPath();
      ctx.moveTo(wPx * 0.36, y + 36);
      ctx.lineTo(wPx * 0.46, y);
      ctx.lineTo(wPx * 0.56, y + 36);
      ctx.stroke();
    }

    // Shooter lane calibration stripes
    const shooterX = toCx(0.470);
    ctx.fillStyle = 'rgba(7, 24, 34, 0.72)';
    ctx.fillRect(shooterX, 340, wPx - shooterX, hPx - 340);
    ctx.strokeStyle = '#fbbf24';
    ctx.lineWidth = 3;
    ctx.beginPath();
    ctx.moveTo(shooterX, 340);
    ctx.lineTo(shooterX, hPx);
    ctx.stroke();

    // Apron medallion
    ctx.fillStyle = 'rgba(255, 255, 255, 0.78)';
    ctx.font = 'bold 34px sans-serif';
    ctx.textAlign = 'center';
    ctx.fillText((table?.meta?.name || 'SHOWCASE').toUpperCase(), wPx * 0.46, hPx - 95);
    ctx.fillStyle = 'rgba(34, 211, 238, 0.85)';
    ctx.font = 'bold 18px monospace';
    ctx.fillText('PLAYFIELD // CLEARCOAT EDITION', wPx * 0.46, hPx - 62);
  } else {
    // Architectural greybox / blueprint engineering surface (PI-1 compliant, zero third-party art)
    const bgGrad = ctx.createLinearGradient(0, 0, 0, hPx);
    bgGrad.addColorStop(0, '#1d242e');
    bgGrad.addColorStop(0.5, '#222a35');
    bgGrad.addColorStop(1, '#1a2029');
    ctx.fillStyle = bgGrad;
    ctx.fillRect(0, 0, wPx, hPx);

    // Subtle metric ruler ticks along border edges (every 50 mm)
    ctx.strokeStyle = 'rgba(148, 163, 184, 0.32)';
    ctx.fillStyle = 'rgba(148, 163, 184, 0.52)';
    ctx.font = '15px monospace';
    ctx.lineWidth = 1.5;

    for (let yMm = 0; yMm <= Math.floor(L * 1000); yMm += 50) {
      const cy = toCy(yMm / 1000);
      const major = yMm % 100 === 0;
      ctx.beginPath();
      ctx.moveTo(0, cy);
      ctx.lineTo(major ? 22 : 11, cy);
      ctx.stroke();
      if (major && yMm > 0 && yMm < 1050) {
        ctx.textAlign = 'left';
        ctx.fillText(`${yMm}`, 26, cy + 5);
      }
    }

    for (let xMm = 50; xMm <= Math.floor(W * 1000); xMm += 50) {
      const cx = toCx(xMm / 1000);
      const major = xMm % 100 === 0;
      ctx.beginPath();
      ctx.moveTo(cx, hPx);
      ctx.lineTo(cx, hPx - (major ? 20 : 10));
      ctx.stroke();
    }

    // Center datum axis & shooter lane boundary trace
    ctx.strokeStyle = 'rgba(56, 189, 248, 0.16)';
    ctx.setLineDash([10, 10]);
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(toCx(W * 0.5), 0);
    ctx.lineTo(toCx(W * 0.5), hPx);
    ctx.stroke();
    ctx.setLineDash([]);

    // Blueprint footprints from colliders using color_hint
    for (const col of table?.colliders || []) {
      if (col.is_sensor || col.role === 'Playfield' || col.role === 'Glass') continue;
      const hint = col.color_hint;
      ctx.strokeStyle = hint
        ? `rgba(${Math.round(hint[0] * 255)}, ${Math.round(hint[1] * 255)}, ${Math.round(hint[2] * 255)}, 0.42)`
        : 'rgba(148, 163, 184, 0.25)';
      ctx.lineWidth = 2;
      if (col.shape?.type === 'Cylinder') {
        const b = readVec3(col.shape.base);
        ctx.beginPath();
        ctx.arc(toCx(b.x), toCy(b.y), (col.shape.radius / W) * wPx, 0, Math.PI * 2);
        ctx.stroke();
      } else if (col.shape?.type === 'Capsule') {
        const a = readVec3(col.shape.a);
        const b = readVec3(col.shape.b);
        ctx.beginPath();
        ctx.moveTo(toCx(a.x), toCy(a.y));
        ctx.lineTo(toCx(b.x), toCy(b.y));
        ctx.stroke();
      }
    }

    // Greybox title block
    ctx.fillStyle = 'rgba(226, 232, 240, 0.55)';
    ctx.font = 'bold 26px monospace';
    ctx.textAlign = 'center';
    ctx.fillText((table?.meta?.name || 'GREYBOX ENGINEERING').toUpperCase(), wPx * 0.45, hPx - 78);
    ctx.fillStyle = 'rgba(56, 189, 248, 0.55)';
    ctx.font = '16px monospace';
    ctx.fillText(
      `SPEC ${(W * 1000).toFixed(1)} x ${(L * 1000).toFixed(1)} MM · SLOPE ${table?.dimensions?.slope_deg ?? 6.5}°`,
      wPx * 0.45,
      hPx - 50
    );
  }

  // Draw clean bezel rings around every Insert lamp on the playfield
  for (const lamp of table?.wiring?.lamps || []) {
    if (lamp.kind !== 'Insert') continue;
    const p = readVec3(lamp.pos);
    const cx = toCx(p.x);
    const cy = toCy(p.y);
    const c = lamp.default_color || [1, 0.8, 0.3];
    ctx.strokeStyle = `rgba(${Math.round(c[0] * 255)}, ${Math.round(c[1] * 255)}, ${Math.round(c[2] * 255)}, 0.72)`;
    ctx.lineWidth = 3;
    ctx.beginPath();
    ctx.arc(cx, cy, 18, 0, Math.PI * 2);
    ctx.stroke();

    ctx.fillStyle = 'rgba(6, 10, 15, 0.65)';
    ctx.beginPath();
    ctx.arc(cx, cy, 15, 0, Math.PI * 2);
    ctx.fill();
  }

  const tex = new THREE.CanvasTexture(canvas);
  tex.colorSpace = THREE.SRGBColorSpace;
  tex.anisotropy = 8;
  return tex;
}

function buildFlipperGeometry(length, baseR, tipR, height) {
  // 2D shape in (X, Z) with pivot at (0, 0) extending along +X to `length`
  const shape = new THREE.Shape();
  const dx = length;
  const dr = baseR - tipR;
  const dist = Math.max(1e-5, dx);
  const sinA = Math.max(-0.99, Math.min(0.99, dr / dist));
  const ang = Math.asin(sinA);

  const startA = Math.PI * 0.5 - ang;
  const endA = Math.PI * 1.5 + ang;

  shape.absarc(0, 0, baseR, startA, endA, false);
  shape.absarc(length, 0, tipR, endA, startA, false);
  shape.closePath();

  const geom = new THREE.ExtrudeGeometry(shape, {
    depth: height,
    bevelEnabled: true,
    bevelThickness: 0.0012,
    bevelSize: 0.001,
    bevelSegments: 2,
    curveSegments: 16,
  });
  // ExtrudeGeometry extrudes along +Z; rotate -90° around X so shape is in XZ and depth goes along +Y
  geom.rotateX(-Math.PI * 0.5);
  return geom;
}

export class PinballRenderer3D {
  constructor(canvas, cameraRig) {
    this.canvas = canvas;
    this.cameraRig = cameraRig;

    this.renderer = new THREE.WebGLRenderer({
      canvas,
      antialias: true,
      powerPreference: 'high-performance',
    });
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    this.renderer.shadowMap.enabled = true;
    this.renderer.shadowMap.type = THREE.PCFSoftShadowMap;
    this.renderer.toneMapping = THREE.ACESFilmicToneMapping;
    this.renderer.toneMappingExposure = 1.15;
    this.renderer.outputColorSpace = THREE.SRGBColorSpace;

    this.scene = new THREE.Scene();
    this.scene.background = new THREE.Color(0x090c10);

    this.tableWidth = 0.51435;
    this.tableLength = 1.0668;
    this.glassHeight = 0.165;

    this.glassReflectionEnabled = true;
    this.motionBlurEnabled = false;

    // Live reflection cube camera for chrome steel balls (RD-1)
    this.cubeRenderTarget = new THREE.WebGLCubeRenderTarget(256, {
      generateMipmaps: true,
      minFilter: THREE.LinearMipmapLinearFilter,
      type: THREE.HalfFloatType,
    });
    this.cubeCamera = new THREE.CubeCamera(0.02, 5.0, this.cubeRenderTarget);
    this.scene.add(this.cubeCamera);

    this.microScuffTex = createMicroScuffRoughnessTexture();
    this.haloTex = createHaloTexture();

    this._buildEnvironmentMap();
    this._buildLighting();

    // Root cabinet group shifted dynamically by cabinet.offset (nudge mass-spring)
    this.cabinetRoot = new THREE.Group();
    this.scene.add(this.cabinetRoot);

    this.tableStaticGroup = new THREE.Group();
    this.mechanismsGroup = new THREE.Group();
    this.lampsGroup = new THREE.Group();
    this.ballsGroup = new THREE.Group();
    this.trailGroup = new THREE.Group();

    this.cabinetRoot.add(
      this.tableStaticGroup,
      this.mechanismsGroup,
      this.lampsGroup,
      this.ballsGroup,
      this.trailGroup
    );

    this.ballMeshes = new Map();
    this.ballTrails = new Map();
    this.flipperVisuals = new Map();
    this.mechanismVisuals = new Map();
    this.lampVisuals = new Map();
    this.glassMesh = null;
    this.playfieldTexture = null;

    this.ballMaterial = new THREE.MeshStandardMaterial({
      color: 0xf4f7fb,
      metalness: 1.0,
      roughness: 0.04,
      roughnessMap: this.microScuffTex,
      envMap: this.cubeRenderTarget.texture,
      envMapIntensity: 1.4,
    });

    this._buildFallbackBenchScene();
  }

  _buildEnvironmentMap() {
    const pmrem = new THREE.PMREMGenerator(this.renderer);
    const envScene = new THREE.Scene();
    envScene.background = new THREE.Color(0x0c1118);

    // Arcade cabinet interior + ceiling light strips for authentic reflections
    const stripGeo = new THREE.PlaneGeometry(1.4, 0.22);
    const warmPanel = new THREE.Mesh(
      stripGeo,
      new THREE.MeshBasicMaterial({ color: 0xffeedd, side: THREE.DoubleSide })
    );
    warmPanel.position.set(0, 1.5, 0.25);
    warmPanel.rotation.x = Math.PI * 0.5;
    envScene.add(warmPanel);

    const cyanPanel = new THREE.Mesh(
      new THREE.PlaneGeometry(0.9, 0.28),
      new THREE.MeshBasicMaterial({ color: 0x38bdf8, side: THREE.DoubleSide })
    );
    cyanPanel.position.set(-0.7, 1.1, -0.4);
    cyanPanel.lookAt(0, 0, 0);
    envScene.add(cyanPanel);

    const amberPanel = new THREE.Mesh(
      new THREE.PlaneGeometry(0.9, 0.28),
      new THREE.MeshBasicMaterial({ color: 0xf59e0b, side: THREE.DoubleSide })
    );
    amberPanel.position.set(0.7, 1.1, -0.4);
    amberPanel.lookAt(0, 0, 0);
    envScene.add(amberPanel);

    const backboxPanel = new THREE.Mesh(
      new THREE.PlaneGeometry(0.9, 0.55),
      new THREE.MeshBasicMaterial({ color: 0xffe4b5, side: THREE.DoubleSide })
    );
    backboxPanel.position.set(0, 0.75, -0.95);
    envScene.add(backboxPanel);

    const rt = pmrem.fromScene(envScene, 0.03);
    this.scene.environment = rt.texture;
    pmrem.dispose();
  }

  _buildLighting() {
    const hemi = new THREE.HemisphereLight(0xd8e8ff, 0x1a1e26, 0.42);
    this.scene.add(hemi);

    // Multiple shadow-casting GI lights producing realistic multi-shadows under the ball (RD-2)
    const giConfigs = [
      { pos: [-0.22, 0.34, -0.28], target: [0.02, 0, -0.05], color: 0xfff1dc, intensity: 1.35 },
      { pos: [0.22, 0.34, -0.26], target: [-0.02, 0, -0.04], color: 0xe2f2ff, intensity: 1.25 },
      { pos: [0.0, 0.38, 0.36], target: [0.0, 0, 0.22], color: 0xfff6e8, intensity: 1.15 },
    ];

    this.giLights = [];
    for (const cfg of giConfigs) {
      const spot = new THREE.SpotLight(cfg.color, cfg.intensity, 2.2, Math.PI * 0.44, 0.65, 1.4);
      spot.position.set(...cfg.pos);
      spot.target.position.set(...cfg.target);
      spot.castShadow = true;
      spot.shadow.mapSize.set(1024, 1024);
      spot.shadow.camera.near = 0.08;
      spot.shadow.camera.far = 1.9;
      spot.shadow.bias = -0.0004;
      spot.shadow.normalBias = 0.004;
      this.scene.add(spot);
      this.scene.add(spot.target);
      this.giLights.push(spot);
    }

    const backFill = new THREE.DirectionalLight(0xcbe0ff, 0.45);
    backFill.position.set(0.35, 0.85, -0.6);
    this.scene.add(backFill);
  }

  _clearGroup(group) {
    while (group.children.length > 0) {
      const child = group.children[0];
      group.remove(child);
      child.traverse?.((obj) => {
        if (obj.geometry) obj.geometry.dispose?.();
        if (obj.material) {
          if (Array.isArray(obj.material)) obj.material.forEach((m) => m.dispose?.());
          else obj.material.dispose?.();
        }
      });
    }
  }

  _buildFallbackBenchScene() {
    this.loadTable({
      meta: { id: 'offline', name: 'Awaiting Table Bundle', is_showcase: false },
      dimensions: { width: 0.51435, length: 1.0668, slope_deg: 6.5, glass_height: 0.165 },
      materials: [],
      colliders: [],
      mechanisms: [],
      wiring: { switches: [], coils: [], lamps: [] },
    });
  }

  setGlassReflections(enabled) {
    this.glassReflectionEnabled = Boolean(enabled);
    if (this.glassMesh) {
      this.glassMesh.visible = this.glassReflectionEnabled;
    }
  }

  setMotionBlur(enabled) {
    this.motionBlurEnabled = Boolean(enabled);
    this.trailGroup.visible = this.motionBlurEnabled;
  }

  loadTable(table) {
    this._clearGroup(this.tableStaticGroup);
    this._clearGroup(this.mechanismsGroup);
    this._clearGroup(this.lampsGroup);
    this._clearGroup(this.ballsGroup);
    this._clearGroup(this.trailGroup);
    this.ballMeshes.clear();
    this.ballTrails.clear();
    this.flipperVisuals.clear();
    this.mechanismVisuals.clear();
    this.lampVisuals.clear();
    this.glassMesh = null;

    if (this.playfieldTexture) {
      this.playfieldTexture.dispose();
      this.playfieldTexture = null;
    }

    const dims = table.dimensions || {};
    const W = (this.tableWidth = dims.width || 0.51435);
    const L = (this.tableLength = dims.length || 1.0668);
    this.glassHeight = dims.glass_height || 0.165;
    const isShowcase = Boolean(table?.meta?.is_showcase);

    this.cameraRig.setDimensions({ width: W, length: L });

    const matMap = new Map();
    for (const m of table.materials || []) {
      matMap.set(m.id, m);
    }

    // 1. Lacquered Clearcoat Playfield Wood Slab (RD-3)
    this.playfieldTexture = createPlayfieldArtworkTexture(table);
    const segX = dims.height_map ? Math.max(1, dims.height_map.cols - 1) : 1;
    const segY = dims.height_map ? Math.max(1, dims.height_map.rows - 1) : 1;
    const pfGeo = new THREE.BoxGeometry(W, 0.018, L, segX, 1, segY);

    if (dims.height_map && dims.height_map.heights_m?.length) {
      const hm = dims.height_map;
      const posAttr = pfGeo.attributes.position;
      for (let i = 0; i < posAttr.count; i++) {
        const y3d = posAttr.getY(i);
        if (y3d > 0.005) {
          const x3d = posAttr.getX(i);
          const z3d = posAttr.getZ(i);
          const px = x3d + 0.5 * W;
          const py = 0.5 * L - z3d;
          const gx = (px - hm.origin_x) / hm.cell_size_x;
          const gy = (py - hm.origin_y) / hm.cell_size_y;
          if (gx >= 0 && gy >= 0 && gx <= hm.cols - 1 && gy <= hm.rows - 1) {
            const x0 = Math.min(hm.cols - 2, Math.floor(gx));
            const y0 = Math.min(hm.rows - 2, Math.floor(gy));
            const tx = gx - x0;
            const ty = gy - y0;
            const h00 = hm.heights_m[y0 * hm.cols + x0];
            const h10 = hm.heights_m[y0 * hm.cols + x0 + 1];
            const h01 = hm.heights_m[(y0 + 1) * hm.cols + x0];
            const h11 = hm.heights_m[(y0 + 1) * hm.cols + x0 + 1];
            const h = (h00 + (h10 - h00) * tx) * (1 - ty) + (h01 + (h11 - h01) * tx) * ty;
            posAttr.setY(i, y3d + h);
          }
        }
      }
      pfGeo.computeVertexNormals();
    }

    const pfMat = new THREE.MeshPhysicalMaterial({
      map: this.playfieldTexture,
      roughness: 0.2,
      metalness: 0.02,
      clearcoat: 1.0,
      clearcoatRoughness: 0.05,
      reflectivity: 0.9,
    });
    const pfMesh = new THREE.Mesh(pfGeo, pfMat);
    pfMesh.position.set(0, -0.009, 0);
    pfMesh.receiveShadow = true;
    this.tableStaticGroup.add(pfMesh);

    // 2. Cabinet Siderails, Backwall & Apron Housing
    this._buildCabinetFrame(W, L, this.glassHeight, isShowcase);

    // 3. Static Colliders
    for (const col of table.colliders || []) {
      if (col.visible === false || col.is_sensor) continue;
      if (col.role === 'Playfield' && col.shape?.type === 'Plane') continue;
      if (col.role === 'Glass') continue;
      const mesh = this._createColliderMesh(col, matMap.get(col.material_id), W, L, isShowcase);
      if (mesh) {
        this.tableStaticGroup.add(mesh);
      }
    }

    // 4. Mechanisms (Static housings + Dynamic moving groups)
    for (const mech of table.mechanisms || []) {
      this._createMechanismVisual(mech, matMap.get(mech.material_id), W, L, isShowcase);
    }

    // 5. RGB LED Inserts, GI, Flashers, Accents
    for (const lamp of table.wiring?.lamps || []) {
      this._createLampVisual(lamp, W, L);
    }

    // 6. Optional Playfield Glass Reflection Layer (RD-5)
    const glassGeo = new THREE.PlaneGeometry(W, L);
    glassGeo.rotateX(-Math.PI * 0.5);
    const glassMat = new THREE.MeshPhysicalMaterial({
      color: 0xdff4ff,
      transparent: true,
      opacity: 0.075,
      roughness: 0.04,
      metalness: 0.05,
      reflectivity: 0.95,
      clearcoat: 1.0,
      clearcoatRoughness: 0.03,
      depthWrite: false,
      side: THREE.DoubleSide,
    });
    this.glassMesh = new THREE.Mesh(glassGeo, glassMat);
    this.glassMesh.position.set(0, this.glassHeight, 0);
    this.glassMesh.visible = this.glassReflectionEnabled;
    this.tableStaticGroup.add(this.glassMesh);
  }

  _buildCabinetFrame(W, L, glassH, isShowcase) {
    const railMat = new THREE.MeshStandardMaterial({
      color: isShowcase ? 0x202c38 : 0x1a2029,
      metalness: 0.85,
      roughness: 0.28,
    });
    const wallT = 0.022;
    const wallH = glassH + 0.025;

    const leftWall = new THREE.Mesh(new THREE.BoxGeometry(wallT, wallH, L + wallT * 2), railMat);
    leftWall.position.set(-W * 0.5 - wallT * 0.5, wallH * 0.5 - 0.015, 0);
    leftWall.receiveShadow = true;

    const rightWall = new THREE.Mesh(new THREE.BoxGeometry(wallT, wallH, L + wallT * 2), railMat);
    rightWall.position.set(W * 0.5 + wallT * 0.5, wallH * 0.5 - 0.015, 0);
    rightWall.receiveShadow = true;

    const backWall = new THREE.Mesh(new THREE.BoxGeometry(W, wallH, wallT), railMat);
    backWall.position.set(0, wallH * 0.5 - 0.015, -L * 0.5 - wallT * 0.5);

    const frontLock = new THREE.Mesh(
      new THREE.BoxGeometry(W + wallT * 2, 0.038, 0.045),
      new THREE.MeshStandardMaterial({ color: 0x151a22, metalness: 0.78, roughness: 0.34 })
    );
    frontLock.position.set(0, 0.012, L * 0.5 + 0.022);

    this.tableStaticGroup.add(leftWall, rightWall, backWall, frontLock);
  }

  _materialForCollider(col, matDef, isShowcase) {
    const surf = matDef?.surface_kind || 'Plastic';
    const role = col.role || 'Wall';
    const hint = col.color_hint;

    if (role === 'Wireform' || surf === 'Wireform') {
      return new THREE.MeshStandardMaterial({
        color: hint ? colorFromHint(hint) : 0xe5ecf4,
        metalness: 1.0,
        roughness: 0.08,
      });
    }

    if (role === 'Ramp') {
      if (surf === 'Metal') {
        return new THREE.MeshStandardMaterial({
          color: hint ? colorFromHint(hint) : 0xcbd5e1,
          metalness: 0.92,
          roughness: 0.2,
          side: THREE.DoubleSide,
        });
      }
      return new THREE.MeshPhysicalMaterial({
        color: hint ? colorFromHint(hint) : isShowcase ? 0x38bdf8 : 0x94a3b8,
        transparent: true,
        opacity: hint && hint[3] < 0.99 ? hint[3] : 0.48,
        roughness: 0.08,
        metalness: 0.05,
        clearcoat: 1.0,
        depthWrite: false,
        side: THREE.DoubleSide,
      });
    }

    if (role === 'UpperPlayfield') {
      return new THREE.MeshPhysicalMaterial({
        color: hint ? colorFromHint(hint) : isShowcase ? 0x145369 : 0x475569,
        transparent: true,
        opacity: hint && hint[3] < 0.99 ? hint[3] : 0.72,
        roughness: 0.14,
        metalness: 0.06,
        clearcoat: 1.0,
        side: THREE.DoubleSide,
      });
    }

    if (surf === 'Rubber') {
      return new THREE.MeshStandardMaterial({
        color: hint ? colorFromHint(hint) : isShowcase ? 0xf8fafc : 0xd4dae3,
        roughness: 0.84,
        metalness: 0.02,
      });
    }

    if (surf === 'Metal') {
      return new THREE.MeshStandardMaterial({
        color: hint ? colorFromHint(hint) : isShowcase ? 0xdbeafe : 0x94a3b8,
        metalness: 0.88,
        roughness: 0.24,
      });
    }

    if (surf === 'Plastic') {
      const alpha = hint && hint[3] !== undefined ? hint[3] : 0.88;
      return new THREE.MeshPhysicalMaterial({
        color: hint ? colorFromHint(hint) : isShowcase ? 0x0ea5e9 : 0x64748b,
        transparent: alpha < 0.98,
        opacity: alpha,
        roughness: 0.16,
        metalness: 0.04,
        clearcoat: 0.9,
      });
    }

    return new THREE.MeshStandardMaterial({
      color: hint ? colorFromHint(hint) : 0x64748b,
      roughness: 0.55,
      metalness: 0.15,
    });
  }

  _createColliderMesh(col, matDef, W, L, isShowcase) {
    const shape = col.shape;
    if (!shape) return null;
    const material = this._materialForCollider(col, matDef, isShowcase);

    if (shape.type === 'Box') {
      const he = readVec3(shape.half_extents);
      const geo = new THREE.BoxGeometry(he.x * 2, he.z * 2, he.y * 2);
      const mesh = new THREE.Mesh(geo, material);
      pfTo3D(shape.center, W, L, mesh.position);
      if (shape.rotation) {
        pfQuatTo3D(shape.rotation, mesh.quaternion);
      }
      mesh.castShadow = true;
      mesh.receiveShadow = true;
      return mesh;
    }

    if (shape.type === 'Cylinder') {
      const axis = pfVecTo3D(shape.axis || { x: 0, y: 0, z: 1 }).normalize();
      const base = pfTo3D(shape.base, W, L);
      const h = Math.max(0.002, shape.height || 0.025);
      const geo = new THREE.CylinderGeometry(shape.radius, shape.radius, h, 20);
      const mesh = new THREE.Mesh(geo, material);
      mesh.position.copy(base).addScaledVector(axis, h * 0.5);
      mesh.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), axis);
      mesh.castShadow = true;
      mesh.receiveShadow = true;
      return mesh;
    }

    if (shape.type === 'Capsule') {
      const a = pfTo3D(shape.a, W, L);
      const b = pfTo3D(shape.b, W, L);
      const diff = b.clone().sub(a);
      const segLen = diff.length();
      const geo =
        segLen < 1e-5
          ? new THREE.SphereGeometry(shape.radius, 14, 12)
          : new THREE.CapsuleGeometry(shape.radius, segLen, 6, 14);
      const mesh = new THREE.Mesh(geo, material);
      mesh.position.copy(a).lerp(b, 0.5);
      if (segLen >= 1e-5) {
        mesh.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), diff.normalize());
      }
      mesh.castShadow = true;
      mesh.receiveShadow = true;
      return mesh;
    }

    if (shape.type === 'Disk') {
      const norm = pfVecTo3D(shape.normal || { x: 0, y: 0, z: 1 }).normalize();
      const h = Math.max(0.002, shape.thickness || 0.004);
      const geo = new THREE.CylinderGeometry(shape.radius, shape.radius, h, 24);
      const mesh = new THREE.Mesh(geo, material);
      pfTo3D(shape.center, W, L, mesh.position);
      mesh.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), norm);
      mesh.castShadow = true;
      mesh.receiveShadow = true;
      return mesh;
    }

    if (shape.type === 'Plane') {
      if (!shape.bounds_min || !shape.bounds_max) return null;
      const bmin = readVec3(shape.bounds_min);
      const bmax = readVec3(shape.bounds_max);
      const dx = Math.max(0.004, Math.abs(bmax.x - bmin.x));
      const dy = Math.max(0.004, Math.abs(bmax.y - bmin.y));
      const dz = Math.max(0.004, Math.abs(bmax.z - bmin.z));
      const geo = new THREE.BoxGeometry(dx, dz, dy);
      const mesh = new THREE.Mesh(geo, material);
      pfTo3D(
        { x: (bmin.x + bmax.x) * 0.5, y: (bmin.y + bmax.y) * 0.5, z: (bmin.z + bmax.z) * 0.5 },
        W,
        L,
        mesh.position
      );
      mesh.receiveShadow = true;
      return mesh;
    }

    if (shape.type === 'TriangleMesh') {
      const verts = shape.vertices || [];
      const tris = shape.indices || [];
      if (!verts.length || !tris.length) return null;
      const posArr = new Float32Array(verts.length * 3);
      const tmp = new THREE.Vector3();
      for (let i = 0; i < verts.length; i++) {
        pfTo3D(verts[i], W, L, tmp);
        posArr[i * 3] = tmp.x;
        posArr[i * 3 + 1] = tmp.y;
        posArr[i * 3 + 2] = tmp.z;
      }
      const idxArr = new Uint32Array(tris.length * 3);
      for (let i = 0; i < tris.length; i++) {
        idxArr[i * 3] = tris[i][0];
        idxArr[i * 3 + 1] = tris[i][1];
        idxArr[i * 3 + 2] = tris[i][2];
      }
      const geo = new THREE.BufferGeometry();
      geo.setAttribute('position', new THREE.BufferAttribute(posArr, 3));
      geo.setIndex(new THREE.BufferAttribute(idxArr, 1));
      geo.computeVertexNormals();
      if (shape.double_sided) material.side = THREE.DoubleSide;
      const mesh = new THREE.Mesh(geo, material);
      mesh.castShadow = true;
      mesh.receiveShadow = true;
      return mesh;
    }

    if (shape.type === 'WireformRail') {
      const group = new THREE.Group();
      const wireR = shape.wire_radius || 0.0025;
      const addWire = (ptsRaw) => {
        if (!ptsRaw || ptsRaw.length < 2) return;
        const pts = ptsRaw.map((p) => pfTo3D(p, W, L));
        const curve = new THREE.CatmullRomCurve3(pts, false, 'centripetal', 0.15);
        const tubeGeo = new THREE.TubeGeometry(curve, Math.max(12, pts.length * 4), wireR, 8, false);
        const tube = new THREE.Mesh(tubeGeo, material);
        tube.castShadow = true;
        group.add(tube);
      };
      addWire(shape.path_a);
      addWire(shape.path_b);

      // Cross-tie wireform struts every ~4 nodes
      const aPts = shape.path_a || [];
      const bPts = shape.path_b || [];
      const count = Math.min(aPts.length, bPts.length);
      for (let i = 0; i < count; i += 3) {
        const pa = pfTo3D(aPts[i], W, L);
        const pb = pfTo3D(bPts[i], W, L);
        const diff = pb.clone().sub(pa);
        const len = diff.length();
        if (len > 1e-4) {
          const strut = new THREE.Mesh(
            new THREE.CylinderGeometry(wireR * 0.75, wireR * 0.75, len, 6),
            material
          );
          strut.position.copy(pa).lerp(pb, 0.5);
          strut.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), diff.normalize());
          group.add(strut);
        }
      }
      return group;
    }

    return null;
  }

  _createMechanismVisual(mech, matDef, W, L, isShowcase) {
    const type = mech.type;

    if (type === 'Flipper') {
      const pivot = pfTo3D(mech.pivot, W, L);
      const len = mech.length || 0.075;
      const baseR = mech.base_radius || 0.011;
      const tipR = mech.tip_radius || 0.006;
      const h = mech.height || 0.025;

      const group = new THREE.Group();
      group.position.copy(pivot);
      group.rotation.y = mech.rest_angle_rad || 0;

      const rubberColor = mech.color_hint
        ? colorFromHint(mech.color_hint)
        : isShowcase
          ? new THREE.Color(0xf59e0b)
          : new THREE.Color(0xdbe2ec);
      const rubberMat = new THREE.MeshStandardMaterial({
        color: rubberColor,
        roughness: 0.75,
        metalness: 0.05,
      });
      const batMat = new THREE.MeshStandardMaterial({
        color: isShowcase ? 0x0f172a : 0x334155,
        roughness: 0.25,
        metalness: 0.2,
      });

      const rubberGeo = buildFlipperGeometry(len, baseR, tipR, h * 0.76);
      const rubberMesh = new THREE.Mesh(rubberGeo, rubberMat);
      rubberMesh.position.y = h * 0.08;
      rubberMesh.castShadow = true;
      rubberMesh.receiveShadow = true;

      const batGeo = buildFlipperGeometry(len * 0.98, baseR * 0.74, tipR * 0.68, h * 0.96);
      const batMesh = new THREE.Mesh(batGeo, batMat);
      batMesh.castShadow = true;

      const screw = new THREE.Mesh(
        new THREE.CylinderGeometry(baseR * 0.3, baseR * 0.3, h + 0.003, 12),
        new THREE.MeshStandardMaterial({ color: 0xe2e8f0, metalness: 1.0, roughness: 0.15 })
      );
      screw.position.y = h * 0.5;

      group.add(rubberMesh, batMesh, screw);
      this.mechanismsGroup.add(group);
      this.flipperVisuals.set(mech.id, { group, batMat, rubberMat, mech });
      return;
    }

    if (type === 'Slingshot') {
      const group = new THREE.Group();
      const verts = (mech.vertices || []).map((v) => pfTo3D(v, W, L));
      const postR = mech.post_radius || 0.007;
      const h = mech.height || 0.028;
      const postMat = new THREE.MeshStandardMaterial({
        color: 0xe2e8f0,
        metalness: 0.95,
        roughness: 0.12,
      });
      for (const v of verts) {
        const post = new THREE.Mesh(new THREE.CylinderGeometry(postR, postR, h, 14), postMat);
        post.position.set(v.x, v.y + h * 0.5, v.z);
        post.castShadow = true;
        group.add(post);
      }
      if (verts.length === 3) {
        const bandPts = [verts[0], verts[1], verts[2], verts[0]].map(
          (p) => new THREE.Vector3(p.x, p.y + h * 0.45, p.z)
        );
        const bandGeo = new THREE.TubeGeometry(
          new THREE.CatmullRomCurve3(bandPts, false, 'catmullrom', 0.05),
          24,
          postR * 0.65,
          8,
          false
        );
        const bandMat = new THREE.MeshStandardMaterial({
          color: isShowcase ? 0xfef3c7 : 0xe2e8f0,
          roughness: 0.8,
        });
        const band = new THREE.Mesh(bandGeo, bandMat);
        band.castShadow = true;
        group.add(band);

        // Acrylic plastic sling cap
        const capShape = new THREE.Shape();
        capShape.moveTo(verts[0].x, -verts[0].z);
        capShape.lineTo(verts[1].x, -verts[1].z);
        capShape.lineTo(verts[2].x, -verts[2].z);
        capShape.closePath();
        const capGeo = new THREE.ExtrudeGeometry(capShape, { depth: 0.003, bevelEnabled: false });
        capGeo.rotateX(-Math.PI * 0.5);
        const capMat = new THREE.MeshPhysicalMaterial({
          color: isShowcase ? 0xf97316 : 0x475569,
          transparent: true,
          opacity: 0.72,
          roughness: 0.12,
          clearcoat: 1.0,
        });
        const cap = new THREE.Mesh(capGeo, capMat);
        cap.position.y = verts[0].y + h;
        group.add(cap);
      }
      const kickDir3D = pfVecTo3D(mech.kick_dir || { x: 0, y: 1, z: 0 }).normalize();
      this.mechanismsGroup.add(group);
      this.mechanismVisuals.set(mech.id, { kind: type, group, kickDir3D });
      return;
    }

    if (type === 'PopBumper') {
      const center = pfTo3D(mech.center, W, L);
      const r = mech.radius || 0.024;
      const h = mech.height || 0.042;
      const group = new THREE.Group();
      group.position.copy(center);

      const skirtMat = new THREE.MeshStandardMaterial({
        color: 0xe2e8f0,
        metalness: 0.9,
        roughness: 0.18,
      });
      const skirt = new THREE.Mesh(
        new THREE.CylinderGeometry(r * 1.04, r * 0.92, 0.006, 20),
        skirtMat
      );
      skirt.position.y = 0.011;
      skirt.castShadow = true;

      const body = new THREE.Mesh(
        new THREE.CylinderGeometry(r * 0.52, r * 0.45, h * 0.75, 16),
        new THREE.MeshStandardMaterial({ color: 0x334155, roughness: 0.4 })
      );
      body.position.y = h * 0.375;

      const capMat = new THREE.MeshPhysicalMaterial({
        color: isShowcase ? 0xf59e0b : 0x38bdf8,
        emissive: isShowcase ? 0x7c2d12 : 0x0c4a6e,
        emissiveIntensity: 0.45,
        roughness: 0.15,
        clearcoat: 1.0,
      });
      const cap = new THREE.Mesh(new THREE.CylinderGeometry(r * 0.92, r * 0.85, 0.01, 20), capMat);
      cap.position.y = h * 0.82;
      cap.castShadow = true;

      group.add(skirt, body, cap);
      this.mechanismsGroup.add(group);
      this.mechanismVisuals.set(mech.id, { kind: type, group, skirt, capMat });
      return;
    }

    if (type === 'Kicker') {
      const p = pfTo3D(mech.pos, W, L);
      const r = mech.capture_radius || 0.016;
      const group = new THREE.Group();
      group.position.copy(p);
      const ringMat = new THREE.MeshStandardMaterial({
        color: 0x94a3b8,
        metalness: 0.9,
        roughness: 0.25,
      });
      const ring = new THREE.Mesh(new THREE.TorusGeometry(r, 0.0028, 8, 20), ringMat);
      ring.rotation.x = Math.PI * 0.5;
      ring.position.y = 0.002;
      const well = new THREE.Mesh(
        new THREE.CylinderGeometry(r * 0.9, r * 0.9, 0.002, 16),
        new THREE.MeshBasicMaterial({ color: 0x040608 })
      );
      well.position.y = 0.001;
      group.add(well, ring);
      this.mechanismsGroup.add(group);
      this.mechanismVisuals.set(mech.id, { kind: type, group, ringMat });
      return;
    }

    if (type === 'DropPost') {
      const p = pfTo3D(mech.pos, W, L);
      const r = mech.radius || 0.009;
      const h = mech.height || 0.028;
      const post = new THREE.Mesh(
        new THREE.CylinderGeometry(r, r, h, 16),
        new THREE.MeshStandardMaterial({
          color: isShowcase ? 0x22d3ee : 0xf59e0b,
          roughness: 0.45,
          metalness: 0.3,
        })
      );
      post.position.set(p.x, p.y + (mech.initially_up ? h * 0.5 : -h * 0.5), p.z);
      post.castShadow = true;
      this.mechanismsGroup.add(post);
      this.mechanismVisuals.set(mech.id, { kind: type, mesh: post, basePos: p, height: h });
      return;
    }

    if (type === 'StandupTarget' || type === 'DropTarget') {
      const p = pfTo3D(mech.pos, W, L);
      const norm = pfVecTo3D(mech.normal || { x: 0, y: -1, z: 0 });
      const w = mech.width || 0.028;
      const h = mech.height || 0.032;
      const t = mech.thickness || 0.006;

      const group = new THREE.Group();
      group.position.copy(p);
      group.rotation.y = Math.atan2(norm.x, norm.z);

      const mat = new THREE.MeshStandardMaterial({
        color:
          type === 'DropTarget'
            ? isShowcase
              ? 0xf43f5e
              : 0xf59e0b
            : isShowcase
              ? 0x38bdf8
              : 0x94a3b8,
        roughness: 0.35,
        metalness: 0.15,
      });
      const blade = new THREE.Mesh(new THREE.BoxGeometry(w, h, t), mat);
      const initDrop = type === 'DropTarget' && mech.initially_dropped ? -h * 0.92 : 0;
      blade.position.y = h * 0.5 + initDrop;
      blade.castShadow = true;
      group.add(blade);
      this.mechanismsGroup.add(group);
      this.mechanismVisuals.set(mech.id, {
        kind: type,
        group,
        blade,
        mat,
        basePos: p,
        height: h,
      });
      return;
    }

    if (type === 'OpticalTarget') {
      const a = pfTo3D(mech.beam_start, W, L);
      const b = pfTo3D(mech.beam_end, W, L);
      const group = new THREE.Group();
      const beamDiff = b.clone().sub(a);
      const beamLen = Math.max(0.005, beamDiff.length());
      const beam = new THREE.Mesh(
        new THREE.CylinderGeometry(0.0012, 0.0012, beamLen, 8),
        new THREE.MeshBasicMaterial({ color: 0x22d3ee, transparent: true, opacity: 0.65 })
      );
      beam.position.copy(a).lerp(b, 0.5);
      beam.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), beamDiff.normalize());
      group.add(beam);

      let wheel = null;
      if (mech.pivot && mech.collider_radius) {
        const piv = pfTo3D(mech.pivot, W, L);
        wheel = new THREE.Mesh(
          new THREE.CylinderGeometry(mech.collider_radius, mech.collider_radius, 0.006, 12),
          new THREE.MeshStandardMaterial({ color: 0xf59e0b, metalness: 0.6, roughness: 0.3 })
        );
        wheel.position.copy(piv);
        group.add(wheel);
      }
      this.mechanismsGroup.add(group);
      this.mechanismVisuals.set(mech.id, { kind: type, group, wheel, beam });
      return;
    }

    if (type === 'MotorizedTarget') {
      const he = readVec3(mech.half_extents || { x: 0.025, y: 0.025, z: 0.022 });
      const mat = new THREE.MeshStandardMaterial({
        color: isShowcase ? 0x0ea5e9 : 0x64748b,
        emissive: 0x000000,
        roughness: 0.35,
        metalness: 0.35,
      });
      const mesh = new THREE.Mesh(new THREE.BoxGeometry(he.x * 2, he.z * 2, he.y * 2), mat);
      const startPt = mech.path?.[0] ? pfTo3D(mech.path[0], W, L) : new THREE.Vector3(0, he.z, 0);
      mesh.position.copy(startPt);
      mesh.castShadow = true;
      this.mechanismsGroup.add(mesh);
      this.mechanismVisuals.set(mech.id, {
        kind: type,
        mesh,
        mat,
        path: (mech.path || []).map((p) => pfTo3D(p, W, L)),
        axis: pfVecTo3D(mech.axis || { x: 1, y: 0, z: 0 }),
        basePos: startPt,
      });
      return;
    }

    if (type === 'VerticalSpinner') {
      const piv = pfTo3D(mech.pivot, W, L);
      const axis = pfVecTo3D(mech.axis || { x: 1, y: 0, z: 0 }).normalize();
      const w = mech.width || 0.032;
      const h = mech.height || 0.034;

      const group = new THREE.Group();
      group.position.copy(piv);
      group.rotation.y = Math.atan2(-axis.z, axis.x);

      const wireMat = new THREE.MeshStandardMaterial({ color: 0xe2e8f0, metalness: 0.95, roughness: 0.14 });
      const axle = new THREE.Mesh(new THREE.CylinderGeometry(0.001, 0.001, w + 0.01, 8), wireMat);
      axle.rotation.z = Math.PI * 0.5;
      group.add(axle);

      const paddleGroup = new THREE.Group();
      const paddle = new THREE.Mesh(
        new THREE.BoxGeometry(w, h, 0.002),
        wireMat
      );
      paddle.position.y = -h * 0.32;
      paddle.castShadow = true;
      paddleGroup.add(paddle);
      group.add(paddleGroup);
      this.mechanismsGroup.add(group);
      this.mechanismVisuals.set(mech.id, { kind: type, paddleGroup });
      return;
    }

    if (type === 'HorizontalSpinner') {
      const center = pfTo3D(mech.center, W, L);
      const r = mech.radius || 0.028;
      const t = mech.thickness || 0.005;
      const group = new THREE.Group();
      group.position.copy(center);
      const disk = new THREE.Mesh(
        new THREE.CylinderGeometry(r, r, t, 20),
        new THREE.MeshStandardMaterial({
          color: isShowcase ? 0xf59e0b : 0x94a3b8,
          metalness: 0.78,
          roughness: 0.28,
        })
      );
      // Radial bar to make spin plainly visible
      const spoke = new THREE.Mesh(
        new THREE.BoxGeometry(r * 1.9, t + 0.002, 0.004),
        new THREE.MeshStandardMaterial({ color: 0x0f172a, roughness: 0.4 })
      );
      group.add(disk, spoke);
      this.mechanismsGroup.add(group);
      this.mechanismVisuals.set(mech.id, { kind: type, group });
      return;
    }

    if (type === 'OneWayGate' || type === 'Diverter') {
      const piv = pfTo3D(mech.pivot, W, L);
      const len = mech.length || mech.width || 0.045;
      const h = mech.height || 0.025;
      const t = mech.thickness || 0.003;
      const group = new THREE.Group();
      group.position.copy(piv);
      const arm = new THREE.Mesh(
        new THREE.BoxGeometry(len, h, t),
        new THREE.MeshStandardMaterial({ color: 0xcbd5e1, metalness: 0.92, roughness: 0.16 })
      );
      arm.position.set(len * 0.5, h * 0.5, 0);
      arm.castShadow = true;
      group.add(arm);
      this.mechanismsGroup.add(group);
      this.mechanismVisuals.set(mech.id, { kind: type, group });
      return;
    }

    if (type === 'CaptiveBall') {
      const r = mech.ball_radius || 0.0135;
      const mesh = new THREE.Mesh(new THREE.SphereGeometry(r, 24, 18), this.ballMaterial);
      mesh.castShadow = true;
      let startPos = new THREE.Vector3(0, r, 0);
      if (mech.mode?.kind === 'Lane') {
        startPos = pfTo3D(mech.mode.start, W, L);
      } else if (mech.mode?.kind === 'Pendulum') {
        const anch = pfTo3D(mech.mode.anchor, W, L);
        startPos = anch.clone().add(new THREE.Vector3(0, 0, mech.mode.length || 0.06));
      }
      mesh.position.copy(startPos);
      this.mechanismsGroup.add(mesh);
      this.mechanismVisuals.set(mech.id, { kind: type, mesh, mode: mech.mode, W, L });
      return;
    }

    if (type === 'Plunger') {
      const p = pfTo3D(mech.pos, W, L);
      const dir = pfVecTo3D(mech.dir || { x: 0, y: 1, z: 0 }).normalize();
      const tipR = mech.tip_radius || 0.009;
      const group = new THREE.Group();
      group.position.copy(p);
      group.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), dir);

      const rod = new THREE.Mesh(
        new THREE.CylinderGeometry(tipR * 0.45, tipR * 0.45, 0.14, 12),
        new THREE.MeshStandardMaterial({ color: 0xe2e8f0, metalness: 0.95, roughness: 0.14 })
      );
      rod.position.y = -0.07;

      const tip = new THREE.Mesh(
        new THREE.CylinderGeometry(tipR, tipR * 0.9, 0.014, 14),
        new THREE.MeshStandardMaterial({ color: 0x1e293b, roughness: 0.85 })
      );
      tip.position.y = -0.005;

      const knob = new THREE.Mesh(
        new THREE.CylinderGeometry(0.015, 0.012, 0.018, 16),
        new THREE.MeshStandardMaterial({ color: 0xf59e0b, metalness: 0.6, roughness: 0.25 })
      );
      knob.position.y = -0.145;

      group.add(rod, tip, knob);
      this.mechanismsGroup.add(group);
      this.mechanismVisuals.set(mech.id, {
        kind: type,
        group,
        basePos: p,
        dir,
        maxPull: mech.max_pull_m || 0.075,
      });
      return;
    }

    if (type === 'Magnet') {
      const p = pfTo3D(mech.pos, W, L);
      const r = mech.radius || 0.025;
      const ringMat = new THREE.MeshBasicMaterial({
        color: 0x22d3ee,
        transparent: true,
        opacity: 0.15,
      });
      const ring = new THREE.Mesh(new THREE.RingGeometry(r * 0.55, r * 0.9, 24), ringMat);
      ring.rotation.x = -Math.PI * 0.5;
      ring.position.set(p.x, p.y + 0.001, p.z);
      this.mechanismsGroup.add(ring);
      this.mechanismVisuals.set(mech.id, { kind: type, ringMat });
    }
  }

  _createLampVisual(lamp, W, L) {
    const p = pfTo3D(lamp.pos, W, L);
    const c = lamp.default_color || [1, 0.8, 0.3];
    const col = new THREE.Color(c[0], c[1], c[2]);

    if (lamp.kind === 'Insert') {
      const mat = new THREE.MeshStandardMaterial({
        color: col,
        emissive: col,
        emissiveIntensity: 0.15,
        transparent: true,
        opacity: 0.88,
        roughness: 0.15,
      });
      const disc = new THREE.Mesh(new THREE.CylinderGeometry(0.010, 0.010, 0.002, 18), mat);
      disc.position.set(p.x, Math.max(0.0012, p.y + 0.001), p.z);

      const haloMat = new THREE.MeshBasicMaterial({
        map: this.haloTex,
        color: col,
        transparent: true,
        opacity: 0.0,
        blending: THREE.AdditiveBlending,
        depthWrite: false,
      });
      const halo = new THREE.Mesh(new THREE.PlaneGeometry(0.055, 0.055), haloMat);
      halo.rotation.x = -Math.PI * 0.5;
      halo.position.set(p.x, disc.position.y + 0.001, p.z);

      this.lampsGroup.add(disc, halo);
      this.lampVisuals.set(lamp.id, { kind: lamp.kind, mat, haloMat });
    } else if (lamp.kind === 'Flasher') {
      const mat = new THREE.MeshBasicMaterial({ color: col });
      const dome = new THREE.Mesh(new THREE.SphereGeometry(0.008, 12, 10), mat);
      dome.position.set(p.x, p.y + 0.025, p.z);

      const haloMat = new THREE.MeshBasicMaterial({
        map: this.haloTex,
        color: col,
        transparent: true,
        opacity: 0.0,
        blending: THREE.AdditiveBlending,
        depthWrite: false,
      });
      const halo = new THREE.Mesh(new THREE.PlaneGeometry(0.14, 0.14), haloMat);
      halo.rotation.x = -Math.PI * 0.5;
      halo.position.set(p.x, 0.004, p.z);

      const light = new THREE.PointLight(col, 0.0, 0.45, 2.0);
      light.position.copy(dome.position);

      this.lampsGroup.add(dome, halo, light);
      this.lampVisuals.set(lamp.id, { kind: lamp.kind, mat, haloMat, light });
    } else {
      const mat = new THREE.MeshStandardMaterial({
        color: col,
        emissive: col,
        emissiveIntensity: 0.35,
        roughness: 0.25,
      });
      const bulb = new THREE.Mesh(new THREE.SphereGeometry(0.006, 10, 8), mat);
      bulb.position.set(p.x, p.y + 0.018, p.z);
      this.lampsGroup.add(bulb);
      this.lampVisuals.set(lamp.id, { kind: lamp.kind, mat });
    }
  }

  _ensureBallVisual(ball) {
    if (this.ballMeshes.has(ball.id)) return this.ballMeshes.get(ball.id);
    const r = ball.radius || 0.0135;
    const mesh = new THREE.Mesh(new THREE.SphereGeometry(r, 32, 24), this.ballMaterial);
    mesh.castShadow = true;
    mesh.receiveShadow = true;
    this.ballsGroup.add(mesh);
    this.ballMeshes.set(ball.id, mesh);

    // Motion blur trail ring buffer (RD-4)
    const trailGhosts = [];
    for (let i = 0; i < 5; i++) {
      const ghostMat = new THREE.MeshBasicMaterial({
        color: 0xdbeafe,
        transparent: true,
        opacity: 0.0,
        depthWrite: false,
      });
      const ghost = new THREE.Mesh(new THREE.SphereGeometry(r * (0.94 - i * 0.08), 16, 12), ghostMat);
      ghost.visible = false;
      this.trailGroup.add(ghost);
      trailGhosts.push({ mesh: ghost, mat: ghostMat });
    }
    this.ballTrails.set(ball.id, { history: [], ghosts: trailGhosts });

    return mesh;
  }

  updateFromSnapshot(snap) {
    if (!snap) return;
    const W = this.tableWidth;
    const L = this.tableLength;

    // 1. Cabinet Nudge Offset (PH-14)
    if (snap.cabinet?.offset) {
      pfVecTo3D(snap.cabinet.offset, this.cabinetRoot.position);
    }

    // 2. Balls & Trails
    const activeIds = new Set();
    for (const ball of snap.balls || []) {
      activeIds.add(ball.id);
      const mesh = this._ensureBallVisual(ball);
      pfTo3D(ball.pos, W, L, mesh.position);
      pfQuatTo3D(ball.orientation, mesh.quaternion);
      const bPos = readVec3(ball.pos);
      mesh.visible = bPos.z > -0.035;

      const trail = this.ballTrails.get(ball.id);
      if (trail) {
        const vel = readVec3(ball.vel);
        const speed = Math.hypot(vel.x, vel.y, vel.z);
        if (this.motionBlurEnabled && speed > 1.1) {
          trail.history.unshift(mesh.position.clone());
          if (trail.history.length > 6) trail.history.pop();
          for (let i = 0; i < trail.ghosts.length; i++) {
            const pos = trail.history[i + 1];
            if (pos) {
              trail.ghosts[i].mesh.visible = true;
              trail.ghosts[i].mesh.position.copy(pos);
              trail.ghosts[i].mat.opacity = Math.min(0.24, (speed - 1.0) * 0.04) * (1 - i * 0.18);
            } else {
              trail.ghosts[i].mesh.visible = false;
            }
          }
        } else {
          trail.history.length = 0;
          for (const g of trail.ghosts) g.mesh.visible = false;
        }
      }
    }

    for (const [id, mesh] of this.ballMeshes.entries()) {
      if (!activeIds.has(id)) {
        mesh.visible = false;
        const trail = this.ballTrails.get(id);
        if (trail) trail.ghosts.forEach((g) => (g.mesh.visible = false));
      }
    }

    // 3. Flippers
    for (const fSnap of snap.flippers || []) {
      const vis = this.flipperVisuals.get(fSnap.id);
      if (!vis) continue;
      vis.group.rotation.y = fSnap.angle_rad;
      if (fSnap.flip_lock_remaining_s > 0) {
        vis.batMat.emissive.setHex(0x0ea5e9);
        vis.batMat.emissiveIntensity = 0.55;
      } else {
        vis.batMat.emissiveIntensity = 0;
      }
    }

    // 4. Other Mechanisms
    for (const mSnap of snap.mechanisms || []) {
      const vis = this.mechanismVisuals.get(mSnap.id);
      if (!vis) continue;

      if (vis.kind === 'Slingshot') {
        const kick = mSnap.active ? 0.004 : 0;
        vis.group.position.copy(vis.kickDir3D).multiplyScalar(kick);
      } else if (vis.kind === 'PopBumper') {
        vis.skirt.position.y = mSnap.active ? 0.004 : 0.011;
        vis.capMat.emissiveIntensity = mSnap.active ? 1.8 : 0.45;
      } else if (vis.kind === 'Kicker') {
        vis.ringMat.emissive?.setHex(mSnap.active ? 0xf59e0b : 0x000000);
      } else if (vis.kind === 'DropPost') {
        if (mSnap.pos_3d) {
          pfTo3D(mSnap.pos_3d, W, L, vis.mesh.position);
          vis.mesh.position.y += vis.height * 0.5;
        } else {
          const lift = mSnap.active || mSnap.position > 0.5 ? vis.height * 0.5 : -vis.height * 0.5;
          vis.mesh.position.y = vis.basePos.y + lift;
        }
      } else if (vis.kind === 'StandupTarget') {
        vis.blade.rotation.x = mSnap.angle_rad || (mSnap.active ? -0.14 : 0);
      } else if (vis.kind === 'DropTarget') {
        const isDropped = mSnap.active || mSnap.position < -0.005;
        const dropOffset = mSnap.pos_3d
          ? readVec3(mSnap.pos_3d).z
          : isDropped
            ? -vis.height * 0.92
            : 0;
        vis.blade.position.y = vis.height * 0.5 + dropOffset;
      } else if (vis.kind === 'OpticalTarget') {
        if (vis.wheel) vis.wheel.rotation.y = mSnap.angle_rad;
        vis.beam.material.color.setHex(mSnap.active ? 0xf59e0b : 0x22d3ee);
      } else if (vis.kind === 'MotorizedTarget') {
        if (mSnap.pos_3d) {
          pfTo3D(mSnap.pos_3d, W, L, vis.mesh.position);
        } else if (vis.path.length >= 2) {
          const t = Math.max(0, Math.min(1, mSnap.position));
          vis.mesh.position.copy(vis.path[0]).lerp(vis.path[vis.path.length - 1], t);
        } else {
          vis.mesh.position.copy(vis.basePos).addScaledVector(vis.axis, mSnap.position);
        }
        vis.mat.emissive.setHex(mSnap.jammed ? 0xef4444 : 0x000000);
        vis.mat.emissiveIntensity = mSnap.jammed ? 1.2 : 0;
      } else if (vis.kind === 'VerticalSpinner') {
        vis.paddleGroup.rotation.x = mSnap.angle_rad;
      } else if (vis.kind === 'HorizontalSpinner' || vis.kind === 'OneWayGate' || vis.kind === 'Diverter') {
        vis.group.rotation.y = mSnap.angle_rad;
      } else if (vis.kind === 'CaptiveBall') {
        if (mSnap.pos_3d) {
          pfTo3D(mSnap.pos_3d, W, L, vis.mesh.position);
        } else if (vis.mode?.kind === 'Lane') {
          const a = pfTo3D(vis.mode.start, W, L);
          const b = pfTo3D(vis.mode.end, W, L);
          const t = Math.max(0, Math.min(1, mSnap.position));
          vis.mesh.position.copy(a).lerp(b, t);
        }
      } else if (vis.kind === 'Plunger') {
        const pullM = mSnap.position <= 1.0 ? mSnap.position * vis.maxPull : mSnap.position;
        vis.group.position.copy(vis.basePos).addScaledVector(vis.dir, -pullM);
      } else if (vis.kind === 'Magnet') {
        vis.ringMat.opacity = mSnap.active ? 0.72 : 0.14;
      }
    }

    // 5. Dynamic RGB LEDs / GI / Flashers (RD-3, RD-6)
    for (const lSnap of snap.lamps || []) {
      const vis = this.lampVisuals.get(lSnap.id);
      if (!vis) continue;
      const c = lSnap.color || [1, 1, 1];
      const intensity = Math.max(0, Math.min(2.5, lSnap.intensity || 0));

      if (vis.kind === 'Insert') {
        vis.mat.color.setRGB(c[0], c[1], c[2]);
        vis.mat.emissive.setRGB(c[0], c[1], c[2]);
        vis.mat.emissiveIntensity = 0.08 + intensity * 2.2;
        vis.haloMat.color.setRGB(c[0], c[1], c[2]);
        vis.haloMat.opacity = Math.min(0.65, intensity * 0.45);
      } else if (vis.kind === 'Flasher') {
        vis.mat.color.setRGB(
          Math.min(1, c[0] * (0.3 + intensity)),
          Math.min(1, c[1] * (0.3 + intensity)),
          Math.min(1, c[2] * (0.3 + intensity))
        );
        vis.haloMat.color.setRGB(c[0], c[1], c[2]);
        vis.haloMat.opacity = Math.min(0.85, intensity * 0.75);
        vis.light.color.setRGB(c[0], c[1], c[2]);
        vis.light.intensity = intensity * 1.4;
      } else {
        vis.mat.emissive.setRGB(c[0], c[1], c[2]);
        vis.mat.emissiveIntensity = 0.15 + intensity * 1.2;
      }
    }
  }

  render() {
    // Update live CubeCamera around the primary active ball so playfield/lights reflect dynamically (RD-1)
    let primaryBallMesh = null;
    for (const mesh of this.ballMeshes.values()) {
      if (mesh.visible) {
        primaryBallMesh = mesh;
        break;
      }
    }

    if (primaryBallMesh) {
      const prevVis = [];
      for (const m of this.ballMeshes.values()) {
        prevVis.push([m, m.visible]);
        m.visible = false;
      }
      this.trailGroup.visible = false;
      this.cubeCamera.position.copy(primaryBallMesh.position);
      this.cubeCamera.update(this.renderer, this.scene);
      for (const [m, vis] of prevVis) {
        m.visible = vis;
      }
      this.trailGroup.visible = this.motionBlurEnabled;
    }

    this.cameraRig.update();
    this.renderer.render(this.scene, this.cameraRig.getActiveCamera());
  }

  resize(width, height) {
    if (!width || !height) return;
    this.renderer.setSize(width, height, false);
    this.cameraRig.resize(width, height);
  }
}
