import * as THREE from 'three';
import { pfTo3D, pfVecTo3D, readVec3 } from './renderer3d.js';

/**
 * 3D Physics Diagnostic Overlay (UX-12) + Live Service Switch/Coil/Lamp Matrix (UX-13, LM-6).
 */
export class PhysicsDebugOverlay {
  constructor(parentGroup) {
    this.root = new THREE.Group();
    this.root.visible = false;
    parentGroup.add(this.root);

    this.enabled = false;
    this.tableWidth = 0.51435;
    this.tableLength = 1.0668;

    this.velArrows = [];
    this.omegaArrows = [];
    this.contactMarkers = [];
    this.contactArrows = [];
    this.impulseArrows = [];

    // Trajectory prediction line
    this.maxTrajPts = 256;
    const trajGeo = new THREE.BufferGeometry();
    this.trajPositions = new Float32Array(this.maxTrajPts * 3);
    trajGeo.setAttribute('position', new THREE.BufferAttribute(this.trajPositions, 3));
    trajGeo.setDrawRange(0, 0);
    this.trajLine = new THREE.Line(
      trajGeo,
      new THREE.LineBasicMaterial({ color: 0x22d3ee, transparent: true, opacity: 0.9 })
    );
    this.trajLine.frustumCulled = false;
    this.root.add(this.trajLine);
  }

  setDimensions(width, length) {
    this.tableWidth = width || 0.51435;
    this.tableLength = length || 1.0668;
  }

  setEnabled(enabled) {
    this.enabled = Boolean(enabled);
    this.root.visible = this.enabled;
  }

  _getArrow(pool, idx, colorHex) {
    while (pool.length <= idx) {
      const arrow = new THREE.ArrowHelper(
        new THREE.Vector3(0, 1, 0),
        new THREE.Vector3(),
        0.05,
        colorHex,
        0.012,
        0.006
      );
      this.root.add(arrow);
      pool.push(arrow);
    }
    return pool[idx];
  }

  _getMarker(pool, idx, colorHex) {
    while (pool.length <= idx) {
      const mesh = new THREE.Mesh(
        new THREE.SphereGeometry(0.004, 10, 8),
        new THREE.MeshBasicMaterial({ color: colorHex })
      );
      this.root.add(mesh);
      pool.push(mesh);
    }
    return pool[idx];
  }

  update(snap) {
    if (!this.enabled || !snap) return;

    const W = this.tableWidth;
    const L = this.tableLength;
    const tmpPos = new THREE.Vector3();
    const tmpDir = new THREE.Vector3();

    // Hide all pooled primitives first
    for (const a of this.velArrows) a.visible = false;
    for (const a of this.omegaArrows) a.visible = false;
    for (const m of this.contactMarkers) m.visible = false;
    for (const a of this.contactArrows) a.visible = false;
    for (const a of this.impulseArrows) a.visible = false;

    // 1. Ball Velocity & Angular Velocity Vectors
    const balls = snap.balls || [];
    for (let i = 0; i < balls.length; i++) {
      const b = balls[i];
      pfTo3D(b.pos, W, L, tmpPos);

      pfVecTo3D(b.vel, tmpDir);
      const speed = tmpDir.length();
      if (speed > 0.02) {
        const arrow = this._getArrow(this.velArrows, i, 0x22d3ee);
        arrow.visible = true;
        arrow.position.copy(tmpPos);
        arrow.setDirection(tmpDir.normalize());
        const len = Math.max(0.018, Math.min(0.32, speed * 0.05));
        arrow.setLength(len, Math.min(0.018, len * 0.3), 0.007);
      }

      pfVecTo3D(b.omega, tmpDir);
      const spin = tmpDir.length();
      if (spin > 0.5) {
        const arrow = this._getArrow(this.omegaArrows, i, 0xf59e0b);
        arrow.visible = true;
        arrow.position.copy(tmpPos);
        arrow.setDirection(tmpDir.normalize());
        const len = Math.max(0.018, Math.min(0.14, spin * 0.0015));
        arrow.setLength(len, Math.min(0.014, len * 0.3), 0.006);
      }
    }

    // 2. Contact Points & Normals
    const contacts = snap.debug?.contacts || [];
    for (let i = 0; i < contacts.length; i++) {
      const c = contacts[i];
      pfTo3D(c.point, W, L, tmpPos);
      const marker = this._getMarker(this.contactMarkers, i, 0x10b981);
      marker.visible = true;
      marker.position.copy(tmpPos);

      pfVecTo3D(c.normal, tmpDir);
      if (tmpDir.lengthSq() > 1e-8) {
        const arrow = this._getArrow(this.contactArrows, i, 0x10b981);
        arrow.visible = true;
        arrow.position.copy(tmpPos);
        arrow.setDirection(tmpDir.normalize());
        const len = Math.max(0.02, Math.min(0.18, 0.025 + (c.normal_impulse || 0) * 0.35));
        arrow.setLength(len, 0.01, 0.005);
      }
    }

    // 3. Impulses
    const impulses = snap.debug?.impulses || [];
    for (let i = 0; i < impulses.length; i++) {
      const imp = impulses[i];
      pfTo3D(imp.pos, W, L, tmpPos);
      pfVecTo3D(imp.impulse, tmpDir);
      const mag = tmpDir.length();
      if (mag > 1e-4) {
        const arrow = this._getArrow(this.impulseArrows, i, 0xfb7185);
        arrow.visible = true;
        arrow.position.copy(tmpPos);
        arrow.setDirection(tmpDir.normalize());
        const len = Math.max(0.02, Math.min(0.22, mag * 0.4));
        arrow.setLength(len, 0.012, 0.006);
      }
    }

    // 4. Trajectory Prediction Spline
    const traj = snap.debug?.trajectory_preview || [];
    const count = Math.min(this.maxTrajPts, traj.length);
    for (let i = 0; i < count; i++) {
      const pt = readVec3(traj[i]);
      this.trajPositions[i * 3] = pt.x - 0.5 * W;
      this.trajPositions[i * 3 + 1] = pt.z + 0.001;
      this.trajPositions[i * 3 + 2] = 0.5 * L - pt.y;
    }
    this.trajLine.geometry.attributes.position.needsUpdate = true;
    this.trajLine.geometry.setDrawRange(0, count);
    this.trajLine.visible = count >= 2;
  }
}

export class ServiceMatrixView {
  constructor({ switchListEl, coilListEl, lampListEl, faultListEl, onCommand }) {
    this.switchListEl = switchListEl;
    this.coilListEl = coilListEl;
    this.lampListEl = lampListEl;
    this.faultListEl = faultListEl;
    this.onCommand = onCommand;

    this.switchDots = new Map();
    this.switchStates = new Map();
    this.lampSwatches = new Map();
    this.lampOnState = new Map();
    this.lastFaultKey = '';
  }

  bindTable(table) {
    this.switchDots.clear();
    this.switchStates.clear();
    this.lampSwatches.clear();
    this.lampOnState.clear();

    const wiring = table?.wiring || {};

    // Coils
    this.coilListEl.innerHTML = '';
    const coils = wiring.coils || [];
    if (!coils.length) {
      this.coilListEl.innerHTML = '<div class="empty-note mono">No coils wired.</div>';
    } else {
      for (const coil of coils) {
        const row = document.createElement('div');
        row.className = 'matrix-item';
        row.innerHTML = `
          <div class="matrix-item-info">
            <span class="matrix-num">#${String(coil.number ?? 0).padStart(2, '0')}</span>
            <span class="matrix-name" title="${coil.id}">${coil.name || coil.id}</span>
          </div>
          <button type="button" class="btn-instrument btn-sm">Pulse</button>
        `;
        row.querySelector('button').addEventListener('click', () => {
          this.onCommand({
            type: 'ServiceFireCoil',
            coil_id: coil.id,
            duration_ms: coil.pulse_ms || 25,
          });
        });
        this.coilListEl.appendChild(row);
      }
    }

    // Switches
    this.switchListEl.innerHTML = '';
    const switches = wiring.switches || [];
    if (!switches.length) {
      this.switchListEl.innerHTML = '<div class="empty-note mono">No switches wired.</div>';
    } else {
      for (const sw of switches) {
        const row = document.createElement('div');
        row.className = 'matrix-item';
        row.innerHTML = `
          <div class="matrix-item-info">
            <span class="matrix-dot"></span>
            <span class="matrix-num">#${String(sw.number ?? 0).padStart(2, '0')}</span>
            <span class="matrix-name" title="${sw.id}">${sw.name || sw.id}</span>
          </div>
          <button type="button" class="btn-instrument btn-sm">Pulse</button>
        `;
        const dot = row.querySelector('.matrix-dot');
        this.switchDots.set(sw.id, dot);
        this.switchStates.set(sw.id, Boolean(sw.normally_closed));

        row.querySelector('button').addEventListener('click', () => {
          const nextClosed = !this.switchStates.get(sw.id);
          this.onCommand({
            type: 'ServiceTriggerSwitch',
            switch_id: sw.id,
            closed: nextClosed,
          });
          setTimeout(() => {
            this.onCommand({
              type: 'ServiceTriggerSwitch',
              switch_id: sw.id,
              closed: !nextClosed,
            });
          }, 90);
        });
        this.switchListEl.appendChild(row);
      }
    }

    // Lamps
    this.lampListEl.innerHTML = '';
    const lamps = wiring.lamps || [];
    if (!lamps.length) {
      this.lampListEl.innerHTML = '<div class="empty-note mono">No lamps wired.</div>';
    } else {
      for (const lamp of lamps) {
        const row = document.createElement('div');
        row.className = 'matrix-item';
        const c = lamp.default_color || [1, 0.8, 0.3];
        row.innerHTML = `
          <div class="matrix-item-info">
            <span class="lamp-swatch"></span>
            <span class="matrix-num">#${String(lamp.number ?? 0).padStart(2, '0')}</span>
            <span class="matrix-name" title="${lamp.id}">${lamp.name || lamp.id}</span>
          </div>
          <button type="button" class="btn-instrument btn-sm">Toggle</button>
        `;
        const swatch = row.querySelector('.lamp-swatch');
        swatch.style.backgroundColor = `rgb(${Math.round(c[0] * 255)}, ${Math.round(c[1] * 255)}, ${Math.round(c[2] * 255)})`;
        this.lampSwatches.set(lamp.id, swatch);
        this.lampOnState.set(lamp.id, false);

        row.querySelector('button').addEventListener('click', () => {
          const nextOn = !this.lampOnState.get(lamp.id);
          this.lampOnState.set(lamp.id, nextOn);
          this.onCommand({
            type: 'ServiceToggleLamp',
            lamp_id: lamp.id,
            on: nextOn,
            color: c,
          });
        });
        this.lampListEl.appendChild(row);
      }
    }
  }

  updateFromSnapshot(snap) {
    if (!snap) return;

    for (const sw of snap.switches || []) {
      this.switchStates.set(sw.id, Boolean(sw.closed));
      const dot = this.switchDots.get(sw.id);
      if (dot) {
        dot.classList.toggle('on', Boolean(sw.closed));
      }
    }

    for (const lamp of snap.lamps || []) {
      const swatch = this.lampSwatches.get(lamp.id);
      if (!swatch) continue;
      const on = (lamp.intensity || 0) > 0.05;
      this.lampOnState.set(lamp.id, on);
      const c = lamp.color || [1, 1, 1];
      const scale = Math.min(1, 0.25 + (lamp.intensity || 0));
      swatch.style.backgroundColor = `rgb(${Math.round(c[0] * 255 * scale)}, ${Math.round(c[1] * 255 * scale)}, ${Math.round(c[2] * 255 * scale)})`;
      swatch.style.boxShadow = on
        ? `0 0 7px rgba(${Math.round(c[0] * 255)}, ${Math.round(c[1] * 255)}, ${Math.round(c[2] * 255)}, 0.85)`
        : 'none';
    }

    // Fault alerts
    const faults = snap.fault_alerts || [];
    const faultKey = faults.map((f) => `${f.mechanism_id}:${f.time_us}`).join('|');
    if (faultKey !== this.lastFaultKey) {
      this.lastFaultKey = faultKey;
      this.faultListEl.innerHTML = '';
      if (!faults.length) {
        this.faultListEl.innerHTML = '<div class="empty-note mono">No active mechanism faults.</div>';
      } else {
        for (const f of faults) {
          const item = document.createElement('div');
          item.className = 'fault-alert-item mono';
          item.textContent = `[${f.mechanism_id}] ${f.message}`;
          this.faultListEl.appendChild(item);
        }
      }
    }
  }
}
