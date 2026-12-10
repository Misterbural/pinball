import * as THREE from 'three';

/**
 * Procedural 3D Pinball Sculptures, Cabinet Assembly, Ramps, Flippers, and Shaped Inserts.
 * 100% original procedural Three.js geometry and Canvas2D textures (PI-1 / PI-2 compliant).
 */

function makeCanvasTexture(width, height, drawFn, { repeatX = 1, repeatY = 1, srgb = true } = {}) {
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext('2d');
  drawFn(ctx, width, height);
  const tex = new THREE.CanvasTexture(canvas);
  if (srgb) tex.colorSpace = THREE.SRGBColorSpace;
  tex.wrapS = repeatX > 1 ? THREE.RepeatWrapping : THREE.ClampToEdgeWrapping;
  tex.wrapT = repeatY > 1 ? THREE.RepeatWrapping : THREE.ClampToEdgeWrapping;
  if (repeatX > 1 || repeatY > 1) tex.repeat.set(repeatX, repeatY);
  tex.anisotropy = 8;
  return tex;
}

function createTeakDeckTexture() {
  return makeCanvasTexture(512, 512, (ctx, w, h) => {
    ctx.fillStyle = '#5c3c22';
    ctx.fillRect(0, 0, w, h);

    const plankCount = 12;
    const plankW = w / plankCount;
    for (let i = 0; i < plankCount; i++) {
      const x = i * plankW;
      const shade = ((i * 37) % 19) - 9;
      ctx.fillStyle = `rgb(${112 + shade}, ${74 + Math.round(shade * 0.7)}, ${42 + Math.round(shade * 0.4)})`;
      ctx.fillRect(x + 2, 0, plankW - 4, h);

      // Subtle wood grain
      ctx.strokeStyle = 'rgba(42, 22, 10, 0.22)';
      ctx.lineWidth = 1.5;
      for (let g = 0; g < 6; g++) {
        const gx = x + 6 + (g * (plankW - 12)) / 5;
        ctx.beginPath();
        ctx.moveTo(gx, 0);
        ctx.bezierCurveTo(gx + 3, h * 0.35, gx - 3, h * 0.7, gx, h);
        ctx.stroke();
      }

      // Dark caulking seam
      ctx.fillStyle = '#1b120b';
      ctx.fillRect(x, 0, 2.5, h);

      // Plank butt joints & brass nail heads
      const jointY = ((i * 173 + 64) % (h - 80)) + 40;
      ctx.fillRect(x, jointY, plankW, 2.5);
      ctx.fillStyle = '#d4a656';
      for (const dy of [-8, 10]) {
        ctx.beginPath();
        ctx.arc(x + plankW * 0.28, jointY + dy, 2.2, 0, Math.PI * 2);
        ctx.arc(x + plankW * 0.72, jointY + dy, 2.2, 0, Math.PI * 2);
        ctx.fill();
      }
    }
  });
}

function createWeatheredWoodTexture() {
  return makeCanvasTexture(256, 256, (ctx, w, h) => {
    ctx.fillStyle = '#52463c';
    ctx.fillRect(0, 0, w, h);
    const boards = 10;
    const bh = h / boards;
    for (let i = 0; i < boards; i++) {
      const y = i * bh;
      const v = ((i * 29) % 16) - 8;
      ctx.fillStyle = `rgb(${94 + v}, ${81 + v}, ${69 + v})`;
      ctx.fillRect(0, y + 1, w, bh - 2);
      ctx.fillStyle = '#251f1a';
      ctx.fillRect(0, y, w, 2);
      ctx.strokeStyle = 'rgba(30, 24, 20, 0.28)';
      ctx.lineWidth = 1;
      for (let k = 0; k < 4; k++) {
        ctx.beginPath();
        ctx.moveTo(0, y + 5 + k * 5);
        ctx.lineTo(w, y + 4 + k * 5 + (k % 2 ? 2 : -1));
        ctx.stroke();
      }
    }
  });
}

function createShingleRoofTexture() {
  return makeCanvasTexture(256, 256, (ctx, w, h) => {
    ctx.fillStyle = '#282d33';
    ctx.fillRect(0, 0, w, h);
    const rows = 10;
    const cols = 8;
    const rh = h / rows;
    const cw = w / cols;
    for (let r = 0; r < rows; r++) {
      const offset = (r % 2) * (cw * 0.5);
      for (let c = -1; c <= cols; c++) {
        const shade = ((r * 13 + c * 7) % 18) - 9;
        ctx.fillStyle = `rgb(${54 + shade}, ${61 + shade}, ${68 + shade})`;
        ctx.fillRect(c * cw + offset + 1, r * rh + 1, cw - 2, rh - 2);
        ctx.fillStyle = 'rgba(0,0,0,0.45)';
        ctx.fillRect(c * cw + offset, (r + 1) * rh - 2, cw, 2);
      }
    }
  });
}

function createBarrelTexture() {
  return makeCanvasTexture(256, 256, (ctx, w, h) => {
    const grad = ctx.createLinearGradient(0, 0, 0, h);
    grad.addColorStop(0, '#d99a0e');
    grad.addColorStop(0.5, '#f4bc1c');
    grad.addColorStop(1, '#c5860a');
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, w, h);

    // Vertical stave grooves
    const staves = 14;
    for (let i = 0; i < staves; i++) {
      const x = (i / staves) * w;
      ctx.fillStyle = 'rgba(72, 42, 4, 0.34)';
      ctx.fillRect(x, 0, 2, h);
      ctx.fillStyle = 'rgba(255, 240, 170, 0.16)';
      ctx.fillRect(x + 2, 0, 2, h);
    }

    // Subtle weathered hazard chevron stripe around belly
    ctx.fillStyle = 'rgba(18, 22, 28, 0.16)';
    ctx.fillRect(0, h * 0.44, w, h * 0.12);
  });
}

function createLifeRingTexture() {
  return makeCanvasTexture(256, 64, (ctx, w, h) => {
    ctx.fillStyle = '#f4f6f9';
    ctx.fillRect(0, 0, w, h);
    ctx.fillStyle = '#dc2626';
    for (let i = 0; i < 4; i++) {
      ctx.fillRect((i * w) / 4, 0, w / 8, h);
    }
    ctx.strokeStyle = 'rgba(15, 23, 42, 0.25)';
    ctx.lineWidth = 2;
    ctx.strokeRect(0, 0, w, h);
  });
}

function createInstructionCardTexture(side) {
  return makeCanvasTexture(384, 240, (ctx, w, h) => {
    const grad = ctx.createLinearGradient(0, 0, 0, h);
    grad.addColorStop(0, '#0f1c2b');
    grad.addColorStop(1, '#08111b');
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, w, h);

    ctx.strokeStyle = '#38bdf8';
    ctx.lineWidth = 4;
    ctx.strokeRect(8, 8, w - 16, h - 16);
    ctx.strokeStyle = 'rgba(245, 158, 11, 0.65)';
    ctx.lineWidth = 2;
    ctx.strokeRect(14, 14, w - 28, h - 28);

    ctx.textAlign = 'center';
    ctx.fillStyle = '#fbbf24';
    ctx.font = 'bold 20px monospace';
    if (side === 'left') {
      ctx.fillText('OPERATOR CONTROLS', w * 0.5, 44);
      ctx.textAlign = 'left';
      ctx.fillStyle = '#e2e8f0';
      ctx.font = 'bold 15px monospace';
      const lines = [
        'SHIFT / ARROWS : FLIPPERS',
        'ENTER / DOWN   : PLUNGER',
        'SPACE          : ACTION BTN',
        'Z / X / UP     : NUDGE',
        '1 : START  ·  P : PAUSE',
      ];
      lines.forEach((ln, idx) => {
        ctx.fillText(ln, 28, 82 + idx * 28);
      });
    } else {
      ctx.fillText('MARITIME SCORE CARD', w * 0.5, 44);
      ctx.textAlign = 'left';
      ctx.fillStyle = '#e2e8f0';
      ctx.font = 'bold 15px monospace';
      const lines = [
        '• SOFT PLUNGE : SKILL SHOT',
        '• CENTER BASH : MULTIBALL',
        '• UPPER DECK  : 2X BONUS',
        '• ACTION BTN  : FLIP-LOCK',
        '• 10 KHZ DETERMINISTIC SIM',
      ];
      lines.forEach((ln, idx) => {
        ctx.fillText(ln, 28, 82 + idx * 28);
      });
    }
  });
}

function createSlingshotPlasticTexture(isShowcase) {
  return makeCanvasTexture(256, 256, (ctx, w, h) => {
    const grad = ctx.createLinearGradient(0, 0, w, h);
    if (isShowcase) {
      grad.addColorStop(0, '#0ea5e9');
      grad.addColorStop(0.5, '#f97316');
      grad.addColorStop(1, '#fbbf24');
    } else {
      grad.addColorStop(0, '#0b253c');
      grad.addColorStop(0.45, '#134e6f');
      grad.addColorStop(0.75, '#f59e0b');
      grad.addColorStop(1, '#dc2626');
    }
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, w, h);

    // Crisp maritime diagonal stripes
    ctx.strokeStyle = 'rgba(255, 255, 255, 0.25)';
    ctx.lineWidth = 10;
    for (let i = -h; i < w + h; i += 28) {
      ctx.beginPath();
      ctx.moveTo(i, 0);
      ctx.lineTo(i - h * 0.6, h);
      ctx.stroke();
    }
  });
}

function createTargetDecalTexture(accentHex) {
  return makeCanvasTexture(128, 128, (ctx, w, h) => {
    ctx.fillStyle = '#f8fafc';
    ctx.fillRect(0, 0, w, h);
    ctx.fillStyle = accentHex;
    ctx.fillRect(6, 6, w - 12, h - 12);

    ctx.strokeStyle = '#ffffff';
    ctx.lineWidth = 8;
    ctx.beginPath();
    ctx.arc(w * 0.5, h * 0.5, 36, 0, Math.PI * 2);
    ctx.stroke();

    ctx.fillStyle = '#0f172a';
    ctx.beginPath();
    ctx.arc(w * 0.5, h * 0.5, 16, 0, Math.PI * 2);
    ctx.fill();

    ctx.fillStyle = '#fde047';
    ctx.beginPath();
    ctx.arc(w * 0.5, h * 0.5, 7, 0, Math.PI * 2);
    ctx.fill();
  });
}

function createInsertLensTexture(isArrow) {
  return makeCanvasTexture(128, 128, (ctx, w, h) => {
    const cx = w * 0.5;
    const cy = isArrow ? h * 0.56 : h * 0.5;
    const grad = ctx.createRadialGradient(cx, cy, 4, cx, cy, 58);
    grad.addColorStop(0, 'rgba(255, 255, 255, 1.0)');
    grad.addColorStop(0.55, 'rgba(255, 255, 255, 0.85)');
    grad.addColorStop(0.85, 'rgba(220, 235, 255, 0.62)');
    grad.addColorStop(1, 'rgba(120, 140, 160, 0.35)');
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, w, h);

    // Subtle internal Fresnel lens rings
    ctx.strokeStyle = 'rgba(255, 255, 255, 0.28)';
    ctx.lineWidth = 2;
    for (let r = 14; r <= 48; r += 11) {
      ctx.beginPath();
      ctx.arc(cx, cy, r, 0, Math.PI * 2);
      ctx.stroke();
    }
  });
}

const SHARED_CACHE = {
  teakTex: null,
  weatheredWoodTex: null,
  shingleTex: null,
  barrelTex: null,
  lifeRingTex: null,
  cardLeftTex: null,
  cardRightTex: null,
  lensCircleTex: null,
  lensArrowTex: null,
};

function getCached(key, factory) {
  if (!SHARED_CACHE[key]) SHARED_CACHE[key] = factory();
  return SHARED_CACHE[key];
}

/**
 * Cabinet, brushed stainless siderails, mirror blades, sculpted lockdown bar + RGB Action Button,
 * realistic steel bottom apron with instruction cards and right plunger spring cutaway, and backbox frame.
 */
export function buildCabinetAssembly({ W, L, glassH, isShowcase, renderStyle }) {
  const group = new THREE.Group();
  const detailed = renderStyle !== 'greybox';

  const wallT = 0.024;
  const wallH = glassH + 0.032;

  const cabWoodMat = new THREE.MeshPhysicalMaterial({
    color: detailed ? (isShowcase ? 0x0c1a26 : 0x0b1018) : 0x1a2029,
    roughness: 0.24,
    metalness: 0.18,
    clearcoat: 0.75,
    clearcoatRoughness: 0.18,
  });

  const brushedSteelMat = new THREE.MeshStandardMaterial({
    color: 0xa8b5c6,
    metalness: 0.88,
    roughness: 0.28,
    envMapIntensity: 0.65,
  });

  const siderailMat = new THREE.MeshStandardMaterial({
    color: 0x26303d,
    metalness: 0.78,
    roughness: 0.34,
    envMapIntensity: 0.55,
  });

  const darkGunmetalMat = new THREE.MeshStandardMaterial({
    color: 0x161c24,
    metalness: 0.78,
    roughness: 0.34,
    envMapIntensity: 0.5,
  });

  const mirrorBladeMat = new THREE.MeshStandardMaterial({
    color: 0x162230,
    metalness: 0.92,
    roughness: 0.16,
    envMapIntensity: 0.45,
  });

  // 1. Left & Right Cabinet Side Walls
  const sideGeo = new THREE.BoxGeometry(wallT, wallH, L + wallT * 2 + 0.04);
  const leftWall = new THREE.Mesh(sideGeo, cabWoodMat);
  leftWall.position.set(-W * 0.5 - wallT * 0.5, wallH * 0.5 - 0.018, 0.012);
  leftWall.receiveShadow = true;

  const rightWall = new THREE.Mesh(sideGeo, cabWoodMat);
  rightWall.position.set(W * 0.5 + wallT * 0.5, wallH * 0.5 - 0.018, 0.012);
  rightWall.receiveShadow = true;
  group.add(leftWall, rightWall);

  // Inner Smoked Mirror Blades reflecting the playfield lights with deep contrast
  if (detailed) {
    const bladeGeo = new THREE.PlaneGeometry(L, glassH - 0.008);
    const leftBlade = new THREE.Mesh(bladeGeo, mirrorBladeMat);
    leftBlade.position.set(-W * 0.5 + 0.0008, (glassH - 0.008) * 0.5, 0);
    leftBlade.rotation.y = Math.PI * 0.5;

    const rightBlade = new THREE.Mesh(bladeGeo, mirrorBladeMat);
    rightBlade.position.set(W * 0.5 - 0.0008, (glassH - 0.008) * 0.5, 0);
    rightBlade.rotation.y = -Math.PI * 0.5;
    group.add(leftBlade, rightBlade);
  }

  // Dark powder-coated gunmetal top siderails
  const siderailGeo = new THREE.BoxGeometry(wallT + 0.005, 0.009, L + wallT * 2 + 0.042);
  const leftRail = new THREE.Mesh(siderailGeo, siderailMat);
  leftRail.position.set(-W * 0.5 - wallT * 0.5, wallH - 0.014, 0.012);
  const rightRail = new THREE.Mesh(siderailGeo, siderailMat);
  rightRail.position.set(W * 0.5 + wallT * 0.5, wallH - 0.014, 0.012);
  group.add(leftRail, rightRail);

  // 2. Backwall & Arcade Backbox Silhouette
  const backWall = new THREE.Mesh(new THREE.BoxGeometry(W + wallT * 2, wallH, wallT), cabWoodMat);
  backWall.position.set(0, wallH * 0.5 - 0.018, -L * 0.5 - wallT * 0.5);
  group.add(backWall);

  // Backbox rising cleanly behind the top arch
  const backboxH = 0.42;
  const backboxD = 0.14;
  const backboxBody = new THREE.Mesh(
    new THREE.BoxGeometry(W + wallT * 2 + 0.018, backboxH, backboxD),
    cabWoodMat
  );
  backboxBody.position.set(0, wallH + backboxH * 0.5 - 0.04, -L * 0.5 - backboxD * 0.5 - 0.005);
  group.add(backboxBody);

  // Speaker panel & chrome trim along lower backbox face
  const speakerPanel = new THREE.Mesh(
    new THREE.BoxGeometry(W + 0.01, 0.095, 0.008),
    darkGunmetalMat
  );
  speakerPanel.position.set(0, wallH + 0.025, -L * 0.5 - 0.002);
  group.add(speakerPanel);

  // Twin circular speaker grilles on backbox lower trim
  const grilleMat = new THREE.MeshStandardMaterial({
    color: 0x0b0f14,
    metalness: 0.7,
    roughness: 0.4,
  });
  for (const sx of [-W * 0.34, W * 0.34]) {
    const rim = new THREE.Mesh(new THREE.TorusGeometry(0.032, 0.003, 10, 24), brushedSteelMat);
    rim.position.set(sx, wallH + 0.025, -L * 0.5 + 0.003);
    const mesh = new THREE.Mesh(new THREE.CircleGeometry(0.031, 20), grilleMat);
    mesh.position.set(sx, wallH + 0.025, -L * 0.5 + 0.0025);
    group.add(rim, mesh);
  }

  // Subtle backglass transom illuminated accent panel
  const backglassMat = new THREE.MeshStandardMaterial({
    color: isShowcase ? 0x0d4f6c : 0x0c2842,
    emissive: isShowcase ? 0x0e7490 : 0x164e63,
    emissiveIntensity: 0.45,
    roughness: 0.2,
    metalness: 0.1,
  });
  const backglass = new THREE.Mesh(new THREE.PlaneGeometry(W - 0.02, 0.26), backglassMat);
  backglass.position.set(0, wallH + 0.22, -L * 0.5 - 0.002);
  group.add(backglass);

  // 3. Sculpted Front Lockdown Bar + Glowing RGB Action Button
  const lockW = W + wallT * 2 + 0.006;
  const lockMain = new THREE.Mesh(new THREE.BoxGeometry(lockW, 0.034, 0.056), darkGunmetalMat);
  lockMain.position.set(0, 0.015, L * 0.5 + 0.028);
  lockMain.castShadow = true;
  lockMain.receiveShadow = true;

  const lockBevel = new THREE.Mesh(new THREE.BoxGeometry(lockW - 0.004, 0.008, 0.014), brushedSteelMat);
  lockBevel.position.set(0, 0.033, L * 0.5 + 0.006);
  group.add(lockMain, lockBevel);

  // Recessed RGB Action Button dead-center on lockdown bar
  const btnBezel = new THREE.Mesh(
    new THREE.CylinderGeometry(0.019, 0.021, 0.008, 24),
    brushedSteelMat
  );
  btnBezel.position.set(0, 0.034, L * 0.5 + 0.028);

  const actionButtonMat = new THREE.MeshPhysicalMaterial({
    color: 0x38bdf8,
    emissive: 0x0ea5e9,
    emissiveIntensity: 0.55,
    roughness: 0.14,
    metalness: 0.05,
    clearcoat: 1.0,
    transparent: true,
    opacity: 0.94,
  });
  const btnDome = new THREE.Mesh(
    new THREE.CylinderGeometry(0.0155, 0.0165, 0.009, 24),
    actionButtonMat
  );
  btnDome.position.set(0, 0.037, L * 0.5 + 0.028);
  group.add(btnBezel, btnDome);

  // 4. Realistic Steel Bottom Apron (covers drain/trough y < 0.125, cutaway on right for shooter track!)
  const apronZFront = L * 0.5;
  const shooterDivX = 0.466 - W * 0.5; // right edge of apron leaves shooter lane open!
  const leftEdgeX = -W * 0.5;
  const drainCenterX = 0.235 - W * 0.5;

  const apronShape = new THREE.Shape();
  // 2D shape in (X, -Z) mapped via rotateX(-PI/2) so +y_shape -> -Z_3d (up playfield)
  apronShape.moveTo(leftEdgeX, -apronZFront);
  apronShape.lineTo(shooterDivX, -apronZFront);
  apronShape.lineTo(shooterDivX, -(apronZFront - 0.122));
  apronShape.lineTo(drainCenterX + 0.052, -(apronZFront - 0.032));
  apronShape.lineTo(drainCenterX - 0.052, -(apronZFront - 0.032));
  apronShape.lineTo(leftEdgeX, -(apronZFront - 0.122));
  apronShape.closePath();

  const apronGeo = new THREE.ExtrudeGeometry(apronShape, {
    depth: 0.022,
    bevelEnabled: true,
    bevelThickness: 0.002,
    bevelSize: 0.002,
    bevelSegments: 2,
  });
  apronGeo.rotateX(-Math.PI * 0.5);

  const apronMat = new THREE.MeshStandardMaterial({
    color: detailed ? (isShowcase ? 0x102536 : 0x121923) : 0x1d2530,
    metalness: 0.72,
    roughness: 0.32,
  });
  const apronMesh = new THREE.Mesh(apronGeo, apronMat);
  apronMesh.position.y = 0.002;
  apronMesh.receiveShadow = true;
  apronMesh.castShadow = true;
  group.add(apronMesh);

  // Chrome V-arch trim along the apron drain cutout
  const trimPts = [
    new THREE.Vector3(leftEdgeX + 0.004, 0.026, apronZFront - 0.12),
    new THREE.Vector3(drainCenterX - 0.052, 0.026, apronZFront - 0.032),
    new THREE.Vector3(drainCenterX + 0.052, 0.026, apronZFront - 0.032),
    new THREE.Vector3(shooterDivX - 0.003, 0.026, apronZFront - 0.12),
  ];
  const trimCurve = new THREE.CatmullRomCurve3(trimPts, false, 'catmullrom', 0.08);
  const trimMesh = new THREE.Mesh(
    new THREE.TubeGeometry(trimCurve, 28, 0.0026, 8, false),
    brushedSteelMat
  );
  group.add(trimMesh);

  // Subtle recessed instruction cards on left & right apron wings
  if (detailed) {
    const cardW = 0.115;
    const cardH = 0.068;
    const cardGeo = new THREE.PlaneGeometry(cardW, cardH);
    cardGeo.rotateX(-Math.PI * 0.5);

    const leftCard = new THREE.Mesh(
      cardGeo,
      new THREE.MeshStandardMaterial({
        map: getCached('cardLeftTex', () => createInstructionCardTexture('left')),
        roughness: 0.35,
        metalness: 0.05,
      })
    );
    leftCard.position.set(leftEdgeX + 0.072, 0.0265, apronZFront - 0.044);
    leftCard.rotation.y = 0.24;

    const rightCard = new THREE.Mesh(
      cardGeo,
      new THREE.MeshStandardMaterial({
        map: getCached('cardRightTex', () => createInstructionCardTexture('right')),
        roughness: 0.35,
        metalness: 0.05,
      })
    );
    rightCard.position.set(shooterDivX - 0.072, 0.0265, apronZFront - 0.044);
    rightCard.rotation.y = -0.24;

    group.add(leftCard, rightCard);
  }

  // Shooter lane cutaway chrome frame & recessed trough bed on right
  const shooterWindowTrim = new THREE.Mesh(
    new THREE.BoxGeometry(0.006, 0.026, 0.125),
    brushedSteelMat
  );
  shooterWindowTrim.position.set(shooterDivX + 0.002, 0.014, apronZFront - 0.062);
  group.add(shooterWindowTrim);

  // Lower cabinet body skirt below playfield
  const cabBase = new THREE.Mesh(
    new THREE.BoxGeometry(W + wallT * 2, 0.08, L + wallT * 2 + 0.05),
    cabWoodMat
  );
  cabBase.position.set(0, -0.058, 0.015);
  group.add(cabBase);

  return {
    group,
    actionButtonMat,
    setActionButtonState(pressed, flipLockActive) {
      if (pressed) {
        actionButtonMat.color.setHex(0xfbbf24);
        actionButtonMat.emissive.setHex(0xf59e0b);
        actionButtonMat.emissiveIntensity = 1.85;
      } else if (flipLockActive) {
        actionButtonMat.color.setHex(0x22d3ee);
        actionButtonMat.emissive.setHex(0x06b6d4);
        actionButtonMat.emissiveIntensity = 1.15 + 0.45 * Math.sin(performance.now() * 0.012);
      } else {
        actionButtonMat.color.setHex(0x38bdf8);
        actionButtonMat.emissive.setHex(0x0284c7);
        actionButtonMat.emissiveIntensity = 0.42;
      }
    },
  };
}

function buildExtrudedBatShape(length, baseR, tipR) {
  const shape = new THREE.Shape();
  const dr = baseR - tipR;
  const dist = Math.max(1e-5, length);
  const sinA = Math.max(-0.99, Math.min(0.99, dr / dist));
  const ang = Math.asin(sinA);
  const startA = Math.PI * 0.5 - ang;
  const endA = Math.PI * 1.5 + ang;
  shape.absarc(0, 0, baseR, startA, endA, false);
  shape.absarc(length, 0, tipR, endA, startA, false);
  shape.closePath();
  return shape;
}

/**
 * Sculpted 3D Pinball Flipper: beveled nylon bat with raised structural spine,
 * thick wrapped high-grip colored rubber ring, stainless bushing, and recessed socket screw.
 */
export function buildFlipperAssembly({ len, baseR, tipR, h, colorHint, isShowcase, renderStyle }) {
  const group = new THREE.Group();
  const detailed = renderStyle !== 'greybox';

  const rubberColor = colorHint
    ? new THREE.Color(colorHint[0], colorHint[1], colorHint[2])
    : detailed
      ? new THREE.Color(isShowcase ? 0xf59e0b : 0xf4c430)
      : new THREE.Color(0xdbe2ec);

  const rubberMat = new THREE.MeshStandardMaterial({
    color: rubberColor,
    roughness: 0.74,
    metalness: 0.04,
  });

  const batMat = new THREE.MeshPhysicalMaterial({
    color: detailed ? (isShowcase ? 0x0f1f30 : 0xf2f4f8) : 0x334155,
    roughness: 0.22,
    metalness: 0.08,
    clearcoat: 0.85,
    clearcoatRoughness: 0.14,
  });

  const steelMat = new THREE.MeshStandardMaterial({
    color: 0xe6eef7,
    metalness: 0.98,
    roughness: 0.12,
  });

  // Outer thick rubber ring
  const rubberShape = buildExtrudedBatShape(len, baseR, tipR);
  const rubberGeo = new THREE.ExtrudeGeometry(rubberShape, {
    depth: h * 0.72,
    bevelEnabled: true,
    bevelThickness: 0.0018,
    bevelSize: 0.0014,
    bevelSegments: 3,
    curveSegments: 20,
  });
  rubberGeo.rotateX(-Math.PI * 0.5);
  const rubberMesh = new THREE.Mesh(rubberGeo, rubberMat);
  rubberMesh.position.y = h * 0.12;
  rubberMesh.castShadow = true;
  rubberMesh.receiveShadow = true;

  // Inner molded nylon bat extending slightly above rubber
  const batShape = buildExtrudedBatShape(len * 0.96, baseR * 0.72, tipR * 0.64);
  const batGeo = new THREE.ExtrudeGeometry(batShape, {
    depth: h * 0.96,
    bevelEnabled: true,
    bevelThickness: 0.0014,
    bevelSize: 0.0011,
    bevelSegments: 2,
    curveSegments: 18,
  });
  batGeo.rotateX(-Math.PI * 0.5);
  const batMesh = new THREE.Mesh(batGeo, batMat);
  batMesh.castShadow = true;
  batMesh.receiveShadow = true;

  // Raised central spine rib along the top of the bat
  const spineShape = buildExtrudedBatShape(len * 0.88, baseR * 0.3, tipR * 0.26);
  const spineGeo = new THREE.ExtrudeGeometry(spineShape, {
    depth: 0.0032,
    bevelEnabled: true,
    bevelThickness: 0.0008,
    bevelSize: 0.0007,
    bevelSegments: 2,
    curveSegments: 12,
  });
  spineGeo.rotateX(-Math.PI * 0.5);
  const spineMesh = new THREE.Mesh(spineGeo, batMat);
  spineMesh.position.y = h * 0.96;

  // Stainless pivot bushing & recessed socket bolt
  const bushing = new THREE.Mesh(
    new THREE.CylinderGeometry(baseR * 0.42, baseR * 0.46, h + 0.0055, 18),
    steelMat
  );
  bushing.position.y = h * 0.5 + 0.001;

  const boltHole = new THREE.Mesh(
    new THREE.CylinderGeometry(baseR * 0.19, baseR * 0.19, 0.002, 6),
    new THREE.MeshStandardMaterial({ color: 0x1e293b, metalness: 0.8, roughness: 0.4 })
  );
  boltHole.position.y = h + 0.0038;

  group.add(rubberMesh, batMesh, spineMesh, bushing, boltHole);
  return { group, batMat, rubberMat };
}

/**
 * Detailed Slingshot: 3 chrome star-posts with rubber sleeves, taut white rubber band,
 * illuminated acrylic nautical plastic cap with metallic hex nuts, and under-plastic GI glow.
 */
export function buildSlingshotAssembly({ verts, postR, h, isShowcase, renderStyle }) {
  const group = new THREE.Group();
  const detailed = renderStyle !== 'greybox';

  const chromeMat = new THREE.MeshStandardMaterial({
    color: 0xe8eff7,
    metalness: 0.96,
    roughness: 0.1,
  });
  const sleeveMat = new THREE.MeshStandardMaterial({
    color: 0xf1f5f9,
    roughness: 0.78,
    metalness: 0.02,
  });

  // Compute centroid for outward rubber offset
  const centroid = new THREE.Vector3();
  for (const v of verts) centroid.add(v);
  if (verts.length) centroid.divideScalar(verts.length);

  for (const v of verts) {
    // Chrome base flange
    const flange = new THREE.Mesh(new THREE.CylinderGeometry(postR * 1.15, postR * 1.25, 0.003, 14), chromeMat);
    flange.position.set(v.x, v.y + 0.0015, v.z);
    // Star-post core
    const post = new THREE.Mesh(new THREE.CylinderGeometry(postR * 0.72, postR * 0.85, h, 14), chromeMat);
    post.position.set(v.x, v.y + h * 0.5, v.z);
    post.castShadow = true;
    // Rubber sleeve
    const sleeve = new THREE.Mesh(new THREE.CylinderGeometry(postR * 1.02, postR * 1.02, h * 0.52, 14), sleeveMat);
    sleeve.position.set(v.x, v.y + h * 0.46, v.z);
    // Top hex acorn nut
    const nut = new THREE.Mesh(new THREE.CylinderGeometry(postR * 0.62, postR * 0.62, 0.005, 6), chromeMat);
    nut.position.set(v.x, v.y + h + 0.005, v.z);

    group.add(flange, post, sleeve, nut);
  }

  let capMat = null;
  if (verts.length === 3) {
    // Stretch thick white rubber band cleanly outside post edges
    const bandPts = [];
    for (let i = 0; i < 3; i++) {
      const p = verts[i].clone();
      const out = p.clone().sub(centroid);
      out.y = 0;
      if (out.lengthSq() > 1e-6) out.normalize().multiplyScalar(postR * 0.75);
      p.add(out);
      p.y = verts[i].y + h * 0.48;
      bandPts.push(p);
    }
    bandPts.push(bandPts[0].clone());

    const bandGeo = new THREE.TubeGeometry(
      new THREE.CatmullRomCurve3(bandPts, false, 'catmullrom', 0.06),
      32,
      postR * 0.62,
      10,
      false
    );
    const bandMat = new THREE.MeshStandardMaterial({
      color: 0xf8fafc,
      roughness: 0.76,
      metalness: 0.02,
    });
    const band = new THREE.Mesh(bandGeo, bandMat);
    band.castShadow = true;
    group.add(band);

    // Sculpted illuminated acrylic cap
    const capShape = new THREE.Shape();
    capShape.moveTo(verts[0].x, -verts[0].z);
    capShape.lineTo(verts[1].x, -verts[1].z);
    capShape.lineTo(verts[2].x, -verts[2].z);
    capShape.closePath();

    const capGeo = new THREE.ExtrudeGeometry(capShape, {
      depth: 0.0038,
      bevelEnabled: true,
      bevelThickness: 0.001,
      bevelSize: 0.0015,
      bevelSegments: 2,
    });
    capGeo.rotateX(-Math.PI * 0.5);

    // Normalize UVs across cap bounding box so procedural nautical pattern maps crisply
    capGeo.computeBoundingBox();
    const bb = capGeo.boundingBox;
    const pos = capGeo.attributes.position;
    const uv = capGeo.attributes.uv;
    const dx = Math.max(1e-4, bb.max.x - bb.min.x);
    const dz = Math.max(1e-4, bb.max.z - bb.min.z);
    for (let i = 0; i < pos.count; i++) {
      uv.setXY(i, (pos.getX(i) - bb.min.x) / dx, (pos.getZ(i) - bb.min.z) / dz);
    }
    uv.needsUpdate = true;

    capMat = new THREE.MeshPhysicalMaterial({
      color: detailed ? 0xffffff : 0x475569,
      map: detailed ? createSlingshotPlasticTexture(isShowcase) : null,
      emissive: detailed ? (isShowcase ? 0x7c2d12 : 0x1e3a5f) : 0x000000,
      emissiveIntensity: detailed ? 0.35 : 0,
      transparent: true,
      opacity: 0.9,
      roughness: 0.12,
      clearcoat: 1.0,
    });
    const cap = new THREE.Mesh(capGeo, capMat);
    cap.position.y = verts[0].y + h;
    cap.castShadow = true;
    group.add(cap);

    // Warm under-plastic GI bulb diffuser
    if (detailed) {
      const glowBulb = new THREE.Mesh(
        new THREE.SphereGeometry(0.006, 10, 8),
        new THREE.MeshBasicMaterial({ color: 0xffd580 })
      );
      glowBulb.position.set(centroid.x, verts[0].y + h * 0.55, centroid.z);
      group.add(glowBulb);
    }
  }

  return { group, capMat };
}

/**
 * 3D Yellow Ribbed Buoy/Barrel sculpt (used for barrel toy colliders & barrel-style Pop Bumpers).
 */
export function buildYellowBarrelSculpt({ r = 0.017, h = 0.042 }) {
  const group = new THREE.Group();

  // Lathed barrel profile with subtle curved belly & chamfered chimes
  const pts = [
    new THREE.Vector2(0.001, 0),
    new THREE.Vector2(r * 0.84, 0),
    new THREE.Vector2(r * 0.88, h * 0.08),
    new THREE.Vector2(r * 0.98, h * 0.28),
    new THREE.Vector2(r * 1.04, h * 0.5),
    new THREE.Vector2(r * 0.98, h * 0.72),
    new THREE.Vector2(r * 0.88, h * 0.92),
    new THREE.Vector2(r * 0.84, h),
    new THREE.Vector2(0.001, h),
  ];
  const barrelGeo = new THREE.LatheGeometry(pts, 24);
  const barrelMat = new THREE.MeshPhysicalMaterial({
    color: 0xffffff,
    map: getCached('barrelTex', createBarrelTexture),
    roughness: 0.34,
    metalness: 0.06,
    clearcoat: 0.45,
    clearcoatRoughness: 0.25,
  });
  const body = new THREE.Mesh(barrelGeo, barrelMat);
  body.castShadow = true;
  body.receiveShadow = true;
  group.add(body);

  // Twin black iron clamping hoops with rivets
  const hoopMat = new THREE.MeshStandardMaterial({
    color: 0x161b22,
    metalness: 0.85,
    roughness: 0.35,
  });
  for (const frac of [0.24, 0.76]) {
    const hoop = new THREE.Mesh(
      new THREE.TorusGeometry(r * 0.985, r * 0.085, 8, 24),
      hoopMat
    );
    hoop.rotation.x = Math.PI * 0.5;
    hoop.position.y = h * frac;
    group.add(hoop);
  }

  // Metal top cap rim & recessed bung plug
  const capRim = new THREE.Mesh(
    new THREE.TorusGeometry(r * 0.76, r * 0.07, 8, 20),
    hoopMat
  );
  capRim.rotation.x = Math.PI * 0.5;
  capRim.position.y = h + 0.0006;
  const bung = new THREE.Mesh(
    new THREE.CylinderGeometry(r * 0.16, r * 0.16, 0.0035, 12),
    new THREE.MeshStandardMaterial({ color: 0xcbd5e1, metalness: 0.9, roughness: 0.2 })
  );
  bung.position.set(r * 0.32, h + 0.001, 0);
  group.add(capRim, bung);

  return { group, barrelMat };
}

/**
 * Detailed Pop Bumper: flared chrome skirt, translucent illuminated fluted body,
 * stainless impact ring, and optional Yellow Buoy/Barrel sculpt or illuminated dome cap.
 */
export function buildPopBumperAssembly({ r, h, isBarrelStyle, isShowcase, renderStyle }) {
  const group = new THREE.Group();
  const detailed = renderStyle !== 'greybox';

  const chromeMat = new THREE.MeshStandardMaterial({
    color: 0xe6eef8,
    metalness: 0.96,
    roughness: 0.12,
  });

  // Flared chrome skirt ring
  const skirtPts = [
    new THREE.Vector2(r * 0.52, 0),
    new THREE.Vector2(r * 0.96, 0.002),
    new THREE.Vector2(r * 1.12, 0.006),
    new THREE.Vector2(r * 1.04, 0.009),
    new THREE.Vector2(r * 0.55, 0.005),
  ];
  const skirt = new THREE.Mesh(new THREE.LatheGeometry(skirtPts, 24), chromeMat);
  skirt.position.y = 0.008;
  skirt.castShadow = true;

  // Translucent illuminated bumper body
  const capMat = new THREE.MeshPhysicalMaterial({
    color: isBarrelStyle ? 0xfacc15 : isShowcase ? 0xf97316 : 0x38bdf8,
    emissive: isBarrelStyle ? 0xd97706 : isShowcase ? 0xb45309 : 0x0284c7,
    emissiveIntensity: 0.55,
    roughness: 0.18,
    metalness: 0.05,
    clearcoat: 1.0,
    transparent: true,
    opacity: 0.92,
  });

  const body = new THREE.Mesh(
    new THREE.CylinderGeometry(r * 0.62, r * 0.52, h * 0.58, 16),
    capMat
  );
  body.position.y = h * 0.32;
  body.castShadow = true;

  // Stainless steel kicker ring around body
  const ring = new THREE.Mesh(new THREE.TorusGeometry(r * 0.86, 0.0024, 8, 24), chromeMat);
  ring.rotation.x = Math.PI * 0.5;
  ring.position.y = 0.017;

  // Twin vertical metal guide rods
  for (const ang of [0, Math.PI]) {
    const rod = new THREE.Mesh(new THREE.CylinderGeometry(0.0014, 0.0014, h * 0.55, 8), chromeMat);
    rod.position.set(Math.cos(ang) * r * 0.84, h * 0.3, Math.sin(ang) * r * 0.84);
    group.add(rod);
  }

  group.add(skirt, body, ring);

  if (detailed && isBarrelStyle) {
    // Detailed 3D Yellow Barrel mounted atop the pop bumper with flasher collar
    const { group: barrel } = buildYellowBarrelSculpt({ r: r * 0.82, h: h * 0.92 });
    barrel.position.y = h * 0.52;
    group.add(barrel);

    // Glowing LED ring beneath barrel
    const ledCollar = new THREE.Mesh(new THREE.TorusGeometry(r * 0.74, 0.003, 8, 24), capMat);
    ledCollar.rotation.x = Math.PI * 0.5;
    ledCollar.position.y = h * 0.54;
    group.add(ledCollar);
  } else {
    // Multi-tier sculpted illuminated bumper cap with chrome rim
    const capDome = new THREE.Mesh(
      new THREE.CylinderGeometry(r * 0.96, r * 0.84, 0.011, 24),
      capMat
    );
    capDome.position.y = h * 0.74;
    capDome.castShadow = true;

    const topBezel = new THREE.Mesh(new THREE.TorusGeometry(r * 0.94, 0.0022, 8, 24), chromeMat);
    topBezel.rotation.x = Math.PI * 0.5;
    topBezel.position.y = h * 0.82;

    const centerBadge = new THREE.Mesh(
      new THREE.CylinderGeometry(r * 0.42, r * 0.48, 0.004, 16),
      chromeMat
    );
    centerBadge.position.y = h * 0.88;

    group.add(capDome, topBezel, centerBadge);
  }

  return { group, skirt, capMat };
}

/**
 * Predatory Great-White Shark head & torso bursting upward (`motor_popup_shark` / vertical rising MotorizedTarget).
 * Faces +Z (toward the player).
 */
export function buildSharkSculpt({ halfExtents }) {
  const group = new THREE.Group();
  const s = Math.max(0.023, Math.min(0.036, Math.max(halfExtents.x, halfExtents.z) * 1.15));

  const dorsalMat = new THREE.MeshPhysicalMaterial({
    color: 0x3b556d,
    roughness: 0.34,
    metalness: 0.12,
    clearcoat: 0.55,
    clearcoatRoughness: 0.2,
  });
  const bellyMat = new THREE.MeshPhysicalMaterial({
    color: 0xeaf1f7,
    roughness: 0.38,
    metalness: 0.04,
    clearcoat: 0.45,
  });
  const mouthMat = new THREE.MeshStandardMaterial({
    color: 0x991224,
    roughness: 0.45,
    metalness: 0.05,
  });
  const toothMat = new THREE.MeshStandardMaterial({
    color: 0xfefce8,
    roughness: 0.2,
    metalness: 0.06,
  });
  const eyeMat = new THREE.MeshPhysicalMaterial({
    color: 0x05070a,
    roughness: 0.06,
    metalness: 0.2,
    clearcoat: 1.0,
  });

  // Offset upward (+0.036m) so the predatory snout, jaws, and dorsal crest peek cleanly above the water at rest
  // (when mechanism rests at z = -0.032) and burst dramatically high when raised!
  const bodyGroup = new THREE.Group();
  bodyGroup.position.y = 0.036;
  bodyGroup.rotation.x = -0.35; // Pitch upward toward player

  // Muscular torso base
  const torso = new THREE.Mesh(new THREE.SphereGeometry(s * 0.95, 20, 16), dorsalMat);
  torso.scale.set(0.92, 1.35, 0.95);
  torso.position.set(0, -s * 0.15, -s * 0.12);
  torso.castShadow = true;
  bodyGroup.add(torso);

  // Tapered upper snout & brow
  const snout = new THREE.Mesh(new THREE.ConeGeometry(s * 0.78, s * 1.45, 18), dorsalMat);
  snout.scale.set(0.92, 1.0, 0.85);
  snout.position.set(0, s * 0.82, s * 0.12);
  snout.rotation.x = 0.28;
  snout.castShadow = true;
  bodyGroup.add(snout);

  // White underbelly chest & lower jaw
  const belly = new THREE.Mesh(new THREE.SphereGeometry(s * 0.72, 16, 12), bellyMat);
  belly.scale.set(0.84, 1.1, 0.62);
  belly.position.set(0, -s * 0.12, s * 0.36);
  bodyGroup.add(belly);

  // Open crimson oral cavity
  const cavity = new THREE.Mesh(new THREE.SphereGeometry(s * 0.62, 14, 12), mouthMat);
  cavity.scale.set(0.92, 0.72, 0.85);
  cavity.position.set(0, s * 0.32, s * 0.36);
  bodyGroup.add(cavity);

  // Lower jaw protruding open
  const lowerJaw = new THREE.Mesh(new THREE.CylinderGeometry(s * 0.45, s * 0.6, s * 0.55, 14), bellyMat);
  lowerJaw.scale.set(1.0, 1.0, 0.65);
  lowerJaw.position.set(0, s * 0.02, s * 0.56);
  lowerJaw.rotation.x = 1.05;
  bodyGroup.add(lowerJaw);

  // Crisp rows of sharp white triangular teeth (upper + lower arc)
  const toothGeo = new THREE.ConeGeometry(s * 0.085, s * 0.26, 4);
  for (let i = -3; i <= 3; i++) {
    const ang = i * 0.28;
    const tx = Math.sin(ang) * s * 0.54;
    const tz = s * 0.34 + Math.cos(ang) * s * 0.48;

    const upperTooth = new THREE.Mesh(toothGeo, toothMat);
    upperTooth.position.set(tx, s * 0.44, tz);
    upperTooth.rotation.x = Math.PI + 0.18;
    bodyGroup.add(upperTooth);

    const lowerTooth = new THREE.Mesh(toothGeo, toothMat);
    lowerTooth.scale.setScalar(0.82);
    lowerTooth.position.set(tx * 0.86, s * 0.16, tz * 0.96);
    lowerTooth.rotation.x = -0.15;
    bodyGroup.add(lowerTooth);
  }

  // Glossy obsidian eyes
  for (const side of [-1, 1]) {
    const eye = new THREE.Mesh(new THREE.SphereGeometry(s * 0.13, 10, 8), eyeMat);
    eye.position.set(side * s * 0.58, s * 0.68, s * 0.42);
    bodyGroup.add(eye);

    // Swept pectoral fins
    const finShape = new THREE.Shape();
    finShape.moveTo(0, 0);
    finShape.quadraticCurveTo(s * 0.55, -s * 0.08, s * 0.92, -s * 0.52);
    finShape.quadraticCurveTo(s * 0.35, -s * 0.55, 0, -s * 0.38);
    finShape.closePath();
    const finGeo = new THREE.ExtrudeGeometry(finShape, {
      depth: s * 0.1,
      bevelEnabled: true,
      bevelThickness: s * 0.02,
      bevelSize: s * 0.02,
      bevelSegments: 2,
    });
    const pecFin = new THREE.Mesh(finGeo, dorsalMat);
    pecFin.position.set(side * s * 0.62, -s * 0.15, -s * 0.02);
    if (side < 0) pecFin.scale.x = -1;
    pecFin.rotation.y = side * -0.4;
    pecFin.castShadow = true;
    bodyGroup.add(pecFin);
  }

  // Prominent dorsal fin on back
  const dorsalShape = new THREE.Shape();
  dorsalShape.moveTo(0, 0);
  dorsalShape.quadraticCurveTo(-s * 0.12, s * 0.58, -s * 0.56, s * 0.78);
  dorsalShape.quadraticCurveTo(-s * 0.42, s * 0.32, -s * 0.65, -s * 0.15);
  dorsalShape.closePath();
  const dorsalGeo = new THREE.ExtrudeGeometry(dorsalShape, {
    depth: s * 0.12,
    bevelEnabled: true,
    bevelThickness: s * 0.03,
    bevelSize: s * 0.02,
    bevelSegments: 2,
  });
  dorsalGeo.translate(0, 0, -s * 0.06);
  const dorsalFin = new THREE.Mesh(dorsalGeo, dorsalMat);
  dorsalFin.rotation.y = Math.PI * 0.5;
  dorsalFin.position.set(0, s * 0.2, -s * 0.68);
  dorsalFin.castShadow = true;
  bodyGroup.add(dorsalFin);

  group.add(bodyGroup);
  return { group, mat: dorsalMat };
}

/**
 * Curved Hydrodynamic Shark Dorsal Fin rising from recessed slot (`motor_chum_fin`).
 */
export function buildDorsalFinSculpt({ halfExtents }) {
  const group = new THREE.Group();
  const h = Math.max(0.028, (halfExtents.z || 0.018) * 2.1);
  const depthLen = Math.max(0.028, (halfExtents.y || 0.016) * 2.2);
  const thick = Math.max(0.006, (halfExtents.x || 0.012) * 0.72);

  const finShape = new THREE.Shape();
  finShape.moveTo(depthLen * 0.48, 0);
  finShape.quadraticCurveTo(depthLen * 0.25, h * 0.68, -depthLen * 0.42, h);
  finShape.quadraticCurveTo(-depthLen * 0.22, h * 0.52, -depthLen * 0.46, 0);
  finShape.closePath();

  const finGeo = new THREE.ExtrudeGeometry(finShape, {
    depth: thick,
    bevelEnabled: true,
    bevelThickness: thick * 0.35,
    bevelSize: thick * 0.25,
    bevelSegments: 3,
  });
  finGeo.translate(0, 0, -thick * 0.5);
  // Rotate so fin blade slices along Z_3d (front-to-back) and is slim in X_3d
  finGeo.rotateY(Math.PI * 0.5);

  const finMat = new THREE.MeshPhysicalMaterial({
    color: 0x2d4356,
    emissive: 0x3b0a10,
    emissiveIntensity: 0.22,
    roughness: 0.28,
    metalness: 0.16,
    clearcoat: 0.82,
    clearcoatRoughness: 0.14,
  });

  const finMesh = new THREE.Mesh(finGeo, finMat);
  finMesh.position.y = -h * 0.22;
  finMesh.castShadow = true;
  group.add(finMesh);

  // Subtle crimson water-break glow plate at base
  const glowBase = new THREE.Mesh(
    new THREE.CylinderGeometry(depthLen * 0.45, depthLen * 0.48, 0.0025, 16),
    new THREE.MeshBasicMaterial({
      color: 0xdc2626,
      transparent: true,
      opacity: 0.55,
    })
  );
  glowBase.position.y = -h * 0.2;
  group.add(glowBase);

  return { group, mat: finMat };
}

/**
 * Weathered Wooden Skiff Boat Hull framing the captive ball bash lane.
 */
export function buildBoatHullSculpt({ start3D, end3D }) {
  const group = new THREE.Group();
  const dir = end3D.clone().sub(start3D);
  const laneLen = Math.max(0.065, dir.length());
  const mid = start3D.clone().lerp(end3D, 0.5);

  group.position.set(mid.x, 0.002, mid.z);
  const yaw = Math.atan2(dir.x, dir.z);
  group.rotation.y = yaw;

  const woodMat = new THREE.MeshStandardMaterial({
    color: 0xffffff,
    map: getCached('weatheredWoodTex', createWeatheredWoodTexture),
    roughness: 0.72,
    metalness: 0.05,
  });
  const trimMat = new THREE.MeshStandardMaterial({
    color: 0xe2e8f0,
    roughness: 0.42,
    metalness: 0.1,
  });
  const brassMat = new THREE.MeshStandardMaterial({
    color: 0xd4a348,
    metalness: 0.9,
    roughness: 0.22,
  });

  const halfW = 0.023;
  const hullH = 0.028;

  // Port & Starboard curved gunwale hull sides flanking the captive ball channel
  for (const side of [-1, 1]) {
    const pts = [
      new THREE.Vector3(side * (halfW - 0.002), 0.014, -laneLen * 0.62),
      new THREE.Vector3(side * (halfW + 0.007), 0.016, -laneLen * 0.15),
      new THREE.Vector3(side * (halfW + 0.005), 0.018, laneLen * 0.32),
      new THREE.Vector3(side * (halfW - 0.001), 0.021, laneLen * 0.62),
    ];
    const curve = new THREE.CatmullRomCurve3(pts);
    const plank = new THREE.Mesh(new THREE.TubeGeometry(curve, 18, 0.0055, 8, false), woodMat);
    plank.scale.set(0.65, 2.1, 1.0);
    plank.castShadow = true;
    group.add(plank);

    // White painted upper rub-rail trim
    const rail = new THREE.Mesh(new THREE.TubeGeometry(curve, 18, 0.0022, 6, false), trimMat);
    rail.position.y = 0.011;
    group.add(rail);

    // Brass mooring cleat
    const cleat = new THREE.Mesh(new THREE.BoxGeometry(0.003, 0.003, 0.009), brassMat);
    cleat.position.set(side * (halfW + 0.005), hullH + 0.002, laneLen * 0.22);
    group.add(cleat);
  }

  // Planked wooden floorboards inside the skiff
  const floor = new THREE.Mesh(new THREE.BoxGeometry(halfW * 2.1, 0.003, laneLen * 1.18), woodMat);
  floor.position.y = 0.001;
  floor.receiveShadow = true;
  group.add(floor);

  // Shattered stern/transom framing behind the bash zone (where shark bursts up!)
  for (let i = -2; i <= 2; i++) {
    const shardH = 0.016 + Math.abs(i) * 0.005;
    const shard = new THREE.Mesh(new THREE.BoxGeometry(0.008, shardH, 0.004), woodMat);
    shard.position.set(i * 0.0095, shardH * 0.5, laneLen * 0.62);
    shard.rotation.z = i * 0.12;
    shard.castShadow = true;
    group.add(shard);
  }

  return group;
}

/**
 * Elevated Trawler Ship Deck (`UpperPlayfield` plane):
 * Teak wooden plank deck, white/navy hull coaming & brass handrails, illuminated pilothouse cabin,
 * miniature lookout mast framing the upper playfield, and stainless structural pillars.
 */
export function buildUpperDeckAssembly({ bmin, bmax, W, L, renderStyle }) {
  const group = new THREE.Group();
  const detailed = renderStyle !== 'greybox';

  const dx = Math.max(0.04, Math.abs(bmax.x - bmin.x));
  const dy = Math.max(0.04, Math.abs(bmax.y - bmin.y));
  const deckY = (bmin.z + bmax.z) * 0.5;
  const cx3 = (bmin.x + bmax.x) * 0.5 - 0.5 * W;
  const cz3 = 0.5 * L - (bmin.y + bmax.y) * 0.5;

  // Deck slab with rich teak plank texture
  const deckMat = detailed
    ? new THREE.MeshPhysicalMaterial({
        color: 0xffffff,
        map: getCached('teakTex', createTeakDeckTexture),
        roughness: 0.28,
        metalness: 0.04,
        clearcoat: 0.85,
        clearcoatRoughness: 0.14,
      })
    : new THREE.MeshPhysicalMaterial({
        color: 0x475569,
        transparent: true,
        opacity: 0.72,
        roughness: 0.14,
        clearcoat: 1.0,
      });

  const deckSlab = new THREE.Mesh(new THREE.BoxGeometry(dx, 0.007, dy), deckMat);
  deckSlab.position.set(cx3, deckY - 0.0035, cz3);
  deckSlab.castShadow = true;
  deckSlab.receiveShadow = true;
  group.add(deckSlab);

  if (!detailed) return group;

  const isMainDeck = dx * dy > 0.018;

  // White & navy hull trim skirt around outer rim
  const hullWhiteMat = new THREE.MeshStandardMaterial({ color: 0xeaf0f6, roughness: 0.35, metalness: 0.08 });
  const hullNavyMat = new THREE.MeshStandardMaterial({ color: 0x102a43, roughness: 0.4, metalness: 0.1 });
  const brassMat = new THREE.MeshStandardMaterial({ color: 0xd9a84e, metalness: 0.9, roughness: 0.2 });
  const chromeMat = new THREE.MeshStandardMaterial({ color: 0xdce6f2, metalness: 0.95, roughness: 0.15 });

  if (!isMainDeck) {
    // Sub-deck extension (e.g. flipper wing): flush hull trim on outer edge + single support pillar
    const outerSide = cx3 < 0 ? -1 : 1;
    const edgeTrim = new THREE.Mesh(new THREE.BoxGeometry(0.006, 0.012, dy + 0.004), hullWhiteMat);
    edgeTrim.position.set(cx3 + outerSide * (dx * 0.5 + 0.001), deckY - 0.004, cz3);
    const pillarH = Math.max(0.01, deckY - 0.006);
    const pillar = new THREE.Mesh(new THREE.CylinderGeometry(0.0038, 0.0044, pillarH, 8), chromeMat);
    pillar.position.set(cx3 + outerSide * (dx * 0.36), pillarH * 0.5, cz3 + dy * 0.32);
    group.add(edgeTrim, pillar);
    return group;
  }

  // Trim rail along back & sides
  const trimBack = new THREE.Mesh(new THREE.BoxGeometry(dx + 0.008, 0.014, 0.007), hullWhiteMat);
  trimBack.position.set(cx3, deckY - 0.004, cz3 - dy * 0.5 - 0.002);
  const trimStripe = new THREE.Mesh(new THREE.BoxGeometry(dx + 0.01, 0.005, 0.008), hullNavyMat);
  trimStripe.position.set(cx3, deckY - 0.01, cz3 - dy * 0.5 - 0.002);
  group.add(trimBack, trimStripe);

  for (const side of [-1, 1]) {
    const sideTrim = new THREE.Mesh(new THREE.BoxGeometry(0.007, 0.014, dy + 0.008), hullWhiteMat);
    sideTrim.position.set(cx3 + side * (dx * 0.5 + 0.002), deckY - 0.004, cz3);
    group.add(sideTrim);

    // Brass stanchion handrail along outer deck perimeter
    const rail = new THREE.Mesh(new THREE.CylinderGeometry(0.0014, 0.0014, dy * 0.85, 6), brassMat);
    rail.rotation.x = Math.PI * 0.5;
    rail.position.set(cx3 + side * (dx * 0.5 + 0.002), deckY + 0.018, cz3);
    group.add(rail);

    for (let k = -1; k <= 1; k++) {
      const post = new THREE.Mesh(new THREE.CylinderGeometry(0.0014, 0.0014, 0.019, 6), brassMat);
      post.position.set(cx3 + side * (dx * 0.5 + 0.002), deckY + 0.009, cz3 + k * dy * 0.36);
      group.add(post);
    }
  }

  // Stainless support pillars down to the main playfield at 4 corners
  const pillarH = Math.max(0.01, deckY - 0.006);
  for (const sx of [-1, 1]) {
    for (const sz of [-1, 1]) {
      const pillar = new THREE.Mesh(new THREE.CylinderGeometry(0.004, 0.0048, pillarH, 8), chromeMat);
      pillar.position.set(cx3 + sx * (dx * 0.44), pillarH * 0.5, cz3 + sz * (dy * 0.44));
      pillar.castShadow = true;
      group.add(pillar);
    }
  }

  // Illuminated Pilothouse Cabin & Lookout Mast perched cleanly on the rear edge (outside ball path)
  const cabinW = Math.min(0.058, dx * 0.3);
  const cabinD = 0.03;
  const cabinH = 0.034;
  const cabinGroup = new THREE.Group();
  // Place on outer back corner away from center playfield
  const cabinSide = cx3 < 0 ? -1 : 1;
  cabinGroup.position.set(
    cx3 + cabinSide * (dx * 0.5 - cabinW * 0.52),
    deckY + 0.002,
    cz3 - dy * 0.5 + cabinD * 0.35
  );

  const cabinBody = new THREE.Mesh(new THREE.BoxGeometry(cabinW, cabinH, cabinD), hullWhiteMat);
  cabinBody.position.y = cabinH * 0.5;
  cabinBody.castShadow = true;

  const cabinRoof = new THREE.Mesh(new THREE.BoxGeometry(cabinW + 0.008, 0.005, cabinD + 0.008), hullNavyMat);
  cabinRoof.position.y = cabinH + 0.002;

  const windowMat = new THREE.MeshStandardMaterial({
    color: 0xffe4a0,
    emissive: 0xf59e0b,
    emissiveIntensity: 1.5,
    roughness: 0.15,
  });
  // Warm glowing pilothouse bridge windows
  for (let i = -1; i <= 1; i++) {
    const win = new THREE.Mesh(new THREE.PlaneGeometry(cabinW * 0.24, cabinH * 0.36), windowMat);
    win.position.set(i * cabinW * 0.3, cabinH * 0.62, cabinD * 0.5 + 0.0008);
    cabinGroup.add(win);
  }

  // Miniature lookout mast & crow's nest rising from cabin roof
  const mast = new THREE.Mesh(new THREE.CylinderGeometry(0.002, 0.0028, 0.044, 6), brassMat);
  mast.position.set(0, cabinH + 0.024, 0);
  const crossYard = new THREE.Mesh(new THREE.CylinderGeometry(0.0014, 0.0014, 0.034, 6), brassMat);
  crossYard.rotation.z = Math.PI * 0.5;
  crossYard.position.set(0, cabinH + 0.036, 0);
  const beacon = new THREE.Mesh(
    new THREE.SphereGeometry(0.004, 8, 6),
    new THREE.MeshBasicMaterial({ color: 0xfef08a })
  );
  beacon.position.set(0, cabinH + 0.048, 0);

  cabinGroup.add(cabinBody, cabinRoof, mast, crossYard, beacon);
  group.add(cabinGroup);

  return group;
}

/**
 * 8-spoke Varnished Wood & Brass Nautical Ship's Wheel (`*wheel*` HorizontalSpinner).
 */
export function buildShipsWheelSculpt({ r = 0.026, t = 0.005 }) {
  const group = new THREE.Group();

  const woodMat = new THREE.MeshPhysicalMaterial({
    color: 0x6b3a1e,
    roughness: 0.32,
    metalness: 0.06,
    clearcoat: 0.75,
  });
  const brassMat = new THREE.MeshStandardMaterial({
    color: 0xe3b554,
    metalness: 0.92,
    roughness: 0.2,
  });

  // Outer wooden rim
  const outerRim = new THREE.Mesh(new THREE.TorusGeometry(r * 0.78, t * 0.55, 10, 28), woodMat);
  outerRim.rotation.x = Math.PI * 0.5;
  outerRim.castShadow = true;

  // Inner brass accent ring
  const brassRing = new THREE.Mesh(new THREE.TorusGeometry(r * 0.64, t * 0.26, 8, 24), brassMat);
  brassRing.rotation.x = Math.PI * 0.5;

  // Center brass hub & nut
  const hub = new THREE.Mesh(new THREE.CylinderGeometry(r * 0.24, r * 0.26, t * 1.4, 16), brassMat);
  const capNut = new THREE.Mesh(new THREE.CylinderGeometry(r * 0.12, r * 0.12, t * 1.9, 6), brassMat);

  group.add(outerRim, brassRing, hub, capNut);

  // 8 turned wooden spokes extending beyond outer rim as handles
  for (let i = 0; i < 8; i++) {
    const ang = (i / 8) * Math.PI * 2;
    const spoke = new THREE.Mesh(
      new THREE.CylinderGeometry(t * 0.26, t * 0.34, r * 1.15, 8),
      woodMat
    );
    spoke.rotation.z = Math.PI * 0.5;
    spoke.rotation.y = ang;
    spoke.position.set(Math.cos(ang) * r * 0.56, 0, -Math.sin(ang) * r * 0.56);
    spoke.castShadow = true;

    const tipKnob = new THREE.Mesh(new THREE.SphereGeometry(t * 0.38, 8, 8), brassMat);
    tipKnob.position.set(Math.cos(ang) * r * 1.12, 0, -Math.sin(ang) * r * 1.12);
    group.add(spoke, tipKnob);
  }

  return group;
}

/**
 * Chrome & Brass Deep-Sea Fishing Reel (`*reel*` HorizontalSpinner).
 */
export function buildFishingReelSculpt({ r = 0.024, t = 0.005 }) {
  const group = new THREE.Group();

  const chromeMat = new THREE.MeshStandardMaterial({
    color: 0xe6edf5,
    metalness: 0.96,
    roughness: 0.14,
  });
  const goldBrassMat = new THREE.MeshStandardMaterial({
    color: 0xdca538,
    metalness: 0.9,
    roughness: 0.22,
  });
  const lineMat = new THREE.MeshStandardMaterial({
    color: 0x38bdf8,
    roughness: 0.45,
    metalness: 0.25,
  });
  const knobMat = new THREE.MeshStandardMaterial({
    color: 0x111827,
    roughness: 0.65,
  });

  // Main chrome spool plate
  const basePlate = new THREE.Mesh(new THREE.CylinderGeometry(r * 0.96, r * 0.96, t * 0.9, 24), chromeMat);
  basePlate.castShadow = true;

  // Gold anodized flange & wound line core
  const goldRim = new THREE.Mesh(new THREE.TorusGeometry(r * 0.88, t * 0.45, 10, 24), goldBrassMat);
  goldRim.rotation.x = Math.PI * 0.5;
  goldRim.position.y = t * 0.5;

  const lineDrum = new THREE.Mesh(new THREE.CylinderGeometry(r * 0.62, r * 0.62, t * 1.5, 20), lineMat);
  lineDrum.position.y = t * 0.65;

  // Crossbars & rotating crank handle
  const crankArm = new THREE.Mesh(new THREE.BoxGeometry(r * 1.55, t * 0.5, t * 0.9), chromeMat);
  crankArm.position.set(r * 0.25, t * 1.55, 0);
  crankArm.castShadow = true;

  const crankKnob = new THREE.Mesh(new THREE.CylinderGeometry(t * 0.72, t * 0.6, t * 2.2, 12), knobMat);
  crankKnob.position.set(r * 0.92, t * 2.3, 0);

  const dragStar = new THREE.Mesh(new THREE.CylinderGeometry(r * 0.26, r * 0.3, t * 1.9, 6), goldBrassMat);
  dragStar.position.y = t * 1.25;

  group.add(basePlate, goldRim, lineDrum, crankArm, crankKnob, dragStar);
  return group;
}

/**
 * Galvanized Chum Bucket with Wire Bail & Red Stripe suspended over swinging Newton Captive Ball.
 */
export function buildChumBucketAssembly({ anchor3D, ballR, ballMaterial }) {
  const group = new THREE.Group();

  const galvMat = new THREE.MeshStandardMaterial({
    color: 0xc2ccd6,
    metalness: 0.88,
    roughness: 0.32,
  });
  const redStripeMat = new THREE.MeshStandardMaterial({
    color: 0xdc2626,
    roughness: 0.38,
    metalness: 0.15,
  });
  const chromeMat = new THREE.MeshStandardMaterial({
    color: 0xe6edf5,
    metalness: 0.96,
    roughness: 0.12,
  });

  // Static overhead bracket + bucket housing positioned at anchor3D
  const housing = new THREE.Group();
  housing.position.copy(anchor3D);

  const bR = 0.017;
  const bH = 0.028;
  const bucketPts = [
    new THREE.Vector2(0.001, 0),
    new THREE.Vector2(bR * 0.78, 0),
    new THREE.Vector2(bR * 1.0, bH),
    new THREE.Vector2(bR * 1.06, bH + 0.002),
    new THREE.Vector2(bR * 0.94, bH + 0.002),
    new THREE.Vector2(bR * 0.74, 0.003),
  ];
  const bucket = new THREE.Mesh(new THREE.LatheGeometry(bucketPts, 20), galvMat);
  bucket.position.y = -0.014;
  bucket.castShadow = true;

  const stripe = new THREE.Mesh(
    new THREE.CylinderGeometry(bR * 0.93, bR * 0.88, 0.007, 20, 1, true),
    redStripeMat
  );
  stripe.position.y = 0.0;

  // Wire bail handle arcing over the bucket
  const bail = new THREE.Mesh(
    new THREE.TorusGeometry(bR * 1.02, 0.0013, 8, 20, Math.PI),
    chromeMat
  );
  bail.position.y = bH - 0.014;

  // Mounting support arm
  const mountRod = new THREE.Mesh(new THREE.CylinderGeometry(0.0025, 0.0025, 0.028, 8), chromeMat);
  mountRod.position.set(0, bH + 0.005, 0);

  housing.add(bucket, stripe, bail, mountRod);
  group.add(housing);

  // Moving Newton captive ball + pendulum arm
  const ballMesh = new THREE.Mesh(new THREE.SphereGeometry(ballR, 28, 20), ballMaterial);
  ballMesh.castShadow = true;

  const armMesh = new THREE.Mesh(new THREE.CylinderGeometry(0.0016, 0.0016, 1.0, 8), chromeMat);
  group.add(ballMesh, armMesh);

  return { group, ballMesh, armMesh, anchor3D: anchor3D.clone() };
}

/**
 * Weathered Timber Coastal Shack (`*shack*` / elevated Toy box):
 * Clapboard timber siding, pitched shingled gable roof, glowing warm amber windows,
 * dock pilings, and a hanging brass lantern.
 */
export function buildCoastalShackSculpt({ halfExtents, center3D }) {
  const group = new THREE.Group();
  const w = Math.max(0.045, halfExtents.x * 2);
  const d = Math.max(0.055, halfExtents.y * 2);
  const h = Math.max(0.032, halfExtents.z * 2);

  const woodMat = new THREE.MeshStandardMaterial({
    color: 0xffffff,
    map: getCached('weatheredWoodTex', createWeatheredWoodTexture),
    roughness: 0.78,
    metalness: 0.04,
  });
  const roofMat = new THREE.MeshStandardMaterial({
    color: 0xffffff,
    map: getCached('shingleTex', createShingleRoofTexture),
    roughness: 0.85,
    metalness: 0.08,
  });
  const windowMat = new THREE.MeshStandardMaterial({
    color: 0xffdf8e,
    emissive: 0xf59e0b,
    emissiveIntensity: 1.65,
    roughness: 0.15,
  });
  const frameMat = new THREE.MeshStandardMaterial({ color: 0x261c15, roughness: 0.8 });

  // Main weathered shack cabin walls
  const walls = new THREE.Mesh(new THREE.BoxGeometry(w, h, d), woodMat);
  walls.castShadow = true;
  walls.receiveShadow = true;
  group.add(walls);

  // Pitched triangular gable roof
  const roofH = h * 0.62;
  const roofOver = 0.007;
  const gableShape = new THREE.Shape();
  gableShape.moveTo(-w * 0.5 - roofOver, 0);
  gableShape.lineTo(0, roofH);
  gableShape.lineTo(w * 0.5 + roofOver, 0);
  gableShape.closePath();

  const roofGeo = new THREE.ExtrudeGeometry(gableShape, {
    depth: d + roofOver * 2,
    bevelEnabled: false,
  });
  roofGeo.translate(0, 0, -(d + roofOver * 2) * 0.5);
  const roof = new THREE.Mesh(roofGeo, roofMat);
  roof.position.y = h * 0.5;
  roof.castShadow = true;
  group.add(roof);

  // Glowing warm amber front & side windows with dark mullions
  const winFront = new THREE.Mesh(new THREE.PlaneGeometry(w * 0.36, h * 0.42), windowMat);
  winFront.position.set(-w * 0.16, 0.002, d * 0.5 + 0.0008);
  group.add(winFront);

  // Weathered front door
  const door = new THREE.Mesh(new THREE.BoxGeometry(w * 0.24, h * 0.72, 0.002), frameMat);
  door.position.set(w * 0.22, -h * 0.14, d * 0.5 + 0.001);
  group.add(door);

  // Side windows facing the playfield (-X)
  for (const dz of [-d * 0.22, d * 0.22]) {
    const sw = new THREE.Mesh(new THREE.PlaneGeometry(d * 0.26, h * 0.38), windowMat);
    sw.rotation.y = -Math.PI * 0.5;
    sw.position.set(-w * 0.5 - 0.0008, 0.002, dz);
    group.add(sw);
  }

  // Dockside hanging brass lantern glowing warmly on the front corner
  const lantern = new THREE.Mesh(
    new THREE.SphereGeometry(0.0045, 10, 8),
    new THREE.MeshBasicMaterial({ color: 0xfde047 })
  );
  lantern.position.set(-w * 0.52, h * 0.22, d * 0.46);
  group.add(lantern);

  // Timber dock pilings descending cleanly toward the playfield
  const pilingLen = Math.max(0.02, (center3D?.y || 0.08) - h * 0.5);
  if (pilingLen > 0.012) {
    const pilingGeo = new THREE.CylinderGeometry(0.004, 0.0046, pilingLen, 8);
    for (const sx of [-1, 1]) {
      for (const sz of [-1, 1]) {
        const pile = new THREE.Mesh(pilingGeo, frameMat);
        pile.position.set(sx * (w * 0.42), -h * 0.5 - pilingLen * 0.5, sz * (d * 0.42));
        pile.castShadow = true;
        group.add(pile);
      }
    }
  }

  return group;
}

/**
 * Red-and-white striped 3D Lifebuoy (`*life_ring*`).
 */
export function buildLifeRingSculpt({ r = 0.017 }) {
  const group = new THREE.Group();
  const ringMat = new THREE.MeshPhysicalMaterial({
    color: 0xffffff,
    map: getCached('lifeRingTex', createLifeRingTexture),
    roughness: 0.36,
    metalness: 0.04,
    clearcoat: 0.5,
  });
  const torus = new THREE.Mesh(new THREE.TorusGeometry(r, r * 0.34, 14, 28), ringMat);
  torus.castShadow = true;
  group.add(torus);

  // Rope grab-line ring around outer perimeter
  const rope = new THREE.Mesh(
    new THREE.TorusGeometry(r * 1.28, 0.0014, 6, 24),
    new THREE.MeshStandardMaterial({ color: 0xe7d3b1, roughness: 0.9 })
  );
  group.add(rope);
  return group;
}

/**
 * Molded Standup / Drop Target assembly with bullseye decal, metal leaf-spring backing,
 * and optional Life Ring ornament.
 */
export function buildTargetAssembly({ type, w, h, t, id, isShowcase, renderStyle }) {
  const group = new THREE.Group();
  const detailed = renderStyle !== 'greybox';
  const lowId = String(id || '').toLowerCase();

  const accentHex =
    type === 'DropTarget'
      ? isShowcase
        ? '#f43f5e'
        : '#f59e0b'
      : lowId.includes('life_ring')
        ? '#dc2626'
        : lowId.includes('radio')
          ? '#10b981'
          : '#0ea5e9';

  const mat = new THREE.MeshPhysicalMaterial({
    color: detailed ? 0xffffff : new THREE.Color(accentHex),
    map: detailed ? createTargetDecalTexture(accentHex) : null,
    roughness: 0.25,
    metalness: 0.08,
    clearcoat: 0.7,
  });

  const bladeGroup = new THREE.Group();
  const blade = new THREE.Mesh(new THREE.BoxGeometry(w, h, t), mat);
  blade.castShadow = true;
  blade.receiveShadow = true;
  bladeGroup.add(blade);

  // Stainless steel backing bracket & brass rivet
  const bracket = new THREE.Mesh(
    new THREE.BoxGeometry(w * 0.72, h * 0.84, 0.0022),
    new THREE.MeshStandardMaterial({ color: 0xdbe4ef, metalness: 0.95, roughness: 0.16 })
  );
  bracket.position.z = -t * 0.5 - 0.0012;
  bladeGroup.add(bracket);

  // If this is the Life Ring standup target, crown it with a crisp 3D red/white lifebuoy!
  if (detailed && lowId.includes('life_ring')) {
    const buoy = buildLifeRingSculpt({ r: Math.max(0.013, w * 0.48) });
    buoy.position.set(0, h * 0.42, 0.002);
    bladeGroup.add(buoy);
  }

  group.add(bladeGroup);

  // Recessed playfield slot plate for DropTarget
  if (type === 'DropTarget') {
    const slotPlate = new THREE.Mesh(
      new THREE.BoxGeometry(w + 0.007, 0.002, t + 0.006),
      new THREE.MeshStandardMaterial({ color: 0x0b0f14, metalness: 0.5, roughness: 0.6 })
    );
    slotPlate.position.y = 0.001;
    group.add(slotPlate);
  }

  return { group, blade: bladeGroup, mat };
}

/**
 * Helical Steel Plunger Assembly: moving shooter rod, rubber tip, knurled knob,
 * and an authentic coiled spring that compresses dynamically as you pull!
 */
export function buildPlungerAssembly({ basePos3D, dir3D, tipR, maxPull }) {
  const root = new THREE.Group();
  root.position.copy(basePos3D);
  root.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), dir3D);

  const chromeMat = new THREE.MeshStandardMaterial({
    color: 0xe6eef7,
    metalness: 0.97,
    roughness: 0.12,
  });
  const brassMat = new THREE.MeshStandardMaterial({
    color: 0xe5a93c,
    metalness: 0.85,
    roughness: 0.22,
  });

  // Fixed barrel bushing at front apron plate
  const springRestLen = 0.088;
  const springAnchorY = -0.095;
  const barrel = new THREE.Mesh(
    new THREE.CylinderGeometry(tipR * 1.18, tipR * 1.25, 0.018, 16),
    chromeMat
  );
  barrel.position.y = springAnchorY;
  root.add(barrel);

  // Helical steel compression spring (built from y=0 to y=1 in local spring space, anchored at springAnchorY)
  const coils = 11;
  const springPts = [];
  const steps = coils * 10;
  for (let i = 0; i <= steps; i++) {
    const t = i / steps;
    const ang = t * coils * Math.PI * 2;
    springPts.push(
      new THREE.Vector3(Math.cos(ang) * tipR * 0.82, t, Math.sin(ang) * tipR * 0.82)
    );
  }
  const springCurve = new THREE.CatmullRomCurve3(springPts);
  const springGeo = new THREE.TubeGeometry(springCurve, steps, 0.0016, 6, false);
  const springMesh = new THREE.Mesh(springGeo, chromeMat);
  springMesh.position.y = springAnchorY;
  springMesh.scale.set(1, springRestLen, 1);
  root.add(springMesh);

  // Moving rod + tip + knob group
  const movingGroup = new THREE.Group();
  const rod = new THREE.Mesh(new THREE.CylinderGeometry(tipR * 0.42, tipR * 0.42, 0.165, 12), chromeMat);
  rod.position.y = -0.082;

  const collar = new THREE.Mesh(new THREE.CylinderGeometry(tipR * 0.98, tipR * 0.98, 0.006, 16), chromeMat);
  collar.position.y = -0.01;

  const tip = new THREE.Mesh(
    new THREE.CylinderGeometry(tipR * 0.95, tipR * 0.86, 0.015, 16),
    new THREE.MeshStandardMaterial({ color: 0x18202a, roughness: 0.88 })
  );
  tip.position.y = -0.004;

  const knob = new THREE.Mesh(new THREE.CylinderGeometry(0.016, 0.012, 0.02, 18), brassMat);
  knob.position.y = -0.168;

  movingGroup.add(rod, collar, tip, knob);
  root.add(movingGroup);

  return {
    root,
    updatePull(pullM) {
      const clamped = Math.max(0, Math.min(maxPull * 1.05, pullM));
      movingGroup.position.y = -clamped;
      const curLen = Math.max(0.016, springRestLen - clamped * 0.86);
      springMesh.scale.y = curLen;
    },
  };
}

/**
 * Enhances a WireformRail with gleaming chrome rails, welded cross-braces,
 * and vertical stainless support posts anchoring down to the playfield.
 */
export function buildWireformAssembly({ shape, material, pfTo3D, W, L }) {
  const group = new THREE.Group();
  const wireR = shape.wire_radius || 0.0025;
  const chromeMat = material || new THREE.MeshStandardMaterial({
    color: 0xeef4fb,
    metalness: 1.0,
    roughness: 0.06,
  });

  const addWire = (ptsRaw) => {
    if (!ptsRaw || ptsRaw.length < 2) return null;
    const pts = ptsRaw.map((p) => pfTo3D(p, W, L));
    const curve = new THREE.CatmullRomCurve3(pts, false, 'centripetal', 0.15);
    const tubeGeo = new THREE.TubeGeometry(curve, Math.max(16, pts.length * 5), wireR, 10, false);
    const tube = new THREE.Mesh(tubeGeo, chromeMat);
    tube.castShadow = true;
    group.add(tube);
    return pts;
  };

  const aPts3D = addWire(shape.path_a) || [];
  const bPts3D = addWire(shape.path_b) || [];
  const count = Math.min(aPts3D.length, bPts3D.length);

  // Welded U-cradle cross-ties & vertical playfield support posts
  const footMat = new THREE.MeshStandardMaterial({ color: 0x1e293b, roughness: 0.7 });
  for (let i = 0; i < count; i += 2) {
    const pa = aPts3D[i];
    const pb = bPts3D[i];
    const diff = pb.clone().sub(pa);
    const len = diff.length();
    if (len > 1e-4) {
      const strut = new THREE.Mesh(
        new THREE.CylinderGeometry(wireR * 0.75, wireR * 0.75, len, 6),
        chromeMat
      );
      strut.position.copy(pa).lerp(pb, 0.5);
      strut.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), diff.normalize());
      group.add(strut);
    }

    // Add sturdy stainless vertical support post down to playfield every ~6 nodes if elevated
    if (i > 0 && i % 6 === 0) {
      const mid = pa.clone().lerp(pb, 0.5);
      if (mid.y > 0.025) {
        const post = new THREE.Mesh(
          new THREE.CylinderGeometry(0.0022, 0.0026, mid.y, 8),
          chromeMat
        );
        post.position.set(mid.x, mid.y * 0.5, mid.z);
        post.castShadow = true;
        const foot = new THREE.Mesh(new THREE.CylinderGeometry(0.005, 0.0055, 0.0025, 10), footMat);
        foot.position.set(mid.x, 0.0012, mid.z);
        group.add(post, foot);
      }
    }
  }

  return group;
}

/**
 * Enhances a TriangleMesh ramp with stainless entry archway gate & glowing header strip.
 */
export function buildRampEntranceArch({ col, mesh, pfTo3D, W, L, renderStyle }) {
  if (renderStyle === 'greybox') return null;
  const id = String(col.id || '').toLowerCase();
  if (!id.includes('_lip')) return null;

  const verts = col.shape?.vertices || [];
  if (verts.length < 4) return null;

  // Entry vertices are typically the lowest-Z_pf pair at the front of the ramp lip
  let minY = Infinity;
  for (const v of verts) {
    const vy = Array.isArray(v) ? v[1] : v.y;
    if (vy < minY) minY = vy;
  }
  const frontPts = verts
    .filter((v) => Math.abs((Array.isArray(v) ? v[1] : v.y) - minY) < 0.03)
    .map((v) => pfTo3D(v, W, L));
  if (frontPts.length < 2) return null;

  let leftP = frontPts[0];
  let rightP = frontPts[0];
  for (const p of frontPts) {
    if (p.x < leftP.x) leftP = p;
    if (p.x > rightP.x) rightP = p;
  }
  const span = leftP.distanceTo(rightP);
  if (span < 0.022 || span > 0.14) return null;

  const group = new THREE.Group();
  const mid = leftP.clone().lerp(rightP, 0.5);
  const archH = 0.044;
  const chromeMat = new THREE.MeshStandardMaterial({
    color: 0xe6eef8,
    metalness: 0.96,
    roughness: 0.14,
  });

  const baseY = Math.min(leftP.y, rightP.y);
  for (const p of [leftP, rightP]) {
    const post = new THREE.Mesh(new THREE.CylinderGeometry(0.0026, 0.0032, archH, 10), chromeMat);
    post.position.set(p.x, baseY + archH * 0.5, p.z);
    post.castShadow = true;
    group.add(post);
  }

  const dx = rightP.x - leftP.x;
  const dz = rightP.z - leftP.z;
  const yaw = Math.atan2(-dz, dx);

  const header = new THREE.Mesh(new THREE.BoxGeometry(span + 0.008, 0.008, 0.006), chromeMat);
  header.position.set(mid.x, baseY + archH, mid.z);
  header.rotation.y = yaw;

  const accentColor = id.includes('wave')
    ? 0x22d3ee
    : id.includes('lookout')
      ? 0xf97316
      : mid.x > 0.06
        ? 0xf59e0b
        : 0x38bdf8;
  const ledBar = new THREE.Mesh(
    new THREE.BoxGeometry(span * 0.84, 0.0032, 0.0072),
    new THREE.MeshBasicMaterial({ color: accentColor })
  );
  ledBar.position.set(mid.x, baseY + archH, mid.z);
  ledBar.rotation.y = yaw;

  group.add(header, ledBar);
  return group;
}

/**
 * Classifies an Insert lamp into 'arrow', 'diamond', 'shield', or 'circle' and builds
 * a realistic recessed-bezel illuminated insert mesh + additive bloom halo.
 */
export function classifyInsertShape(lamp) {
  const id = String(lamp.id || '').toLowerCase();
  if (
    id.includes('arrow') ||
    id.includes('orbit') ||
    id.includes('ramp') ||
    id.includes('tide') ||
    id.includes('spiral') ||
    id.includes('harpoon') ||
    id.includes('wave') ||
    id.includes('shack') ||
    id.includes('chum_line') ||
    id.includes('quickshot') ||
    id.includes('lookout')
  ) {
    return 'arrow';
  }
  if (id.includes('shoot_again') || id.includes('wiz_') || id.includes('tidal_surge')) {
    return 'shield';
  }
  if (id.includes('bounty') || id.includes('enc_') || id.includes('beach_') || id.includes('barrel')) {
    return 'diamond';
  }
  return 'circle';
}

export function buildInsertVisual({ lamp, pos3D, col, haloTex }) {
  const shapeKind = classifyInsertShape(lamp);
  const group = new THREE.Group();
  const baseY = Math.max(0.0012, pos3D.y + 0.001);
  group.position.set(pos3D.x, baseY, pos3D.z);

  const bezelMat = new THREE.MeshStandardMaterial({
    color: 0x0b1118,
    roughness: 0.45,
    metalness: 0.4,
  });

  const lensTex =
    shapeKind === 'arrow'
      ? getCached('lensArrowTex', () => createInsertLensTexture(true))
      : getCached('lensCircleTex', () => createInsertLensTexture(false));

  const mat = new THREE.MeshStandardMaterial({
    color: col,
    map: lensTex,
    emissive: col,
    emissiveIntensity: 0.25,
    transparent: true,
    opacity: 0.94,
    roughness: 0.14,
    metalness: 0.04,
  });

  let lensMesh;
  let bezelMesh;

  if (shapeKind === 'arrow') {
    const makeArrowGeo = (scale, depth) => {
      const s = new THREE.Shape();
      // Pointing in +Y_2d -> after rotateX(-PI/2), points in -Z_3d (up the playfield!)
      s.moveTo(0, 0.019 * scale);
      s.lineTo(0.0125 * scale, -0.012 * scale);
      s.lineTo(0, -0.006 * scale);
      s.lineTo(-0.0125 * scale, -0.012 * scale);
      s.closePath();
      const g = new THREE.ExtrudeGeometry(s, { depth, bevelEnabled: false });
      g.rotateX(-Math.PI * 0.5);
      return g;
    };
    bezelMesh = new THREE.Mesh(makeArrowGeo(1.18, 0.0012), bezelMat);
    lensMesh = new THREE.Mesh(makeArrowGeo(1.0, 0.0018), mat);
    lensMesh.position.y = 0.0004;

    // Subtle directional yaw based on lateral playfield position toward upper shot targets
    if (pos3D.x < -0.08) {
      group.rotation.y = 0.16;
    } else if (pos3D.x > 0.08) {
      group.rotation.y = -0.16;
    }
  } else if (shapeKind === 'diamond') {
    const makeDiamondGeo = (r, depth) => {
      const s = new THREE.Shape();
      s.moveTo(0, r * 1.18);
      s.lineTo(r * 0.88, 0);
      s.lineTo(0, -r * 1.18);
      s.lineTo(-r * 0.88, 0);
      s.closePath();
      const g = new THREE.ExtrudeGeometry(s, { depth, bevelEnabled: false });
      g.rotateX(-Math.PI * 0.5);
      return g;
    };
    bezelMesh = new THREE.Mesh(makeDiamondGeo(0.0115, 0.0012), bezelMat);
    lensMesh = new THREE.Mesh(makeDiamondGeo(0.0096, 0.0018), mat);
    lensMesh.position.y = 0.0004;
  } else if (shapeKind === 'shield') {
    const makeShieldGeo = (r, depth) => {
      const s = new THREE.Shape();
      s.moveTo(0, r * 1.25);
      s.lineTo(r * 1.05, r * 0.35);
      s.lineTo(r * 0.68, -r * 1.1);
      s.lineTo(-r * 0.68, -r * 1.1);
      s.lineTo(-r * 1.05, r * 0.35);
      s.closePath();
      const g = new THREE.ExtrudeGeometry(s, { depth, bevelEnabled: false });
      g.rotateX(-Math.PI * 0.5);
      return g;
    };
    bezelMesh = new THREE.Mesh(makeShieldGeo(0.0125, 0.0012), bezelMat);
    lensMesh = new THREE.Mesh(makeShieldGeo(0.0106, 0.0018), mat);
    lensMesh.position.y = 0.0004;
  } else {
    bezelMesh = new THREE.Mesh(new THREE.CylinderGeometry(0.0112, 0.0118, 0.0014, 20), bezelMat);
    lensMesh = new THREE.Mesh(new THREE.CylinderGeometry(0.0095, 0.0095, 0.002, 20), mat);
    lensMesh.position.y = 0.0004;
  }

  const haloMat = new THREE.MeshBasicMaterial({
    map: haloTex,
    color: col,
    transparent: true,
    opacity: 0.0,
    blending: THREE.AdditiveBlending,
    depthWrite: false,
  });
  const haloSize = shapeKind === 'arrow' ? 0.068 : 0.056;
  const halo = new THREE.Mesh(new THREE.PlaneGeometry(haloSize, haloSize), haloMat);
  halo.rotation.x = -Math.PI * 0.5;
  halo.position.y = 0.0024;

  group.add(bezelMesh, lensMesh, halo);
  return { group, mat, haloMat };
}
