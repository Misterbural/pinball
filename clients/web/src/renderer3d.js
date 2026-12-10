import * as THREE from 'three';
import { RoomEnvironment } from 'three/examples/jsm/environments/RoomEnvironment.js';
import {
  buildBoatHullSculpt,
  buildCabinetAssembly,
  buildChumBucketAssembly,
  buildCoastalShackSculpt,
  buildDorsalFinSculpt,
  buildFishingReelSculpt,
  buildFlipperAssembly,
  buildInsertVisual,
  buildPlungerAssembly,
  buildPopBumperAssembly,
  buildRampEntranceArch,
  buildSharkSculpt,
  buildShipsWheelSculpt,
  buildSlingshotAssembly,
  buildTargetAssembly,
  buildUpperDeckAssembly,
  buildWireformAssembly,
  buildYellowBarrelSculpt,
  classifyInsertShape,
} from './sculptures.js';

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

  // Ultra-polished chrome roughness (~0.035 -> ~9/255)
  ctx.fillStyle = 'rgb(9, 9, 9)';
  ctx.fillRect(0, 0, size, size);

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
    const lum = Math.floor(20 + rand() * 30);
    ctx.strokeStyle = `rgba(${lum}, ${lum}, ${lum}, 0.42)`;
    ctx.lineWidth = 0.8 + rand() * 1.1;
    ctx.beginPath();
    ctx.arc(x, y, r, a0, a1);
    ctx.stroke();
  }

  for (let i = 0; i < 40; i++) {
    const x = rand() * size;
    const y = rand() * size;
    const len = 14 + rand() * 26;
    const ang = rand() * Math.PI;
    const lum = Math.floor(28 + rand() * 24);
    ctx.strokeStyle = `rgba(${lum}, ${lum}, ${lum}, 0.32)`;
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
  const grad = ctx.createRadialGradient(64, 64, 3, 64, 64, 64);
  grad.addColorStop(0, 'rgba(255, 255, 255, 0.96)');
  grad.addColorStop(0.32, 'rgba(255, 255, 255, 0.44)');
  grad.addColorStop(0.7, 'rgba(255, 255, 255, 0.10)');
  grad.addColorStop(1, 'rgba(255, 255, 255, 0.0)');
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, size, size);
  return new THREE.CanvasTexture(canvas);
}

/**
 * Draws a crisp 16-point painted nautical compass rose medallion onto the playfield canvas.
 */
function drawCompassRose(ctx, cx, cy, radius) {
  ctx.save();
  ctx.translate(cx, cy);

  // Outer brass degree ring
  const ringGrad = ctx.createRadialGradient(0, 0, radius * 0.55, 0, 0, radius * 1.12);
  ringGrad.addColorStop(0, 'rgba(10, 32, 50, 0.72)');
  ringGrad.addColorStop(0.84, 'rgba(12, 42, 64, 0.85)');
  ringGrad.addColorStop(1, 'rgba(218, 165, 68, 0.0)');
  ctx.fillStyle = ringGrad;
  ctx.beginPath();
  ctx.arc(0, 0, radius * 1.12, 0, Math.PI * 2);
  ctx.fill();

  ctx.strokeStyle = 'rgba(234, 188, 92, 0.75)';
  ctx.lineWidth = 4;
  ctx.beginPath();
  ctx.arc(0, 0, radius * 0.94, 0, Math.PI * 2);
  ctx.stroke();

  ctx.strokeStyle = 'rgba(56, 189, 248, 0.45)';
  ctx.lineWidth = 2;
  ctx.beginPath();
  ctx.arc(0, 0, radius * 0.84, 0, Math.PI * 2);
  ctx.stroke();

  // Degree ticks
  for (let i = 0; i < 36; i++) {
    const a = (i / 36) * Math.PI * 2;
    const inner = i % 3 === 0 ? radius * 0.84 : radius * 0.89;
    ctx.strokeStyle = i % 9 === 0 ? 'rgba(253, 224, 71, 0.85)' : 'rgba(226, 232, 240, 0.38)';
    ctx.lineWidth = i % 3 === 0 ? 3 : 1.5;
    ctx.beginPath();
    ctx.moveTo(Math.cos(a) * inner, Math.sin(a) * inner);
    ctx.lineTo(Math.cos(a) * radius * 0.94, Math.sin(a) * radius * 0.94);
    ctx.stroke();
  }

  // Minor diagonal points
  for (let i = 0; i < 8; i++) {
    const a = (i * Math.PI) / 4 + Math.PI / 8;
    ctx.fillStyle = 'rgba(212, 163, 72, 0.55)';
    ctx.beginPath();
    ctx.moveTo(Math.cos(a) * radius * 0.62, Math.sin(a) * radius * 0.62);
    ctx.lineTo(Math.cos(a + 0.16) * radius * 0.16, Math.sin(a + 0.16) * radius * 0.16);
    ctx.lineTo(Math.cos(a - 0.16) * radius * 0.16, Math.sin(a - 0.16) * radius * 0.16);
    ctx.closePath();
    ctx.fill();
  }

  // 4 Secondary intercardinal points
  for (let i = 0; i < 4; i++) {
    const a = (i * Math.PI) / 2 + Math.PI / 4;
    ctx.fillStyle = 'rgba(234, 179, 8, 0.8)';
    ctx.beginPath();
    ctx.moveTo(0, 0);
    ctx.lineTo(Math.cos(a) * radius * 0.78, Math.sin(a) * radius * 0.78);
    ctx.lineTo(Math.cos(a + 0.22) * radius * 0.19, Math.sin(a + 0.22) * radius * 0.19);
    ctx.closePath();
    ctx.fill();

    ctx.fillStyle = 'rgba(133, 77, 14, 0.85)';
    ctx.beginPath();
    ctx.moveTo(0, 0);
    ctx.lineTo(Math.cos(a) * radius * 0.78, Math.sin(a) * radius * 0.78);
    ctx.lineTo(Math.cos(a - 0.22) * radius * 0.19, Math.sin(a - 0.22) * radius * 0.19);
    ctx.closePath();
    ctx.fill();
  }

  // 4 Primary cardinal points (two-tone ivory & deep navy-gold)
  for (let i = 0; i < 4; i++) {
    const a = (i * Math.PI) / 2 - Math.PI / 2;
    ctx.fillStyle = i === 0 ? '#f87171' : '#f8fafc';
    ctx.beginPath();
    ctx.moveTo(0, 0);
    ctx.lineTo(Math.cos(a) * radius * 0.98, Math.sin(a) * radius * 0.98);
    ctx.lineTo(Math.cos(a + 0.24) * radius * 0.22, Math.sin(a + 0.24) * radius * 0.22);
    ctx.closePath();
    ctx.fill();

    ctx.fillStyle = i === 0 ? '#991b1b' : '#1e3a5f';
    ctx.beginPath();
    ctx.moveTo(0, 0);
    ctx.lineTo(Math.cos(a) * radius * 0.98, Math.sin(a) * radius * 0.98);
    ctx.lineTo(Math.cos(a - 0.24) * radius * 0.22, Math.sin(a - 0.24) * radius * 0.22);
    ctx.closePath();
    ctx.fill();
  }

  // Center jewel hub
  ctx.fillStyle = '#fbbf24';
  ctx.beginPath();
  ctx.arc(0, 0, radius * 0.12, 0, Math.PI * 2);
  ctx.fill();
  ctx.fillStyle = '#0f172a';
  ctx.beginPath();
  ctx.arc(0, 0, radius * 0.055, 0, Math.PI * 2);
  ctx.fill();

  ctx.restore();
}

/**
 * Generates high-resolution 2048x4096 procedural playfield artwork (detailed mode)
 * or crisp architectural blueprint grid (greybox mode). 100% original procedural art (PI-1/PI-2).
 */
function createPlayfieldArtworkTexture(table, renderStyle = 'detailed') {
  const wPx = 2048;
  const hPx = 4096;
  const canvas = document.createElement('canvas');
  canvas.width = wPx;
  canvas.height = hPx;
  const ctx = canvas.getContext('2d');

  const W = table?.dimensions?.width || 0.51435;
  const L = table?.dimensions?.length || 1.0668;
  const isShowcase = Boolean(table?.meta?.is_showcase);

  const toCx = (px) => (px / W) * wPx;
  const toCy = (py) => (1.0 - py / L) * hPx;
  const scaleX = wPx / W;

  if (renderStyle === 'greybox') {
    // Engineering Greybox Blueprint Surface
    const bgGrad = ctx.createLinearGradient(0, 0, 0, hPx);
    bgGrad.addColorStop(0, '#18202a');
    bgGrad.addColorStop(0.5, '#1e2733');
    bgGrad.addColorStop(1, '#141a22');
    ctx.fillStyle = bgGrad;
    ctx.fillRect(0, 0, wPx, hPx);

    // Metric grid every 50 mm
    ctx.strokeStyle = 'rgba(148, 163, 184, 0.14)';
    ctx.lineWidth = 2;
    for (let yMm = 0; yMm <= Math.floor(L * 1000); yMm += 50) {
      const cy = toCy(yMm / 1000);
      ctx.beginPath();
      ctx.moveTo(0, cy);
      ctx.lineTo(wPx, cy);
      ctx.stroke();
    }
    for (let xMm = 0; xMm <= Math.floor(W * 1000); xMm += 50) {
      const cx = toCx(xMm / 1000);
      ctx.beginPath();
      ctx.moveTo(cx, 0);
      ctx.lineTo(cx, hPx);
      ctx.stroke();
    }

    // Metric ruler ticks
    ctx.strokeStyle = 'rgba(148, 163, 184, 0.45)';
    ctx.fillStyle = 'rgba(148, 163, 184, 0.72)';
    ctx.font = 'bold 28px monospace';
    ctx.lineWidth = 3;
    for (let yMm = 0; yMm <= Math.floor(L * 1000); yMm += 50) {
      const cy = toCy(yMm / 1000);
      const major = yMm % 100 === 0;
      ctx.beginPath();
      ctx.moveTo(0, cy);
      ctx.lineTo(major ? 44 : 22, cy);
      ctx.stroke();
      if (major && yMm > 0 && yMm < 1050) {
        ctx.textAlign = 'left';
        ctx.fillText(`${yMm}`, 52, cy + 10);
      }
    }

    // Center datum axis
    ctx.strokeStyle = 'rgba(56, 189, 248, 0.25)';
    ctx.setLineDash([20, 18]);
    ctx.lineWidth = 4;
    ctx.beginPath();
    ctx.moveTo(toCx(W * 0.5), 0);
    ctx.lineTo(toCx(W * 0.5), hPx);
    ctx.stroke();
    ctx.setLineDash([]);

    // Collider footprints
    for (const col of table?.colliders || []) {
      if (col.is_sensor || col.role === 'Playfield' || col.role === 'Glass') continue;
      const hint = col.color_hint;
      ctx.strokeStyle = hint
        ? `rgba(${Math.round(hint[0] * 255)}, ${Math.round(hint[1] * 255)}, ${Math.round(hint[2] * 255)}, 0.45)`
        : 'rgba(148, 163, 184, 0.3)';
      ctx.lineWidth = 4;
      if (col.shape?.type === 'Cylinder') {
        const b = readVec3(col.shape.base);
        ctx.beginPath();
        ctx.arc(toCx(b.x), toCy(b.y), col.shape.radius * scaleX, 0, Math.PI * 2);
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

    ctx.fillStyle = 'rgba(226, 232, 240, 0.55)';
    ctx.font = 'bold 48px monospace';
    ctx.textAlign = 'center';
    ctx.fillText((table?.meta?.name || 'GREYBOX ENGINEERING').toUpperCase(), wPx * 0.45, hPx - 165);
    ctx.fillStyle = 'rgba(56, 189, 248, 0.6)';
    ctx.font = 'bold 30px monospace';
    ctx.fillText(
      `SPEC ${(W * 1000).toFixed(1)} x ${(L * 1000).toFixed(1)} MM · SLOPE ${table?.dimensions?.slope_deg ?? 6.5}°`,
      wPx * 0.45,
      hPx - 110
    );
  } else if (isShowcase) {
    // High-Res 2048x4096 Vibrant Coral Reef Showcase Art
    const bgGrad = ctx.createLinearGradient(0, 0, 0, hPx);
    bgGrad.addColorStop(0, '#051d2e');
    bgGrad.addColorStop(0.32, '#0a354b');
    bgGrad.addColorStop(0.65, '#0e4a61');
    bgGrad.addColorStop(1, '#091f2e');
    ctx.fillStyle = bgGrad;
    ctx.fillRect(0, 0, wPx, hPx);

    // Subtle clearcoated maple woodgrain underneath stain
    ctx.strokeStyle = 'rgba(255, 224, 178, 0.04)';
    ctx.lineWidth = 3;
    for (let x = 0; x < wPx; x += 16) {
      ctx.beginPath();
      ctx.moveTo(x, 0);
      ctx.bezierCurveTo(
        x + Math.sin(x * 0.02) * 24,
        hPx * 0.33,
        x - Math.cos(x * 0.015) * 28,
        hPx * 0.66,
        x,
        hPx
      );
      ctx.stroke();
    }

    // Sunlit turquoise caustic rings
    for (let i = 0; i < 8; i++) {
      const cy = 440 + i * 440;
      const rad = ctx.createRadialGradient(wPx * 0.46, cy, 60, wPx * 0.46, cy, 880);
      rad.addColorStop(0, i % 2 === 0 ? 'rgba(34, 211, 238, 0.16)' : 'rgba(251, 146, 60, 0.10)');
      rad.addColorStop(1, 'rgba(0, 0, 0, 0)');
      ctx.fillStyle = rad;
      ctx.beginPath();
      ctx.arc(wPx * 0.46, cy, 880, 0, Math.PI * 2);
      ctx.fill();
    }

    // Coral fans
    const drawCoralFan = (cx, cy, radius, hueA, hueB, branches = 9) => {
      for (let b = 0; b < branches; b++) {
        const ang = -Math.PI * 0.85 + (b / (branches - 1)) * Math.PI * 0.7;
        const ex = cx + Math.cos(ang) * radius;
        const ey = cy + Math.sin(ang) * radius;
        const g = ctx.createLinearGradient(cx, cy, ex, ey);
        g.addColorStop(0, hueA);
        g.addColorStop(1, hueB);
        ctx.strokeStyle = g;
        ctx.lineWidth = 28 - (b % 3) * 5;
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
    drawCoralFan(320, 1020, 400, '#f97316', '#fb7185', 8);
    drawCoralFan(1620, 920, 380, '#fbbf24', '#f97316', 7);
    drawCoralFan(420, 2660, 350, '#2dd4bf', '#38bdf8', 7);

    drawCompassRose(ctx, toCx(0.235), toCy(0.285), 210);

    // Sweeping center reef chevrons
    ctx.strokeStyle = 'rgba(253, 224, 71, 0.48)';
    ctx.lineWidth = 11;
    for (let k = 0; k < 5; k++) {
      const y = 2660 - k * 270;
      ctx.beginPath();
      ctx.moveTo(wPx * 0.36, y + 70);
      ctx.lineTo(wPx * 0.46, y);
      ctx.lineTo(wPx * 0.56, y + 70);
      ctx.stroke();
    }
  } else {
    // =========================================================================
    // DEEP ATLANTIC NAUTICAL DETAILED PLAYFIELD ARTWORK (2048x4096, 100% Original PI-2)
    // =========================================================================

    // 1. Rich Atlantic depth ocean gradient (abyssal navy -> teal shallows -> coastal cove)
    const bgGrad = ctx.createLinearGradient(0, 0, 0, hPx);
    bgGrad.addColorStop(0.0, '#092d42');
    bgGrad.addColorStop(0.24, '#0d435d');
    bgGrad.addColorStop(0.55, '#092e44');
    bgGrad.addColorStop(0.82, '#061c2e');
    bgGrad.addColorStop(1.0, '#04121f');
    ctx.fillStyle = bgGrad;
    ctx.fillRect(0, 0, wPx, hPx);

    // 2. Golden sandy beach coves & turquoise surf foam along upper shot arches
    const drawBeachCove = (cx, cy, rx, ry, rot) => {
      ctx.save();
      ctx.translate(cx, cy);
      ctx.rotate(rot);

      // Turquoise shallow halo
      const shallowGrad = ctx.createRadialGradient(0, 0, rx * 0.35, 0, 0, rx * 1.42);
      shallowGrad.addColorStop(0, 'rgba(34, 211, 238, 0.38)');
      shallowGrad.addColorStop(0.65, 'rgba(20, 134, 168, 0.18)');
      shallowGrad.addColorStop(1, 'rgba(13, 59, 82, 0)');
      ctx.fillStyle = shallowGrad;
      ctx.beginPath();
      ctx.ellipse(0, 0, rx * 1.42, ry * 1.42, 0, 0, Math.PI * 2);
      ctx.fill();

      // White shoreline surf foam line
      ctx.strokeStyle = 'rgba(224, 247, 255, 0.55)';
      ctx.lineWidth = 10;
      ctx.beginPath();
      ctx.ellipse(0, 0, rx * 1.04, ry * 1.04, 0, 0, Math.PI * 2);
      ctx.stroke();

      // Warm golden sand bank
      const sandGrad = ctx.createRadialGradient(0, -ry * 0.15, rx * 0.1, 0, 0, rx);
      sandGrad.addColorStop(0, '#e9cc8c');
      sandGrad.addColorStop(0.7, '#cfa45f');
      sandGrad.addColorStop(1, '#9e773e');
      ctx.fillStyle = sandGrad;
      ctx.beginPath();
      ctx.ellipse(0, 0, rx * 0.96, ry * 0.96, 0, 0, Math.PI * 2);
      ctx.fill();

      ctx.restore();
    };

    // Upper sandy shoals around upper-left / top / upper-right coves
    drawBeachCove(toCx(0.06), toCy(0.95), 340, 230, -0.35);
    drawBeachCove(toCx(0.41), toCy(0.96), 310, 200, 0.3);
    drawBeachCove(toCx(0.24), toCy(1.03), 380, 170, 0.0);

    // 3. Stylized nautical bathymetric depth contour lines & chart graticule
    ctx.strokeStyle = 'rgba(125, 211, 252, 0.10)';
    ctx.lineWidth = 3;
    for (let x = 180; x < wPx - 140; x += 260) {
      ctx.beginPath();
      ctx.moveTo(x, 0);
      ctx.lineTo(x, hPx);
      ctx.stroke();
    }
    for (let y = 240; y < hPx - 200; y += 300) {
      ctx.beginPath();
      ctx.moveTo(0, y);
      ctx.lineTo(wPx, y);
      ctx.stroke();
    }

    // Organic bathymetric contour loops
    const contourCenterX = toCx(0.235);
    const contourCenterY = toCy(0.54);
    for (let r = 1; r <= 9; r++) {
      const rx = 180 + r * 125;
      const ry = 240 + r * 170;
      ctx.strokeStyle = r % 2 === 0 ? 'rgba(56, 189, 248, 0.16)' : 'rgba(14, 165, 233, 0.09)';
      ctx.lineWidth = r % 3 === 0 ? 5 : 2.5;
      ctx.beginPath();
      ctx.ellipse(contourCenterX, contourCenterY, rx, ry, 0.08 * Math.sin(r), 0, Math.PI * 2);
      ctx.stroke();
    }

    // 4. Sunlit ocean caustic web across mid/upper water
    ctx.save();
    let seed = 4242;
    const rand = () => {
      seed = (seed * 1664525 + 1013904223) >>> 0;
      return seed / 4294967296;
    };
    for (let i = 0; i < 42; i++) {
      const cx = rand() * wPx * 0.9;
      const cy = 360 + rand() * (hPx - 1100);
      const rad = 110 + rand() * 240;
      const g = ctx.createRadialGradient(cx, cy, rad * 0.45, cx, cy, rad);
      g.addColorStop(0, 'rgba(56, 189, 248, 0.0)');
      g.addColorStop(0.75, 'rgba(125, 211, 252, 0.075)');
      g.addColorStop(1, 'rgba(56, 189, 248, 0.0)');
      ctx.fillStyle = g;
      ctx.beginPath();
      ctx.arc(cx, cy, rad, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.restore();

    // 5. Fine clearcoat maple woodgrain subtly visible through ocean stain
    ctx.strokeStyle = 'rgba(255, 232, 194, 0.032)';
    ctx.lineWidth = 3;
    for (let x = 0; x < wPx; x += 18) {
      ctx.beginPath();
      ctx.moveTo(x, 0);
      ctx.bezierCurveTo(
        x + Math.sin(x * 0.015) * 26,
        hPx * 0.35,
        x - Math.cos(x * 0.012) * 26,
        hPx * 0.7,
        x,
        hPx
      );
      ctx.stroke();
    }

    // 6. Wooden Dock Planks painted beneath any UpperPlayfield footprint
    for (const col of table?.colliders || []) {
      if (col.role === 'UpperPlayfield' && col.shape) {
        let minX = 0;
        let maxX = 0;
        let minY = 0;
        let maxY = 0;
        if (col.shape.type === 'Plane' && col.shape.bounds_min && col.shape.bounds_max) {
          const b0 = readVec3(col.shape.bounds_min);
          const b1 = readVec3(col.shape.bounds_max);
          minX = Math.min(b0.x, b1.x);
          maxX = Math.max(b0.x, b1.x);
          minY = Math.min(b0.y, b1.y);
          maxY = Math.max(b0.y, b1.y);
        } else if (col.shape.type === 'Box' && col.shape.center && col.shape.half_extents) {
          const c = readVec3(col.shape.center);
          const he = readVec3(col.shape.half_extents);
          minX = c.x - he.x;
          maxX = c.x + he.x;
          minY = c.y - he.y;
          maxY = c.y + he.y;
        }
        if (maxX > minX && maxY > minY) {
          const x0 = toCx(minX) - 24;
          const x1 = toCx(maxX) + 24;
          const yTop = toCy(maxY) - 24;
          const yBot = toCy(minY) + 24;
          ctx.save();
          ctx.fillStyle = 'rgba(42, 26, 15, 0.55)';
          ctx.fillRect(x0, yTop, x1 - x0, yBot - yTop);
          ctx.strokeStyle = 'rgba(180, 128, 72, 0.35)';
          ctx.lineWidth = 4;
          for (let px = x0; px < x1; px += 38) {
            ctx.beginPath();
            ctx.moveTo(px, yTop);
            ctx.lineTo(px, yBot);
            ctx.stroke();
          }
          ctx.strokeStyle = 'rgba(234, 179, 8, 0.45)';
          ctx.lineWidth = 5;
          ctx.strokeRect(x0, yTop, x1 - x0, yBot - yTop);
          ctx.restore();
        }
      }
    }

    // 7. Dramatic Painted Semi-Circular Chum Line Trench & Red "Blood in the Water" Zone
    // Dynamically anchored to the horizontal motorized fin mechanism if present!
    const finMech = (table?.mechanisms || []).find(
      (m) =>
        m.type === 'MotorizedTarget' &&
        (String(m.id || '').toLowerCase().includes('fin') ||
          String(m.id || '').toLowerCase().includes('chum'))
    );
    let finMidX = 0.23;
    let finMidY = 0.485;
    let finSpan = 0.11;
    if (finMech?.path?.length >= 2) {
      const p0 = readVec3(finMech.path[0]);
      const p1 = readVec3(finMech.path[finMech.path.length - 1]);
      finMidX = (p0.x + p1.x) * 0.5;
      finMidY = (p0.y + p1.y) * 0.5;
      finSpan = Math.max(0.08, Math.hypot(p1.x - p0.x, p1.y - p0.y));
    }

    const finCx = toCx(finMidX);
    const finCy = toCy(finMidY);
    const arcR = Math.max(195, finSpan * scaleX * 0.62);

    // Crimson diffusion glow ("blood in the water") behind the fin track
    const bloodGrad = ctx.createRadialGradient(finCx, finCy - 45, 25, finCx, finCy - 40, arcR * 1.65);
    bloodGrad.addColorStop(0, 'rgba(220, 38, 38, 0.55)');
    bloodGrad.addColorStop(0.45, 'rgba(153, 27, 27, 0.34)');
    bloodGrad.addColorStop(0.8, 'rgba(127, 29, 29, 0.12)');
    bloodGrad.addColorStop(1, 'rgba(127, 29, 29, 0.0)');
    ctx.fillStyle = bloodGrad;
    ctx.beginPath();
    ctx.arc(finCx, finCy - 40, arcR * 1.65, 0, Math.PI * 2);
    ctx.fill();

    // Recessed dark mechanical track trench + crimson/amber warning arc
    ctx.save();
    ctx.strokeStyle = '#060a10';
    ctx.lineWidth = 34;
    ctx.lineCap = 'round';
    ctx.beginPath();
    ctx.arc(finCx, finCy + arcR * 0.38, arcR, Math.PI * 1.18, Math.PI * 1.82);
    ctx.stroke();

    // Warning danger stripes hugging the Chum Line arc
    ctx.strokeStyle = 'rgba(239, 68, 68, 0.85)';
    ctx.lineWidth = 10;
    ctx.setLineDash([24, 16]);
    ctx.beginPath();
    ctx.arc(finCx, finCy + arcR * 0.38, arcR + 26, Math.PI * 1.16, Math.PI * 1.84);
    ctx.stroke();

    ctx.strokeStyle = 'rgba(251, 191, 36, 0.72)';
    ctx.lineWidth = 6;
    ctx.setLineDash([14, 22]);
    ctx.beginPath();
    ctx.arc(finCx, finCy + arcR * 0.38, arcR - 26, Math.PI * 1.18, Math.PI * 1.82);
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.restore();

    // 8. Painted 16-Point Nautical Compass Rose Medallion above the main lower flippers
    const lowerFlips = (table?.mechanisms || []).filter(
      (m) => m.type === 'Flipper' && readVec3(m.pivot).y < 0.28
    );
    let compassX = 0.235;
    let compassY = 0.31;
    if (lowerFlips.length >= 2) {
      const p0 = readVec3(lowerFlips[0].pivot);
      const p1 = readVec3(lowerFlips[1].pivot);
      compassX = (p0.x + p1.x) * 0.5;
      compassY = Math.max(p0.y, p1.y) + 0.165;
    }
    drawCompassRose(ctx, toCx(compassX), toCy(compassY), 235);

    // 9. Crisp Painted Shot Lane Outlines & Directional Chevrons around Arrow Inserts
    for (const lamp of table?.wiring?.lamps || []) {
      if (lamp.kind !== 'Insert') continue;
      if (classifyInsertShape(lamp) !== 'arrow') continue;
      const lp = readVec3(lamp.pos);
      if (lp.z > 0.02) continue; // skip upper deck inserts on main playfield
      const lx = toCx(lp.x);
      const ly = toCy(lp.y);
      const c = lamp.default_color || [1, 0.75, 0.2];
      const rgba = (a) => `rgba(${Math.round(c[0] * 255)}, ${Math.round(c[1] * 255)}, ${Math.round(c[2] * 255)}, ${a})`;

      // Subtle painted shot guide chevrons leading up-lane from each arrow insert
      ctx.save();
      ctx.strokeStyle = rgba(0.42);
      ctx.lineWidth = 7;
      ctx.lineCap = 'round';
      for (let step = 1; step <= 2; step++) {
        const cy = ly - 58 - step * 34;
        ctx.beginPath();
        ctx.moveTo(lx - 32, cy + 20);
        ctx.lineTo(lx, cy);
        ctx.lineTo(lx + 32, cy + 20);
        ctx.stroke();
      }
      ctx.restore();
    }

    // 10. Crisp Painted Inlane / Outlane Graphic Trim & Pinball Border Accent
    ctx.save();
    ctx.strokeStyle = 'rgba(245, 158, 11, 0.42)';
    ctx.lineWidth = 8;
    // Left inlane/outlane accent sweep
    ctx.beginPath();
    ctx.moveTo(toCx(0.024), toCy(0.36));
    ctx.lineTo(toCx(0.024), toCy(0.18));
    ctx.moveTo(toCx(0.067), toCy(0.36));
    ctx.lineTo(toCx(0.067), toCy(0.22));
    ctx.lineTo(toCx(0.155), toCy(0.155));
    // Right inlane/outlane accent sweep
    ctx.moveTo(toCx(0.446), toCy(0.36));
    ctx.lineTo(toCx(0.446), toCy(0.18));
    ctx.moveTo(toCx(0.403), toCy(0.36));
    ctx.lineTo(toCx(0.403), toCy(0.22));
    ctx.lineTo(toCx(0.315), toCy(0.155));
    ctx.stroke();
    ctx.restore();
  }

  // =========================================================================
  // BRUSHED-STEEL SHOOTER LANE GAUGE TRACK (Detailed mode, both tables)
  // =========================================================================
  if (renderStyle !== 'greybox') {
    const shooterX = toCx(0.469);
    const laneW = wPx - shooterX;
    const trackGrad = ctx.createLinearGradient(shooterX, 0, wPx, 0);
    trackGrad.addColorStop(0, '#101822');
    trackGrad.addColorStop(0.5, '#1e2c3b');
    trackGrad.addColorStop(1, '#0d141d');
    ctx.fillStyle = trackGrad;
    ctx.fillRect(shooterX, toCy(0.84), laneW, hPx - toCy(0.84));

    // Brass dividing stripe along shooter wall
    ctx.strokeStyle = '#f59e0b';
    ctx.lineWidth = 6;
    ctx.beginPath();
    ctx.moveTo(shooterX, toCy(0.84));
    ctx.lineTo(shooterX, hPx);
    ctx.stroke();

    // Skill-shot pull calibration markers along shooter lane
    const zones = [
      { py: 0.16, label: 'FULL', col: '#ef4444' },
      { py: 0.24, label: 'MED', col: '#f59e0b' },
      { py: 0.32, label: 'SOFT', col: '#22d3ee' },
    ];
    for (let py = 0.12; py <= 0.68; py += 0.025) {
      const cy = toCy(py);
      ctx.strokeStyle = 'rgba(226, 232, 240, 0.34)';
      ctx.lineWidth = 3;
      ctx.beginPath();
      ctx.moveTo(shooterX + 12, cy);
      ctx.lineTo(shooterX + laneW * 0.42, cy);
      ctx.stroke();
    }
    ctx.font = 'bold 24px monospace';
    ctx.textAlign = 'center';
    for (const z of zones) {
      const cy = toCy(z.py);
      ctx.fillStyle = z.col;
      ctx.fillRect(shooterX + 10, cy - 3, laneW - 20, 6);
      ctx.fillText(z.label, shooterX + laneW * 0.52, cy - 12);
    }
  }

  // =========================================================================
  // RECESSED DARK INSERT BEZELS PAINTED INTO CLEARCOAT
  // =========================================================================
  for (const lamp of table?.wiring?.lamps || []) {
    if (lamp.kind !== 'Insert') continue;
    const p = readVec3(lamp.pos);
    if (p.z > 0.02) continue; // elevated upper-deck inserts sit on upper deck, not main playfield
    const cx = toCx(p.x);
    const cy = toCy(p.y);
    const c = lamp.default_color || [1, 0.8, 0.3];
    const kind = classifyInsertShape(lamp);

    ctx.save();
    ctx.translate(cx, cy);
    ctx.strokeStyle = `rgba(${Math.round(c[0] * 255)}, ${Math.round(c[1] * 255)}, ${Math.round(c[2] * 255)}, 0.78)`;
    ctx.fillStyle = 'rgba(4, 8, 14, 0.78)';
    ctx.lineWidth = 6;

    if (kind === 'arrow') {
      ctx.beginPath();
      ctx.moveTo(0, -68);
      ctx.lineTo(44, 42);
      ctx.lineTo(0, 22);
      ctx.lineTo(-44, 42);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();
    } else if (kind === 'diamond') {
      ctx.beginPath();
      ctx.moveTo(0, -44);
      ctx.lineTo(34, 0);
      ctx.lineTo(0, 44);
      ctx.lineTo(-34, 0);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();
    } else {
      ctx.beginPath();
      ctx.arc(0, 0, 38, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
    }
    ctx.restore();
  }

  const tex = new THREE.CanvasTexture(canvas);
  tex.colorSpace = THREE.SRGBColorSpace;
  tex.anisotropy = 8;
  return tex;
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
    this.renderer.shadowMap.autoUpdate = false;
    this.renderer.shadowMap.type = THREE.PCFSoftShadowMap;
    this.renderer.toneMapping = THREE.ACESFilmicToneMapping;
    this.renderer.toneMappingExposure = 1.08;
    this.renderer.outputColorSpace = THREE.SRGBColorSpace;

    this.scene = new THREE.Scene();
    this.scene.background = new THREE.Color(0x06090f);

    this.tableWidth = 0.51435;
    this.tableLength = 1.0668;
    this.glassHeight = 0.165;

    this.renderStyle = 'detailed'; // 'detailed' | 'greybox'
    this.currentTablePkg = null;

    this.glassReflectionEnabled = true;
    this.motionBlurEnabled = false;
    this.actionPressed = false;

    // Lightweight throttled reflection cube camera for chrome steel balls (RD-1)
    this.cubeRenderTarget = new THREE.WebGLCubeRenderTarget(128, {
      generateMipmaps: true,
      minFilter: THREE.LinearMipmapLinearFilter,
      type: THREE.UnsignedByteType,
    });
    this.cubeCamera = new THREE.CubeCamera(0.02, 4.0, this.cubeRenderTarget);
    this.scene.add(this.cubeCamera);
    this._renderFrameCount = 0;
    this._cubeDirty = true;
    this._shadowDirty = true;
    this._lastCubePos = new THREE.Vector3(999, 999, 999);
    this._colliderMatCache = new Map();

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
    this.cabinetAssembly = null;
    this.glassMesh = null;
    this.playfieldTexture = null;

    this.ballMaterial = new THREE.MeshStandardMaterial({
      color: 0xf6f9fc,
      metalness: 1.0,
      roughness: 0.035,
      roughnessMap: this.microScuffTex,
      envMap: this.cubeRenderTarget.texture,
      envMapIntensity: 1.5,
    });

    this._buildFallbackBenchScene();
  }

  /**
   * Generates a rich HDR studio environment map via Three.js RoomEnvironment + PMREMGenerator
   * so chrome steel balls, stainless ramps, and wireforms gleam authentically.
   */
  _buildEnvironmentMap() {
    const pmrem = new THREE.PMREMGenerator(this.renderer);
    pmrem.compileEquirectangularShader();
    const roomEnv = new RoomEnvironment();
    const envRT = pmrem.fromScene(roomEnv, 0.04);
    this.scene.environment = envRT.texture;
    if ('environmentIntensity' in this.scene) {
      this.scene.environmentIntensity = 0.75;
    }
    roomEnv.dispose();
    pmrem.dispose();
  }

  /**
   * Balanced moody arcade lighting: angled warm key + cool rim + 2 edge GI lights + 2 pooled dynamic accent lights.
   * Keeps total PointLight count fixed at 4 (zero shader recompiles, fast fragment shading, zero center glare hotspot).
   */
  _buildLighting() {
    const hemi = new THREE.HemisphereLight(0xc2dcf5, 0x101824, 0.42);
    this.scene.add(hemi);

    // Primary angled warm key light (off-center so reflections fall off naturally without center glare)
    const keyLight = new THREE.DirectionalLight(0xfff1dc, 1.18);
    keyLight.position.set(-0.55, 1.12, 0.58);
    keyLight.castShadow = true;
    keyLight.shadow.mapSize.set(1024, 1024);
    keyLight.shadow.camera.near = 0.2;
    keyLight.shadow.camera.far = 3.2;
    keyLight.shadow.camera.left = -0.52;
    keyLight.shadow.camera.right = 0.52;
    keyLight.shadow.camera.top = 0.76;
    keyLight.shadow.camera.bottom = -0.76;
    keyLight.shadow.bias = -0.0004;
    keyLight.shadow.normalBias = 0.004;
    this.scene.add(keyLight);

    // Cool oceanic rim light from upper-right backbox edge for crisp metallic highlights
    const rimLight = new THREE.DirectionalLight(0x7cc8ff, 0.62);
    rimLight.position.set(0.62, 0.72, -0.82);
    this.scene.add(rimLight);

    // 2 wide, elevated warm/cool cabinet GI lights (positioned outside playfield footprint to prevent Top-Down specular hotspots)
    const upperGi = new THREE.PointLight(0xd8efff, 0.38, 1.5, 2.0);
    upperGi.position.set(-0.36, 0.38, -0.44);
    const lowerGi = new THREE.PointLight(0xffebd0, 0.36, 1.5, 2.0);
    lowerGi.position.set(0.36, 0.38, 0.44);
    this.scene.add(upperGi, lowerGi);
    this.giLights = [upperGi, lowerGi];

    // Fixed pool of 2 dynamic accent PointLights driven by brightest active flashers / pop bumpers
    this.dynamicLights = [];
    for (let i = 0; i < 2; i++) {
      const dl = new THREE.PointLight(0xf59e0b, 0.0, 0.55, 2.0);
      dl.position.set(0, 0.12, 0);
      this.scene.add(dl);
      this.dynamicLights.push(dl);
    }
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

  setRenderStyle(style) {
    const next = style === 'greybox' ? 'greybox' : 'detailed';
    if (next === this.renderStyle) return;
    this.renderStyle = next;
    if (this.currentTablePkg) {
      this.loadTable(this.currentTablePkg);
    }
  }

  setActionPressed(active) {
    this.actionPressed = Boolean(active);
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
    this.currentTablePkg = table;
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
    this.cabinetAssembly = null;
    this.glassMesh = null;
    this._colliderMatCache.clear();
    this._cubeDirty = true;
    this._shadowDirty = true;
    this._lastCubePos.set(999, 999, 999);

    if (this.playfieldTexture) {
      this.playfieldTexture.dispose();
      this.playfieldTexture = null;
    }

    const dims = table.dimensions || {};
    const W = (this.tableWidth = dims.width || 0.51435);
    const L = (this.tableLength = dims.length || 1.0668);
    this.glassHeight = dims.glass_height || 0.165;
    const isShowcase = Boolean(table?.meta?.is_showcase);
    const detailed = this.renderStyle !== 'greybox';

    this.cameraRig.setDimensions({ width: W, length: L });

    const matMap = new Map();
    for (const m of table.materials || []) {
      matMap.set(m.id, m);
    }

    // 1. Lacquered Clearcoat Playfield Wood Slab (RD-3)
    this.playfieldTexture = createPlayfieldArtworkTexture(table, this.renderStyle);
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

    // Balanced satin-clearcoat: deep colors & rich sheen with zero specular white glare blowout!
    const pfMat = new THREE.MeshPhysicalMaterial({
      map: this.playfieldTexture,
      roughness: 0.34,
      metalness: 0.02,
      clearcoat: 0.72,
      clearcoatRoughness: 0.22,
      reflectivity: 0.42,
      envMapIntensity: 0.36,
    });
    const pfMesh = new THREE.Mesh(pfGeo, pfMat);
    pfMesh.position.set(0, -0.009, 0);
    pfMesh.receiveShadow = true;
    this.tableStaticGroup.add(pfMesh);

    // 2. Full Cabinet Assembly: Siderails, Mirror Blades, Lockdown Bar + Action Button, Apron, Backbox
    this.cabinetAssembly = buildCabinetAssembly({
      W,
      L,
      glassH: this.glassHeight,
      isShowcase,
      renderStyle: this.renderStyle,
    });
    this.tableStaticGroup.add(this.cabinetAssembly.group);

    // Pre-scan mechanisms for cross-referencing (e.g., single pop bumper barrel style, boat bash lane)
    const allMechs = table.mechanisms || [];
    const popCenters = allMechs
      .filter((m) => m.type === 'PopBumper')
      .map((m) => readVec3(m.center));
    const popCount = popCenters.length;
    const hasBoatMechanism = allMechs.some(
      (m) => m.type === 'CaptiveBall' && m.mode?.kind === 'Lane' && String(m.id || '').toLowerCase().includes('boat')
    );

    // 3. Static Colliders (with generic sculpture matching for detailed mode!)
    for (const col of table.colliders || []) {
      if (col.visible === false || col.is_sensor) continue;
      if (col.role === 'Playfield' && col.shape?.type === 'Plane') continue;
      if (col.role === 'Glass') continue;
      // Hide redundant raw wall boxes since cabinet assembly renders detailed walls/apron
      if (
        col.role === 'Wall' &&
        (col.id === 'col_wall_left' ||
          col.id === 'col_wall_right' ||
          col.id === 'col_wall_top' ||
          col.id === 'col_wall_bottom')
      ) {
        continue;
      }

      const lowColId = String(col.id || '').toLowerCase();
      if (detailed) {
        // Hide redundant physics wireform guard capsules (WireformRail already draws smooth chrome tubes)
        if (lowColId.includes('wireform_guard')) continue;
        // Hide raw boat guide primitives when the sculpted wooden skiff hull replaces them
        if (
          hasBoatMechanism &&
          (lowColId.includes('boat_rail') ||
            lowColId.includes('boat_backstop') ||
            lowColId.includes('boat_bow') ||
            lowColId.includes('boat_hull_cover'))
        ) {
          continue;
        }
        // Avoid double-stacked barrel when a barrel toy cylinder sits directly atop a barrel-style PopBumper
        if (
          col.shape?.type === 'Cylinder' &&
          (lowColId.includes('barrel') || lowColId.includes('buoy'))
        ) {
          const b = readVec3(col.shape.base);
          const sitsOnPop = popCenters.some((pc) => Math.hypot(pc.x - b.x, pc.y - b.y) < 0.03);
          if (sitsOnPop) continue;
        }
      }

      const obj = this._createColliderMesh(col, matMap.get(col.material_id), W, L, isShowcase);
      if (obj) {
        this.tableStaticGroup.add(obj);
      }
    }

    // 4. Mechanisms (Sculpted Dynamic Groups)
    for (const mech of allMechs) {
      this._createMechanismVisual(mech, matMap.get(mech.material_id), W, L, isShowcase, popCount);
    }

    // 5. Shaped Illuminated LED Inserts, GI, Flashers, Accents
    for (const lamp of table.wiring?.lamps || []) {
      this._createLampVisual(lamp, W, L);
    }

    // 6. Subtle Anti-Reflective Playfield Glass Layer (RD-5)
    const glassGeo = new THREE.PlaneGeometry(W, L);
    glassGeo.rotateX(-Math.PI * 0.5);
    const glassMat = new THREE.MeshPhysicalMaterial({
      color: 0xdff4ff,
      transparent: true,
      opacity: 0.024,
      roughness: 0.22,
      metalness: 0.02,
      reflectivity: 0.32,
      clearcoat: 0.32,
      clearcoatRoughness: 0.24,
      envMapIntensity: 0.28,
      depthWrite: false,
      side: THREE.DoubleSide,
    });
    this.glassMesh = new THREE.Mesh(glassGeo, glassMat);
    this.glassMesh.position.set(0, this.glassHeight, 0);
    this.glassMesh.visible = this.glassReflectionEnabled;
    this.tableStaticGroup.add(this.glassMesh);
  }

  _materialForCollider(col, matDef, isShowcase) {
    const surf = matDef?.surface_kind || 'Plastic';
    const role = col.role || 'Wall';
    const hint = col.color_hint;
    const detailed = this.renderStyle !== 'greybox';
    const lowId = String(col.id || '').toLowerCase();
    const isLip = role === 'Ramp' && (surf === 'Metal' || lowId.includes('_lip'));
    const cacheKey = `${role}|${surf}|${isLip}|${detailed}|${isShowcase}|${hint ? hint.map((v) => Math.round(v * 20)).join(',') : 'none'}`;
    if (this._colliderMatCache.has(cacheKey)) {
      return this._colliderMatCache.get(cacheKey);
    }

    let mat;
    if (role === 'Wireform' || surf === 'Wireform') {
      mat = new THREE.MeshStandardMaterial({
        color: 0xeef4fc,
        metalness: 1.0,
        roughness: 0.06,
      });
    } else if (role === 'Ramp') {
      if (isLip) {
        mat = new THREE.MeshStandardMaterial({
          color: detailed ? 0xdbe5f0 : hint ? colorFromHint(hint) : 0xcbd5e1,
          metalness: 0.94,
          roughness: 0.16,
          side: THREE.DoubleSide,
        });
      } else if (detailed && !isShowcase) {
        mat = new THREE.MeshPhysicalMaterial({
          color: 0xb9d6ea,
          metalness: 0.35,
          roughness: 0.12,
          transparent: true,
          opacity: 0.62,
          clearcoat: 1.0,
          clearcoatRoughness: 0.08,
          side: THREE.DoubleSide,
        });
      } else {
        mat = new THREE.MeshPhysicalMaterial({
          color: hint ? colorFromHint(hint) : isShowcase ? 0x38bdf8 : 0x94a3b8,
          transparent: true,
          opacity: hint && hint[3] < 0.99 ? hint[3] : 0.52,
          roughness: 0.08,
          metalness: 0.08,
          clearcoat: 1.0,
          depthWrite: false,
          side: THREE.DoubleSide,
        });
      }
    } else if (role === 'UpperPlayfield') {
      mat = new THREE.MeshStandardMaterial({
        color: detailed ? 0xe5edf6 : hint ? colorFromHint(hint) : 0x64748b,
        metalness: detailed ? 0.88 : 0.2,
        roughness: detailed ? 0.18 : 0.35,
      });
    } else if (role === 'Rail' || role === 'Guide' || role === 'Arch' || role === 'ShooterLane') {
      mat = new THREE.MeshStandardMaterial({
        color: detailed ? 0xdce6f2 : hint ? colorFromHint(hint) : 0x94a3b8,
        metalness: 0.92,
        roughness: 0.18,
      });
    } else if (surf === 'Rubber') {
      mat = new THREE.MeshStandardMaterial({
        color: hint ? colorFromHint(hint) : 0xf1f5f9,
        roughness: 0.78,
        metalness: 0.02,
      });
    } else if (surf === 'Metal') {
      mat = new THREE.MeshStandardMaterial({
        color: hint ? colorFromHint(hint) : 0xdbe6f2,
        metalness: 0.92,
        roughness: 0.18,
      });
    } else if (surf === 'Plastic') {
      const alpha = hint && hint[3] !== undefined ? hint[3] : 0.9;
      mat = new THREE.MeshPhysicalMaterial({
        color: hint ? colorFromHint(hint) : isShowcase ? 0x0ea5e9 : 0x475569,
        transparent: alpha < 0.98,
        opacity: alpha,
        roughness: 0.16,
        metalness: 0.05,
        clearcoat: 0.9,
      });
    } else {
      mat = new THREE.MeshStandardMaterial({
        color: hint ? colorFromHint(hint) : 0x64748b,
        roughness: 0.5,
        metalness: 0.18,
      });
    }

    this._colliderMatCache.set(cacheKey, mat);
    return mat;
  }

  _createColliderMesh(col, matDef, W, L, isShowcase) {
    const shape = col.shape;
    if (!shape) return null;

    const detailed = this.renderStyle !== 'greybox';
    const lowId = String(col.id || '').toLowerCase();

    // --- GENERIC PROCEDURAL SCULPTURE MATCHES FOR STATIC COLLIDERS ---

    // 1. Elevated Ship Deck (UpperPlayfield Plane or Deck Box)
    if (col.role === 'UpperPlayfield' && (shape.type === 'Plane' || (shape.type === 'Box' && lowId.includes('deck')))) {
      let bmin;
      let bmax;
      if (shape.type === 'Plane' && shape.bounds_min && shape.bounds_max) {
        bmin = readVec3(shape.bounds_min);
        bmax = readVec3(shape.bounds_max);
      } else if (shape.type === 'Box') {
        const c = readVec3(shape.center);
        const he = readVec3(shape.half_extents);
        bmin = { x: c.x - he.x, y: c.y - he.y, z: c.z - he.z };
        bmax = { x: c.x + he.x, y: c.y + he.y, z: c.z + he.z };
      }
      if (bmin && bmax) {
        return buildUpperDeckAssembly({ bmin, bmax, W, L, renderStyle: this.renderStyle });
      }
    }

    // 2. Illuminated Coastal Shack (`*shack*` or elevated Toy box above playfield)
    if (
      detailed &&
      shape.type === 'Box' &&
      (lowId.includes('shack') ||
        lowId.includes('house') ||
        lowId.includes('cabin') ||
        (col.role === 'Toy' && readVec3(shape.center).z > 0.04))
    ) {
      const he = readVec3(shape.half_extents);
      const center3D = pfTo3D(shape.center, W, L);
      const shack = buildCoastalShackSculpt({ halfExtents: he, center3D });
      shack.position.copy(center3D);
      if (shape.rotation) pfQuatTo3D(shape.rotation, shack.quaternion);
      return shack;
    }

    // 3. Yellow Buoy / Barrel Toy Cylinder (`*barrel*` or `*buoy*`)
    if (detailed && shape.type === 'Cylinder' && (lowId.includes('barrel') || lowId.includes('buoy'))) {
      const base = pfTo3D(shape.base, W, L);
      const { group: barrel } = buildYellowBarrelSculpt({
        r: shape.radius || 0.016,
        h: shape.height || 0.038,
      });
      barrel.position.copy(base);
      return barrel;
    }

    // 4. Chrome Star-Post with Rubber Sleeve & Hex Acorn Nut for `Post` cylinders
    if (detailed && col.role === 'Post' && shape.type === 'Cylinder') {
      const base = pfTo3D(shape.base, W, L);
      const r = shape.radius || 0.0065;
      const h = Math.max(0.014, shape.height || 0.028);
      const postGroup = new THREE.Group();
      postGroup.position.copy(base);
      const chromeMat = new THREE.MeshStandardMaterial({ color: 0xe8eff8, metalness: 0.96, roughness: 0.1 });
      const rubberMat = new THREE.MeshStandardMaterial({ color: 0xf8fafc, roughness: 0.78 });

      const core = new THREE.Mesh(new THREE.CylinderGeometry(r * 0.65, r * 0.78, h, 14), chromeMat);
      core.position.y = h * 0.5;
      core.castShadow = true;
      const sleeve = new THREE.Mesh(new THREE.CylinderGeometry(r, r, h * 0.55, 16), rubberMat);
      sleeve.position.y = h * 0.48;
      const nut = new THREE.Mesh(new THREE.CylinderGeometry(r * 0.55, r * 0.55, 0.005, 6), chromeMat);
      nut.position.y = h + 0.0025;
      postGroup.add(core, sleeve, nut);
      return postGroup;
    }

    // --- STANDARD GEOMETRY COLLIDERS ---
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

      // Add stainless illuminated archway gate at ramp entrances
      if (col.role === 'Ramp') {
        const arch = buildRampEntranceArch({ col, mesh, pfTo3D, W, L, renderStyle: this.renderStyle });
        if (arch) {
          const rampGroup = new THREE.Group();
          rampGroup.add(mesh, arch);
          return rampGroup;
        }
      }
      return mesh;
    }

    if (shape.type === 'WireformRail') {
      return buildWireformAssembly({ shape, material, pfTo3D, W, L });
    }

    return null;
  }

  _createMechanismVisual(mech, matDef, W, L, isShowcase, popCount = 1) {
    const type = mech.type;
    const detailed = this.renderStyle !== 'greybox';
    const lowId = String(mech.id || '').toLowerCase();

    if (type === 'Flipper') {
      const pivot = pfTo3D(mech.pivot, W, L);
      const len = mech.length || 0.068;
      const baseR = mech.base_radius || 0.011;
      const tipR = mech.tip_radius || 0.006;
      const h = mech.height || 0.025;

      const { group, batMat, rubberMat } = buildFlipperAssembly({
        len,
        baseR,
        tipR,
        h,
        colorHint: mech.color_hint,
        isShowcase,
        renderStyle: this.renderStyle,
      });
      group.position.copy(pivot);
      group.rotation.y = mech.rest_angle_rad || 0;

      this.mechanismsGroup.add(group);
      this.flipperVisuals.set(mech.id, { group, batMat, rubberMat, mech });
      return;
    }

    if (type === 'Slingshot') {
      const verts = (mech.vertices || []).map((v) => pfTo3D(v, W, L));
      const postR = mech.post_radius || 0.007;
      const h = mech.height || 0.028;

      const { group, capMat } = buildSlingshotAssembly({
        verts,
        postR,
        h,
        isShowcase,
        renderStyle: this.renderStyle,
      });
      const kickDir3D = pfVecTo3D(mech.kick_dir || { x: 0, y: 1, z: 0 }).normalize();
      this.mechanismsGroup.add(group);
      this.mechanismVisuals.set(mech.id, { kind: type, group, capMat, kickDir3D });
      return;
    }

    if (type === 'PopBumper') {
      const center = pfTo3D(mech.center, W, L);
      const r = mech.radius || 0.024;
      const h = mech.height || 0.044;
      const isBarrelStyle =
        lowId.includes('barrel') ||
        lowId.includes('buoy') ||
        (!isShowcase && popCount === 1);

      const { group, skirt, capMat } = buildPopBumperAssembly({
        r,
        h,
        isBarrelStyle,
        isShowcase,
        renderStyle: this.renderStyle,
      });
      group.position.copy(center);
      this.mechanismsGroup.add(group);
      this.mechanismVisuals.set(mech.id, {
        kind: type,
        group,
        skirt,
        capMat,
        lightPos: new THREE.Vector3(center.x, center.y + h * 0.9, center.z),
        lightColor: isBarrelStyle ? [1.0, 0.78, 0.18] : isShowcase ? [0.98, 0.45, 0.1] : [0.22, 0.74, 0.97],
      });
      return;
    }

    if (type === 'Kicker') {
      const p = pfTo3D(mech.pos, W, L);
      const r = mech.capture_radius || 0.016;
      const group = new THREE.Group();
      group.position.copy(p);
      const ringMat = new THREE.MeshStandardMaterial({
        color: 0xd8e2ee,
        metalness: 0.94,
        roughness: 0.16,
      });
      const ring = new THREE.Mesh(new THREE.TorusGeometry(r, 0.0032, 10, 24), ringMat);
      ring.rotation.x = Math.PI * 0.5;
      ring.position.y = 0.0022;
      const well = new THREE.Mesh(
        new THREE.CylinderGeometry(r * 0.92, r * 0.92, 0.0022, 18),
        new THREE.MeshBasicMaterial({ color: 0x030508 })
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
      const postGroup = new THREE.Group();
      const post = new THREE.Mesh(
        new THREE.CylinderGeometry(r, r, h, 18),
        new THREE.MeshStandardMaterial({
          color: isShowcase ? 0x22d3ee : 0xf59e0b,
          roughness: 0.35,
          metalness: 0.25,
        })
      );
      const cap = new THREE.Mesh(
        new THREE.CylinderGeometry(r * 0.72, r * 0.8, 0.003, 14),
        new THREE.MeshStandardMaterial({ color: 0xe6eef7, metalness: 0.95, roughness: 0.14 })
      );
      cap.position.y = h * 0.5 + 0.0015;
      post.castShadow = true;
      postGroup.add(post, cap);
      postGroup.position.set(p.x, p.y + (mech.initially_up ? h * 0.5 : -h * 0.5), p.z);
      this.mechanismsGroup.add(postGroup);
      this.mechanismVisuals.set(mech.id, { kind: type, mesh: postGroup, basePos: p, height: h });
      return;
    }

    if (type === 'StandupTarget' || type === 'DropTarget') {
      const p = pfTo3D(mech.pos, W, L);
      const norm = pfVecTo3D(mech.normal || { x: 0, y: -1, z: 0 });
      const w = mech.width || 0.028;
      const h = mech.height || 0.032;
      const t = mech.thickness || 0.006;

      const { group, blade, mat } = buildTargetAssembly({
        type,
        w,
        h,
        t,
        id: mech.id,
        isShowcase,
        renderStyle: this.renderStyle,
      });
      group.position.copy(p);
      group.rotation.y = Math.atan2(norm.x, norm.z);

      const initDrop = type === 'DropTarget' && mech.initially_dropped ? -h * 0.92 : 0;
      blade.position.y = h * 0.5 + initDrop;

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
        new THREE.MeshBasicMaterial({ color: 0x22d3ee, transparent: true, opacity: 0.48 })
      );
      beam.position.copy(a).lerp(b, 0.5);
      beam.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), beamDiff.normalize());
      group.add(beam);

      let wheel = null;
      if (mech.pivot && mech.collider_radius) {
        const piv = pfTo3D(mech.pivot, W, L);
        wheel = detailed
          ? buildFishingReelSculpt({ r: mech.collider_radius, t: 0.005 })
          : new THREE.Mesh(
              new THREE.CylinderGeometry(mech.collider_radius, mech.collider_radius, 0.006, 14),
              new THREE.MeshStandardMaterial({ color: 0xf59e0b, metalness: 0.7, roughness: 0.25 })
            );
        wheel.position.copy(piv);
        group.add(wheel);
      }
      this.mechanismsGroup.add(group);
      this.mechanismVisuals.set(mech.id, { kind: type, group, wheel, beam });
      return;
    }

    if (type === 'MotorizedTarget') {
      const he = readVec3(mech.half_extents || { x: 0.022, y: 0.02, z: 0.022 });
      const pathPts = (mech.path || []).map((p) => pfTo3D(p, W, L));
      const startPt = pathPts[0] ? pathPts[0].clone() : new THREE.Vector3(0, he.z, 0);

      // Classify motion: vertical rising pop-up shark vs horizontal sliding dorsal fin
      let isVerticalRising = lowId.includes('shark') || lowId.includes('popup');
      if (!isVerticalRising && pathPts.length >= 2) {
        const dy = Math.abs(pathPts[pathPts.length - 1].y - pathPts[0].y);
        const dHoriz = Math.hypot(
          pathPts[pathPts.length - 1].x - pathPts[0].x,
          pathPts[pathPts.length - 1].z - pathPts[0].z
        );
        if (dy > dHoriz * 1.4 && dy > 0.015) isVerticalRising = true;
      }

      let mesh;
      let mat;
      if (detailed && isVerticalRising) {
        const built = buildSharkSculpt({ halfExtents: he });
        mesh = built.group;
        mat = built.mat;
      } else if (detailed && (lowId.includes('fin') || lowId.includes('chum') || pathPts.length >= 2)) {
        const built = buildDorsalFinSculpt({ halfExtents: he });
        mesh = built.group;
        mat = built.mat;
      } else {
        mat = new THREE.MeshStandardMaterial({
          color: isShowcase ? 0x0ea5e9 : 0x64748b,
          emissive: 0x000000,
          roughness: 0.35,
          metalness: 0.35,
        });
        mesh = new THREE.Mesh(new THREE.BoxGeometry(he.x * 2, he.z * 2, he.y * 2), mat);
        mesh.castShadow = true;
      }

      mesh.position.copy(startPt);
      this.mechanismsGroup.add(mesh);
      this.mechanismVisuals.set(mech.id, {
        kind: type,
        mesh,
        mat,
        path: pathPts,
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

      const wireMat = new THREE.MeshStandardMaterial({ color: 0xe6eef7, metalness: 0.96, roughness: 0.12 });
      const axle = new THREE.Mesh(new THREE.CylinderGeometry(0.0012, 0.0012, w + 0.012, 8), wireMat);
      axle.rotation.z = Math.PI * 0.5;
      group.add(axle);

      // Twin mounting posts holding the spinner bracket
      for (const sx of [-1, 1]) {
        const post = new THREE.Mesh(new THREE.CylinderGeometry(0.0016, 0.0018, piv.y, 8), wireMat);
        post.position.set(sx * (w * 0.5 + 0.005), -piv.y * 0.5, 0);
        group.add(post);
      }

      const paddleGroup = new THREE.Group();
      const paddleMat = detailed
        ? new THREE.MeshPhysicalMaterial({
            color: isShowcase ? 0x22d3ee : 0xf59e0b,
            metalness: 0.72,
            roughness: 0.2,
            clearcoat: 0.8,
          })
        : wireMat;
      const paddle = new THREE.Mesh(new THREE.BoxGeometry(w, h, 0.0024), paddleMat);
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
      const r = mech.radius || 0.026;
      const t = mech.thickness || 0.005;

      let group;
      if (detailed && (lowId.includes('wheel') || lowId.includes('helm'))) {
        group = buildShipsWheelSculpt({ r, t });
      } else if (detailed && (lowId.includes('reel') || lowId.includes('spool') || !isShowcase)) {
        group = buildFishingReelSculpt({ r, t });
      } else {
        group = new THREE.Group();
        const disk = new THREE.Mesh(
          new THREE.CylinderGeometry(r, r, t, 22),
          new THREE.MeshStandardMaterial({
            color: isShowcase ? 0xf59e0b : 0x94a3b8,
            metalness: 0.85,
            roughness: 0.22,
          })
        );
        const spoke = new THREE.Mesh(
          new THREE.BoxGeometry(r * 1.9, t + 0.002, 0.004),
          new THREE.MeshStandardMaterial({ color: 0x0f172a, roughness: 0.4 })
        );
        group.add(disk, spoke);
      }

      group.position.copy(center);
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
      const chromeMat = new THREE.MeshStandardMaterial({ color: 0xe2eaf4, metalness: 0.95, roughness: 0.14 });
      const arm = new THREE.Mesh(new THREE.BoxGeometry(len, h, t), chromeMat);
      arm.position.set(len * 0.5, h * 0.5, 0);
      arm.castShadow = true;
      const pin = new THREE.Mesh(new THREE.CylinderGeometry(0.003, 0.003, h + 0.006, 10), chromeMat);
      pin.position.y = h * 0.5;
      group.add(arm, pin);
      this.mechanismsGroup.add(group);
      this.mechanismVisuals.set(mech.id, { kind: type, group });
      return;
    }

    if (type === 'CaptiveBall') {
      const r = mech.ball_radius || 0.0135;

      // Pendulum CaptiveBall -> Galvanized Chum Bucket hanging over swinging chrome Newton ball!
      if (detailed && mech.mode?.kind === 'Pendulum' && mech.mode.anchor) {
        const anchor3D = pfTo3D(mech.mode.anchor, W, L);
        const built = buildChumBucketAssembly({
          anchor3D,
          ballR: r,
          ballMaterial: this.ballMaterial,
        });
        const restPos = anchor3D.clone().add(new THREE.Vector3(0, -(mech.mode.length || 0.06), 0));
        built.ballMesh.position.copy(restPos);
        this.mechanismsGroup.add(built.group);
        this.mechanismVisuals.set(mech.id, {
          kind: type,
          mesh: built.ballMesh,
          armMesh: built.armMesh,
          anchor3D: built.anchor3D,
          mode: mech.mode,
          W,
          L,
        });
        return;
      }

      // Lane CaptiveBall -> Add Wooden Skiff Boat Hull framing the captive ball bash lane!
      const mesh = new THREE.Mesh(new THREE.SphereGeometry(r, 28, 20), this.ballMaterial);
      mesh.castShadow = true;
      let startPos = new THREE.Vector3(0, r, 0);
      if (mech.mode?.kind === 'Lane') {
        startPos = pfTo3D(mech.mode.start, W, L);
        const endPos = pfTo3D(mech.mode.end, W, L);
        if (detailed && (lowId.includes('boat') || !isShowcase)) {
          const hull = buildBoatHullSculpt({ start3D: startPos, end3D: endPos });
          this.tableStaticGroup.add(hull);
        }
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
      const maxPull = mech.max_pull_m || 0.075;

      const built = buildPlungerAssembly({ basePos3D: p, dir3D: dir, tipR, maxPull });
      this.mechanismsGroup.add(built.root);
      this.mechanismVisuals.set(mech.id, {
        kind: type,
        group: built.root,
        updatePull: built.updatePull,
        maxPull,
      });
      return;
    }

    if (type === 'Magnet') {
      const p = pfTo3D(mech.pos, W, L);
      const r = mech.radius || 0.025;
      const ringMat = new THREE.MeshBasicMaterial({
        color: 0x22d3ee,
        transparent: true,
        opacity: 0.16,
      });
      const ring = new THREE.Mesh(new THREE.RingGeometry(r * 0.55, r * 0.9, 24), ringMat);
      ring.rotation.x = -Math.PI * 0.5;
      ring.position.set(p.x, p.y + 0.0014, p.z);
      this.mechanismsGroup.add(ring);
      this.mechanismVisuals.set(mech.id, { kind: type, ringMat });
    }
  }

  _createLampVisual(lamp, W, L) {
    const p = pfTo3D(lamp.pos, W, L);
    const c = lamp.default_color || [1, 0.8, 0.3];
    const col = new THREE.Color(c[0], c[1], c[2]);

    if (lamp.kind === 'Insert') {
      const { group, mat, haloMat } = buildInsertVisual({
        lamp,
        pos3D: p,
        col,
        haloTex: this.haloTex,
      });
      this.lampsGroup.add(group);
      this.lampVisuals.set(lamp.id, { kind: lamp.kind, mat, haloMat });
    } else if (lamp.kind === 'Flasher') {
      const mat = new THREE.MeshBasicMaterial({ color: col });
      const dome = new THREE.Mesh(new THREE.SphereGeometry(0.0085, 10, 8), mat);
      dome.position.set(p.x, p.y + 0.024, p.z);

      const haloMat = new THREE.MeshBasicMaterial({
        map: this.haloTex,
        color: col,
        transparent: true,
        opacity: 0.0,
        blending: THREE.AdditiveBlending,
        depthWrite: false,
      });
      const halo = new THREE.Mesh(new THREE.PlaneGeometry(0.16, 0.16), haloMat);
      halo.rotation.x = -Math.PI * 0.5;
      halo.position.set(p.x, Math.max(0.004, p.y + 0.004), p.z);

      this.lampsGroup.add(dome, halo);
      this.lampVisuals.set(lamp.id, {
        kind: lamp.kind,
        mat,
        haloMat,
        lightPos: dome.position.clone(),
      });
    } else {
      const mat = new THREE.MeshStandardMaterial({
        color: col,
        emissive: col,
        emissiveIntensity: 0.35,
        roughness: 0.25,
      });
      const bulb = new THREE.Mesh(new THREE.SphereGeometry(0.005, 8, 6), mat);
      bulb.position.set(p.x, p.y + 0.018, p.z);
      this.lampsGroup.add(bulb);
      this.lampVisuals.set(lamp.id, { kind: lamp.kind, mat });
    }
  }

  _ensureBallVisual(ball) {
    if (this.ballMeshes.has(ball.id)) return this.ballMeshes.get(ball.id);
    const r = ball.radius || 0.0135;
    const mesh = new THREE.Mesh(new THREE.SphereGeometry(r, 28, 20), this.ballMaterial);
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
      const ghost = new THREE.Mesh(new THREE.SphereGeometry(r * (0.94 - i * 0.08), 14, 10), ghostMat);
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

    // 3. Flippers + Flip-Lock Action Button Feedback
    let anyFlipLock = false;
    for (const fSnap of snap.flippers || []) {
      const vis = this.flipperVisuals.get(fSnap.id);
      if (!vis) continue;
      vis.group.rotation.y = fSnap.angle_rad;
      if (fSnap.flip_lock_remaining_s > 0) {
        anyFlipLock = true;
        vis.batMat.emissive.setHex(0x0ea5e9);
        vis.batMat.emissiveIntensity = 0.65;
      } else {
        vis.batMat.emissiveIntensity = 0;
      }
    }

    if (this.cabinetAssembly) {
      this.cabinetAssembly.setActionButtonState(this.actionPressed, anyFlipLock);
    }

    // Collect top dynamic light emitters for our fixed 2-light accent pool
    const activeEmitters = [];

    // 4. Other Mechanisms
    for (const mSnap of snap.mechanisms || []) {
      const vis = this.mechanismVisuals.get(mSnap.id);
      if (!vis) continue;

      if (vis.kind === 'Slingshot') {
        const kick = mSnap.active ? 0.004 : 0;
        vis.group.position.copy(vis.kickDir3D).multiplyScalar(kick);
        if (vis.capMat) {
          vis.capMat.emissiveIntensity = mSnap.active ? 1.1 : 0.35;
        }
      } else if (vis.kind === 'PopBumper') {
        vis.skirt.position.y = mSnap.active ? 0.003 : 0.008;
        vis.capMat.emissiveIntensity = mSnap.active ? 2.4 : 0.55;
        if (mSnap.active && vis.lightPos) {
          activeEmitters.push({ pos: vis.lightPos, color: vis.lightColor, intensity: 1.35 });
        }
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
        vis.blade.rotation.x = mSnap.angle_rad || (mSnap.active ? -0.16 : 0);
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
        if (vis.mat?.emissive) {
          vis.mat.emissive.setHex(mSnap.jammed ? 0xef4444 : 0x000000);
          vis.mat.emissiveIntensity = mSnap.jammed ? 1.2 : 0;
        }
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
        if (vis.armMesh && vis.anchor3D) {
          const diff = vis.mesh.position.clone().sub(vis.anchor3D);
          const len = Math.max(0.005, diff.length());
          vis.armMesh.position.copy(vis.anchor3D).lerp(vis.mesh.position, 0.5);
          vis.armMesh.scale.set(1, len, 1);
          vis.armMesh.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), diff.normalize());
        }
      } else if (vis.kind === 'Plunger') {
        const pullM = mSnap.position <= 1.0 ? mSnap.position * vis.maxPull : mSnap.position;
        vis.updatePull(pullM);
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
        vis.mat.emissiveIntensity = 0.14 + intensity * 2.5;
        vis.haloMat.color.setRGB(c[0], c[1], c[2]);
        vis.haloMat.opacity = Math.min(0.74, intensity * 0.52);
      } else if (vis.kind === 'Flasher') {
        vis.mat.color.setRGB(
          Math.min(1, c[0] * (0.28 + intensity)),
          Math.min(1, c[1] * (0.28 + intensity)),
          Math.min(1, c[2] * (0.28 + intensity))
        );
        vis.haloMat.color.setRGB(c[0], c[1], c[2]);
        vis.haloMat.opacity = Math.min(0.88, intensity * 0.78);
        if (intensity > 0.08 && vis.lightPos) {
          activeEmitters.push({ pos: vis.lightPos, color: c, intensity: intensity * 1.4 });
        }
      } else {
        vis.mat.emissive.setRGB(c[0], c[1], c[2]);
        vis.mat.emissiveIntensity = 0.15 + intensity * 1.15;
      }
    }

    // Assign brightest 2 dynamic emitters to our fixed PointLight pool
    if (this.dynamicLights?.length) {
      activeEmitters.sort((a, b) => b.intensity - a.intensity);
      for (let i = 0; i < this.dynamicLights.length; i++) {
        const dl = this.dynamicLights[i];
        const em = activeEmitters[i];
        if (em) {
          dl.position.copy(em.pos);
          dl.color.setRGB(em.color[0], em.color[1], em.color[2]);
          dl.intensity = em.intensity;
        } else {
          dl.intensity = 0;
        }
      }
    }
  }

  render() {
    this._renderFrameCount++;

    // Throttled live CubeCamera around the primary active ball (RD-1) with shadows disabled during capture
    let primaryBallMesh = null;
    for (const mesh of this.ballMeshes.values()) {
      if (mesh.visible) {
        primaryBallMesh = mesh;
        break;
      }
    }

    const shouldUpdateCube =
      primaryBallMesh &&
      (this._cubeDirty ||
        (this._renderFrameCount % 36 === 0 &&
          primaryBallMesh.position.distanceToSquared(this._lastCubePos) > 0.0006));

    if (shouldUpdateCube) {
      this._cubeDirty = false;
      this._lastCubePos.copy(primaryBallMesh.position);
      const prevVis = [];
      for (const m of this.ballMeshes.values()) {
        prevVis.push([m, m.visible]);
        m.visible = false;
      }
      this.trailGroup.visible = false;
      // Keep shadowMap.enabled = true to avoid double shader recompilation;
      // shadowMap.autoUpdate = false already skips shadow map passes during cubeCamera.update()!
      this.cubeCamera.position.copy(primaryBallMesh.position);
      this.cubeCamera.update(this.renderer, this.scene);
      for (const [m, vis] of prevVis) {
        m.visible = vis;
      }
      this.trailGroup.visible = this.motionBlurEnabled;
    }

    // Update shadow map cleanly ONLY for the main camera pass (never for CubeCamera faces)
    if (this._shadowDirty || this._renderFrameCount % 2 === 0) {
      this.renderer.shadowMap.needsUpdate = true;
      this._shadowDirty = false;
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
