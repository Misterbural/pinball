/**
 * Workbench UI Controller: Training placement & loop, 7-technique Workshop drills,
 * Machine Tuning, Camera/Audio controls, Replay import/export, Keybinding & Gamepad (UX-1 .. UX-14, HP-1).
 */

export const DEFAULT_KEYMAP = {
  leftFlipper: 'ShiftLeft',
  rightFlipper: 'ShiftRight',
  action: 'Space',
  plunger: 'Enter',
  nudgeLeft: 'KeyZ',
  nudgeRight: 'KeyX',
  nudgeForward: 'KeyC',
  start: 'Digit1',
  extraBall: 'Digit2',
  service: 'Escape',
  pause: 'KeyP',
  debugOverlay: 'F3',
};

const KEYMAP_LABELS = {
  leftFlipper: 'Left Flipper',
  rightFlipper: 'Right Flipper',
  action: 'Action / Fire',
  plunger: 'Plunger Pull',
  nudgeLeft: 'Nudge Left',
  nudgeRight: 'Nudge Right',
  nudgeForward: 'Nudge Forward',
  start: 'Start Game',
  extraBall: 'Extra Ball',
  service: 'Service Key',
  pause: 'Pause / Resume',
  debugOverlay: 'Debug Overlay',
};

const CANONICAL_DRILLS = [
  {
    id: 'drill_cradle',
    technique: 'Cradle',
    name: 'Ball Cradle',
    description: 'Catch and stabilize a fast ball cleanly on a raised flipper.',
  },
  {
    id: 'drill_dead_flip',
    technique: 'DeadFlip',
    name: 'Dead Flip (Bounce Pass)',
    description: 'Let the ball bounce passively off an inactive flipper to the opposite side.',
  },
  {
    id: 'drill_post_pass',
    technique: 'PostPass',
    name: 'Post Pass',
    description: 'Transfer a cradled ball off the flipper rubber tip across the center gap.',
  },
  {
    id: 'drill_tap_pass',
    technique: 'TapPass',
    name: 'Tap Pass',
    description: 'Execute a micro-tap impulse (<40ms) to nudge a ball to the opposite flipper.',
  },
  {
    id: 'drill_live_catch',
    technique: 'LiveCatch',
    name: 'Live Catch',
    description: 'Drop the flipper synchronously as the ball arrives to kill vertical momentum.',
  },
  {
    id: 'drill_drop_catch',
    technique: 'DropCatch',
    name: 'Drop Catch',
    description: 'Release a held flipper right before impact to absorb ball energy.',
  },
  {
    id: 'drill_nudge_pass',
    technique: 'NudgePass',
    name: 'Nudge Pass & Outlane Save',
    description: 'Apply controlled cabinet nudge to redirect trajectory away from drain/outlane.',
  },
];

const STORAGE_KEYMAP = 'pinball_web_keymap_v1';

export class InputController {
  constructor({ bridge, onUiAction, onVisualInput }) {
    this.bridge = bridge;
    this.onUiAction = onUiAction;
    this.onVisualInput = onVisualInput;

    this.keymap = this._loadKeymap();
    this.listeningAction = null;
    this.pressedCodes = new Set();

    // Plunger pull progressive hold (UX-2 / UX-1)
    this.plungerHeld = false;
    this.plungerPull = 0;

    // Nudge settings
    this.nudgeStrength = 1.35;
    this.gamepadDeadzone = 0.24;
    this.rumbleEnabled = true;

    // Gamepad state tracking
    this.gpState = {
      connectedName: 'NONE',
      leftFlip: false,
      rightFlip: false,
      action: false,
      start: false,
      extraBall: false,
      plungerVal: 0,
      lastNudgeAt: 0,
    };
    this.lastRumbleAt = 0;

    // Track Space long-hold nudge as well as dedicated nudgeForward key
    this.spaceDownAt = 0;
    this.spaceLongTriggered = false;

    this._bindKeyboard();
  }

  _loadKeymap() {
    try {
      const saved = JSON.parse(localStorage.getItem(STORAGE_KEYMAP) || 'null');
      if (saved && typeof saved === 'object') {
        return { ...DEFAULT_KEYMAP, ...saved };
      }
    } catch {
      // ignore storage errors
    }
    return { ...DEFAULT_KEYMAP };
  }

  saveKeymap() {
    try {
      localStorage.setItem(STORAGE_KEYMAP, JSON.stringify(this.keymap));
    } catch {
      // ignore
    }
  }

  resetKeymap() {
    this.keymap = { ...DEFAULT_KEYMAP };
    this.saveKeymap();
  }

  isVideoModeActive() {
    return Boolean(this.bridge.lastSnapshot?.lcd?.video_mode?.active);
  }

  getPlungerPull() {
    return Math.max(this.plungerPull || 0, this.gpState.plungerVal || 0);
  }

  _matchesAction(action, code) {
    if (code === this.keymap[action]) return true;
    if (action === 'leftFlipper') {
      return code === 'ShiftLeft' || code === 'ArrowLeft' || code === 'KeyA';
    }
    if (action === 'rightFlipper') {
      return code === 'ShiftRight' || code === 'ArrowRight' || code === 'KeyD';
    }
    if (action === 'plunger') {
      return code === 'Enter' || code === 'ArrowDown';
    }
    if (action === 'nudgeForward') {
      return code === 'KeyC' || code === 'ArrowUp';
    }
    return false;
  }

  _isAnyKeyHeldFor(action) {
    for (const c of this.pressedCodes) {
      if (this._matchesAction(action, c)) return true;
    }
    return false;
  }

  _bindKeyboard() {
    window.addEventListener('keydown', (e) => {
      if (this.listeningAction) {
        e.preventDefault();
        if (e.code !== 'Escape') {
          this.keymap[this.listeningAction] = e.code;
          this.saveKeymap();
        }
        this.listeningAction = null;
        this.onUiAction?.('keymapChanged');
        return;
      }

      // Ignore typing inside numeric/select inputs
      const tag = e.target?.tagName;
      if (tag === 'INPUT' || tag === 'SELECT' || tag === 'TEXTAREA') return;

      // Never suppress distinct rapid taps; only ignore OS key auto-repeat (UX-1)
      if (e.repeat) {
        if (
          this._matchesAction('plunger', e.code) ||
          this._matchesAction('action', e.code) ||
          this._matchesAction('leftFlipper', e.code) ||
          this._matchesAction('rightFlipper', e.code) ||
          this._matchesAction('nudgeForward', e.code)
        ) {
          e.preventDefault();
        }
        return;
      }

      const wasLeftHeld = this._isAnyKeyHeldFor('leftFlipper');
      const wasRightHeld = this._isAnyKeyHeldFor('rightFlipper');
      const wasPlungerHeld = this._isAnyKeyHeldFor('plunger');
      this.pressedCodes.add(e.code);

      if (this._matchesAction('leftFlipper', e.code)) {
        e.preventDefault();
        if (!wasLeftHeld) {
          this.bridge.pushInput({ LeftFlipper: true });
          if (this.isVideoModeActive()) this.bridge.pushInput({ VideoLeft: true });
          this.onVisualInput?.('leftFlip', true);
        }
      } else if (this._matchesAction('rightFlipper', e.code)) {
        e.preventDefault();
        if (!wasRightHeld) {
          this.bridge.pushInput({ RightFlipper: true });
          if (this.isVideoModeActive()) this.bridge.pushInput({ VideoRight: true });
          this.onVisualInput?.('rightFlip', true);
        }
      } else if (this._matchesAction('action', e.code)) {
        e.preventDefault();
        this.spaceDownAt = performance.now();
        this.spaceLongTriggered = false;
        this.bridge.pushInput({ ActionButton: true });
        if (this.isVideoModeActive()) {
          this.bridge.pushInput({ VideoFire: true });
          this.onUiAction?.('videoFire');
        }
        this.onVisualInput?.('action', true);
      } else if (this._matchesAction('plunger', e.code)) {
        e.preventDefault();
        if (!wasPlungerHeld) {
          this.plungerHeld = true;
          this.onVisualInput?.('plunger', true);
        }
      } else if (this._matchesAction('nudgeLeft', e.code)) {
        this.bridge.pushInput({ Nudge: { fx: -this.nudgeStrength, fy: 0.25 * this.nudgeStrength } });
      } else if (this._matchesAction('nudgeRight', e.code)) {
        this.bridge.pushInput({ Nudge: { fx: this.nudgeStrength, fy: 0.25 * this.nudgeStrength } });
      } else if (this._matchesAction('nudgeForward', e.code)) {
        e.preventDefault();
        this.bridge.pushInput({ Nudge: { fx: 0.0, fy: this.nudgeStrength } });
      } else if (this._matchesAction('start', e.code)) {
        this.onUiAction?.('startGame');
      } else if (this._matchesAction('extraBall', e.code)) {
        this.bridge.pushInput('ExtraBall');
      } else if (this._matchesAction('service', e.code)) {
        this.onUiAction?.('escapeOrService');
      } else if (this._matchesAction('pause', e.code)) {
        this.onUiAction?.('togglePause');
      } else if (this._matchesAction('debugOverlay', e.code)) {
        e.preventDefault();
        this.onUiAction?.('toggleDebug');
      }
    });

    window.addEventListener('keyup', (e) => {
      this.pressedCodes.delete(e.code);
      if (this._matchesAction('leftFlipper', e.code) && !this._isAnyKeyHeldFor('leftFlipper')) {
        this.bridge.pushInput({ LeftFlipper: false });
        if (this.isVideoModeActive()) this.bridge.pushInput({ VideoLeft: false });
        this.onVisualInput?.('leftFlip', false);
      } else if (this._matchesAction('rightFlipper', e.code) && !this._isAnyKeyHeldFor('rightFlipper')) {
        this.bridge.pushInput({ RightFlipper: false });
        if (this.isVideoModeActive()) this.bridge.pushInput({ VideoRight: false });
        this.onVisualInput?.('rightFlip', false);
      } else if (this._matchesAction('action', e.code)) {
        this.spaceDownAt = 0;
        this.bridge.pushInput({ ActionButton: false });
        if (this.isVideoModeActive()) this.bridge.pushInput({ VideoFire: false });
        this.onVisualInput?.('action', false);
      } else if (this._matchesAction('plunger', e.code) && !this._isAnyKeyHeldFor('plunger')) {
        if (this.plungerHeld) {
          this.plungerHeld = false;
          this.plungerPull = 0;
          this.bridge.pushInput('PlungerRelease');
          this.onVisualInput?.('plunger', false);
        }
      }
    });

    window.addEventListener('blur', () => {
      this.pressedCodes.clear();
      this.bridge.pushInput({ LeftFlipper: false });
      this.bridge.pushInput({ RightFlipper: false });
      this.bridge.pushInput({ ActionButton: false });
      if (this.plungerHeld) {
        this.plungerHeld = false;
        this.plungerPull = 0;
        this.bridge.pushInput('PlungerRelease');
      }
      this.onVisualInput?.('leftFlip', false);
      this.onVisualInput?.('rightFlip', false);
      this.onVisualInput?.('action', false);
      this.onVisualInput?.('plunger', false);
    });
  }

  pollPerFrame(dtSec, snap) {
    // 1. Progressive keyboard plunger pull (smooth 0% -> 100% over 0.9s)
    if (this.plungerHeld) {
      this.plungerPull = Math.min(1.0, this.plungerPull + dtSec * 1.11);
      this.bridge.pushInput({ PlungerPull: this.plungerPull });
    }

    // Spec UX-3 / Table: Space long hold triggers forward nudge if held > 450 ms (not in video mode)
    if (
      this.spaceDownAt > 0 &&
      !this.spaceLongTriggered &&
      !this.isVideoModeActive() &&
      performance.now() - this.spaceDownAt > 450
    ) {
      this.spaceLongTriggered = true;
      this.bridge.pushInput({ Nudge: { fx: 0, fy: this.nudgeStrength } });
    }

    // 2. Gamepad API polling (UX-2, HP-1)
    const pads = navigator.getGamepads ? navigator.getGamepads() : [];
    const gp = pads ? Array.from(pads).find((p) => p && p.connected) : null;

    if (!gp) {
      this.gpState.connectedName = 'NONE';
      return;
    }

    this.gpState.connectedName = gp.id ? gp.id.slice(0, 14).toUpperCase() : 'PAD 1';

    const leftFlip = Boolean(gp.buttons[6]?.pressed || gp.buttons[4]?.pressed);
    const rightFlip = Boolean(gp.buttons[7]?.pressed || gp.buttons[5]?.pressed);
    const actionBtn = Boolean(gp.buttons[0]?.pressed);
    const startBtn = Boolean(gp.buttons[9]?.pressed);
    const extraBtn = Boolean(gp.buttons[8]?.pressed);

    if (leftFlip !== this.gpState.leftFlip) {
      this.gpState.leftFlip = leftFlip;
      this.bridge.pushInput({ LeftFlipper: leftFlip });
      if (this.isVideoModeActive()) this.bridge.pushInput({ VideoLeft: leftFlip });
      this.onVisualInput?.('leftFlip', leftFlip);
    }
    if (rightFlip !== this.gpState.rightFlip) {
      this.gpState.rightFlip = rightFlip;
      this.bridge.pushInput({ RightFlipper: rightFlip });
      if (this.isVideoModeActive()) this.bridge.pushInput({ VideoRight: rightFlip });
      this.onVisualInput?.('rightFlip', rightFlip);
    }
    if (actionBtn !== this.gpState.action) {
      this.gpState.action = actionBtn;
      this.bridge.pushInput({ ActionButton: actionBtn });
      if (this.isVideoModeActive()) {
        this.bridge.pushInput({ VideoFire: actionBtn });
        if (actionBtn) this.onUiAction?.('videoFire');
      }
      this.onVisualInput?.('action', actionBtn);
    }
    if (startBtn && !this.gpState.start) {
      this.onUiAction?.('startGame');
    }
    this.gpState.start = startBtn;

    if (extraBtn && !this.gpState.extraBall) {
      this.bridge.pushInput('ExtraBall');
    }
    this.gpState.extraBall = extraBtn;

    // Analog Plunger on Left Stick Y downward (axes[1] > deadzone)
    const rawPlunge = Math.max(0, gp.axes[1] ?? 0);
    const plungeNorm =
      rawPlunge > this.gamepadDeadzone
        ? (rawPlunge - this.gamepadDeadzone) / (1 - this.gamepadDeadzone)
        : 0;
    if (plungeNorm > 0.02) {
      this.gpState.plungerVal = plungeNorm;
      this.bridge.pushInput({ PlungerPull: plungeNorm });
      this.onVisualInput?.('plunger', true);
    } else if (this.gpState.plungerVal > 0.08) {
      this.gpState.plungerVal = 0;
      this.bridge.pushInput('PlungerRelease');
      this.onVisualInput?.('plunger', false);
    }

    // Right Stick Nudge with deadzone & impulse threshold (axes[2], axes[3])
    const rx = gp.axes[2] ?? 0;
    const ry = -(gp.axes[3] ?? 0);
    const rMag = Math.hypot(rx, ry);
    const now = performance.now();
    if (rMag > Math.max(this.gamepadDeadzone, 0.42) && now - this.gpState.lastNudgeAt > 220) {
      this.gpState.lastNudgeAt = now;
      const scale = ((rMag - this.gamepadDeadzone) / (1 - this.gamepadDeadzone)) * this.nudgeStrength;
      this.bridge.pushInput({
        Nudge: { fx: (rx / rMag) * scale, fy: (ry / rMag) * scale },
      });
    }

    // Haptic Rumble on high-impulse coils / shaker (HP-1)
    if (this.rumbleEnabled && snap && gp.vibrationActuator?.playEffect && now - this.lastRumbleAt > 40) {
      const shaker = snap.cabinet?.shaker_intensity || 0;
      let maxCoil = 0;
      for (const ev of snap.audio_events || []) {
        if (ev.kind === 'Coil' || ev.kind === 'Impact') {
          maxCoil = Math.max(maxCoil, ev.impulse || 0.25);
        }
      }
      const strength = Math.max(shaker, Math.min(1, maxCoil * 0.4));
      if (strength > 0.14) {
        this.lastRumbleAt = now;
        gp.vibrationActuator
          .playEffect('dual-rumble', {
            startDelay: 0,
            duration: 55,
            weakMagnitude: Math.min(1, strength * 0.9),
            strongMagnitude: Math.min(1, strength * 0.65),
          })
          .catch(() => {});
      }
    }
  }
}

export class TrainingWorkbenchUI {
  constructor({ bridge, renderer3d, cameraRig, audio, debugOverlay, serviceMatrix, input, lcdDisplay }) {
    this.bridge = bridge;
    this.renderer3d = renderer3d;
    this.cameraRig = cameraRig;
    this.audio = audio;
    this.debugOverlay = debugOverlay;
    this.serviceMatrix = serviceMatrix;
    this.input = input;
    this.lcdDisplay = lcdDisplay;

    this.selectedDrillId = CANONICAL_DRILLS[0].id;
    this.clickPlaceMode = false;
    this.placeDragStart = null;
    this.loopLastShot = false;
    this.lastShotSpec = {
      pos: { x: 0.25, y: 0.45, z: 0.0135 },
      vel: { x: 0.0, y: -1.4, z: 0.0 },
      omega: { x: 0, y: 0, z: 0 },
    };
    this.wasBallInPlay = false;
    this.lastAutoLoopAt = 0;

    this.tuning = {
      slope_deg: 6.5,
      rubber_wear: 0.0,
      flipper_power: 1.0,
      wax_level: 0.5,
      shaker_perturbation: true,
      glass_enabled: true,
    };

    this._initTabsAndDrawer();
    this._initPlayTab();
    this._initTrainingTab();
    this._initWorkshopTab();
    this._initTuningAndCameraTab();
    this._initReplayTab();
    this._initServiceTab();
    this.renderKeymapList();
    this.renderWorkshopDrills(null);
  }

  _initTabsAndDrawer() {
    const drawer = document.getElementById('workbench-drawer');
    const toggleBtn = document.getElementById('toggle-drawer-btn');
    toggleBtn.addEventListener('click', () => {
      const collapsed = drawer.classList.toggle('collapsed');
      toggleBtn.textContent = collapsed ? '◂ Workbench' : 'Workbench ▸';
      toggleBtn.setAttribute('aria-expanded', String(!collapsed));
      setTimeout(() => window.dispatchEvent(new Event('resize')), 220);
    });

    const tabBtns = document.querySelectorAll('.tab-btn');
    const panes = document.querySelectorAll('.tab-pane');
    tabBtns.forEach((btn) => {
      btn.addEventListener('click', () => {
        const target = btn.dataset.tab;
        tabBtns.forEach((b) => b.classList.toggle('active', b === btn));
        panes.forEach((p) => p.classList.toggle('active', p.dataset.pane === target));
      });
    });
  }

  _initPlayTab() {
    const tableSelect = document.getElementById('table-select');
    const playersSelect = document.getElementById('players-select');
    const presetSelect = document.getElementById('preset-select');

    tableSelect.addEventListener('change', () => {
      this.onRequestLoadTable?.(tableSelect.value);
    });

    const hintBar = document.getElementById('controls-hint-bar');
    const hintDismiss = document.getElementById('controls-hint-dismiss');
    if (hintBar && hintDismiss) {
      hintDismiss.addEventListener('click', () => {
        hintBar.classList.add('hidden');
      });
    }

    document.getElementById('btn-start-game').addEventListener('click', () => {
      this.audio.ensureUnlocked();
      this.bridge.startGame(Number(playersSelect.value), presetSelect.value === 'tournament');
    });

    document.getElementById('btn-extra-ball').addEventListener('click', () => {
      this.audio.ensureUnlocked();
      this.bridge.pushInput('ExtraBall');
    });

    const bindMomentary = (id, onDown, onUp) => {
      const el = document.getElementById(id);
      el.addEventListener('pointerdown', (e) => {
        e.preventDefault();
        this.audio.ensureUnlocked();
        el.classList.add('pressed');
        onDown();
      });
      const release = () => {
        if (!el.classList.contains('pressed')) return;
        el.classList.remove('pressed');
        onUp();
      };
      el.addEventListener('pointerup', release);
      el.addEventListener('pointercancel', release);
      el.addEventListener('pointerleave', release);
    };

    bindMomentary(
      'btn-left-flipper',
      () => this.bridge.pushInput({ LeftFlipper: true }),
      () => this.bridge.pushInput({ LeftFlipper: false })
    );
    bindMomentary(
      'btn-right-flipper',
      () => this.bridge.pushInput({ RightFlipper: true }),
      () => this.bridge.pushInput({ RightFlipper: false })
    );
    bindMomentary(
      'btn-action',
      () => {
        this.bridge.pushInput({ ActionButton: true });
        if (this.bridge.lastSnapshot?.lcd?.video_mode?.active) {
          this.bridge.pushInput({ VideoFire: true });
          this.lcdDisplay.triggerVideoFireVisual();
        }
      },
      () => {
        this.bridge.pushInput({ ActionButton: false });
        if (this.bridge.lastSnapshot?.lcd?.video_mode?.active) {
          this.bridge.pushInput({ VideoFire: false });
        }
      }
    );
    bindMomentary(
      'btn-plunge',
      () => {
        this.input.plungerHeld = true;
      },
      () => {
        this.input.plungerHeld = false;
        this.input.plungerPull = 0;
        this.bridge.pushInput('PlungerRelease');
      }
    );

    document.getElementById('btn-nudge-left').addEventListener('click', () => {
      this.audio.ensureUnlocked();
      this.bridge.pushInput({ Nudge: { fx: -this.input.nudgeStrength, fy: 0.3 } });
    });
    document.getElementById('btn-nudge-right').addEventListener('click', () => {
      this.audio.ensureUnlocked();
      this.bridge.pushInput({ Nudge: { fx: this.input.nudgeStrength, fy: 0.3 } });
    });
    document.getElementById('btn-nudge-fwd').addEventListener('click', () => {
      this.audio.ensureUnlocked();
      this.bridge.pushInput({ Nudge: { fx: 0, fy: this.input.nudgeStrength } });
    });

    const nudgeSlider = document.getElementById('nudge-strength-slider');
    const nudgeVal = document.getElementById('nudge-strength-val');
    nudgeSlider.addEventListener('input', () => {
      this.input.nudgeStrength = Number(nudgeSlider.value);
      nudgeVal.textContent = this.input.nudgeStrength.toFixed(2);
    });

    const dzSlider = document.getElementById('gamepad-deadzone-slider');
    const dzVal = document.getElementById('gamepad-deadzone-val');
    dzSlider.addEventListener('input', () => {
      this.input.gamepadDeadzone = Number(dzSlider.value);
      dzVal.textContent = this.input.gamepadDeadzone.toFixed(2);
    });

    const rumbleChk = document.getElementById('gamepad-rumble-chk');
    rumbleChk.addEventListener('change', () => {
      this.input.rumbleEnabled = rumbleChk.checked;
    });

    document.getElementById('btn-reset-keys').addEventListener('click', () => {
      this.input.resetKeymap();
      this.renderKeymapList();
    });
  }

  renderKeymapList() {
    const list = document.getElementById('keymap-list');
    list.innerHTML = '';
    for (const [action, label] of Object.entries(KEYMAP_LABELS)) {
      const row = document.createElement('div');
      row.className = 'keymap-row';
      const isListening = this.input.listeningAction === action;
      const code = this.input.keymap[action] || 'Unbound';
      row.innerHTML = `
        <span class="keymap-action">${label}</span>
        <button type="button" class="key-cap-btn ${isListening ? 'listening' : ''}">
          ${isListening ? 'PRESS KEY...' : code}
        </button>
      `;
      row.querySelector('button').addEventListener('click', () => {
        this.input.listeningAction = action;
        this.renderKeymapList();
      });
      list.appendChild(row);
    }
  }

  _initTrainingTab() {
    const placeBtn = document.getElementById('btn-click-place');
    const banner = document.getElementById('placement-mode-banner');
    const canvas = document.getElementById('playfield-canvas');

    const setPlaceMode = (on) => {
      this.clickPlaceMode = on;
      placeBtn.classList.toggle('active', on);
      banner.classList.toggle('hidden', !on);
      canvas.style.cursor = on ? 'crosshair' : '';
      if (this.cameraRig.preset === 'orbit') {
        this.cameraRig.orbitControls.enabled = !on;
      }
    };

    placeBtn.addEventListener('click', () => setPlaceMode(!this.clickPlaceMode));

    const toNdc = (ev) => {
      const rect = canvas.getBoundingClientRect();
      return [
        ((ev.clientX - rect.left) / rect.width) * 2 - 1,
        -((ev.clientY - rect.top) / rect.height) * 2 + 1,
      ];
    };

    canvas.addEventListener('pointerdown', (ev) => {
      if (!this.clickPlaceMode || ev.button !== 0) return;
      const [nx, ny] = toNdc(ev);
      const hit = this.cameraRig.raycastPlayfield(nx, ny, 0.0135);
      if (hit) {
        this.placeDragStart = hit;
        document.getElementById('place-x').value = hit.x.toFixed(4);
        document.getElementById('place-y').value = hit.y.toFixed(4);
        document.getElementById('place-z').value = hit.z.toFixed(4);
      }
    });

    canvas.addEventListener('pointerup', (ev) => {
      if (!this.clickPlaceMode || !this.placeDragStart) return;
      const [nx, ny] = toNdc(ev);
      const hitEnd = this.cameraRig.raycastPlayfield(nx, ny, 0.0135) || this.placeDragStart;
      const vx = (hitEnd.x - this.placeDragStart.x) * 6.5;
      const vy = (hitEnd.y - this.placeDragStart.y) * 6.5;
      document.getElementById('place-vx').value = vx.toFixed(3);
      document.getElementById('place-vy').value = vy.toFixed(3);
      document.getElementById('place-vz').value = '0.0';

      this._applyPlaceBall(this.placeDragStart, { x: vx, y: vy, z: 0 });
      this.placeDragStart = null;
      setPlaceMode(false);
    });

    document.getElementById('btn-place-manual').addEventListener('click', () => {
      const pos = {
        x: Number(document.getElementById('place-x').value) || 0.25,
        y: Number(document.getElementById('place-y').value) || 0.45,
        z: Number(document.getElementById('place-z').value) || 0.0135,
      };
      const vel = {
        x: Number(document.getElementById('place-vx').value) || 0,
        y: Number(document.getElementById('place-vy').value) || 0,
        z: Number(document.getElementById('place-vz').value) || 0,
      };
      this._applyPlaceBall(pos, vel);
    });

    document.getElementById('btn-reset-ball').addEventListener('click', () => {
      this.bridge.sendCommand({ type: 'ResetBall' });
    });

    const loopBtn = document.getElementById('btn-loop-shot');
    loopBtn.addEventListener('click', () => {
      this.loopLastShot = !this.loopLastShot;
      loopBtn.textContent = `Loop Last Shot: ${this.loopLastShot ? 'ON' : 'OFF'}`;
      loopBtn.classList.toggle('active', this.loopLastShot);
      if (this.loopLastShot) {
        this._applyPlaceBall(this.lastShotSpec.pos, this.lastShotSpec.vel);
      }
    });

    const slowmoSlider = document.getElementById('slowmo-slider');
    const slowmoVal = document.getElementById('slowmo-val');
    slowmoSlider.addEventListener('input', () => {
      const scale = Number(slowmoSlider.value);
      slowmoVal.textContent = `${scale.toFixed(2)}x`;
      this.bridge.sendCommand({ type: 'SetSlowMo', scale });
    });

    const pauseBtn = document.getElementById('btn-pause-sim');
    const hudPauseBtn = document.getElementById('hud-pause-btn');
    const togglePause = () => {
      const nextPaused = !this.bridge.paused;
      this.bridge.sendCommand({ type: 'SetPaused', paused: nextPaused });
      pauseBtn.textContent = nextPaused ? 'Resume' : 'Pause';
      pauseBtn.classList.toggle('active', nextPaused);
      hudPauseBtn.classList.toggle('active', nextPaused);
    };
    pauseBtn.addEventListener('click', togglePause);
    hudPauseBtn.addEventListener('click', togglePause);
    this.togglePause = togglePause;

    document.getElementById('btn-step-1ms').addEventListener('click', () => {
      if (!this.bridge.paused) togglePause();
      this.bridge.stepSingleSteps(10); // 10 * 100µs = 1 ms
    });
    document.getElementById('btn-step-16ms').addEventListener('click', () => {
      if (!this.bridge.paused) togglePause();
      this.bridge.stepSingleSteps(160); // 160 * 100µs = 16 ms
    });

    document.getElementById('btn-launch-mode').addEventListener('click', () => {
      const modeId = document.getElementById('mode-select').value;
      if (!modeId) return;
      this.bridge.sendCommand({ type: 'StartMode', mode_id: modeId });
    });
  }

  _applyPlaceBall(pos, vel) {
    this.lastShotSpec = { pos: { ...pos }, vel: { ...vel }, omega: { x: 0, y: 0, z: 0 } };
    this.wasBallInPlay = true;
    this.lastAutoLoopAt = performance.now();
    this.bridge.sendCommand({
      type: 'PlaceBall',
      ball_index: 0,
      pos: this.lastShotSpec.pos,
      vel: this.lastShotSpec.vel,
      omega: this.lastShotSpec.omega,
    });
  }

  _initWorkshopTab() {
    document.getElementById('btn-setup-drill').addEventListener('click', () => {
      if (!this.selectedDrillId) return;
      this.audio.ensureUnlocked();
      this.bridge.sendCommand({ type: 'StartWorkshopDrill', drill_id: this.selectedDrillId });
    });
  }

  renderWorkshopDrills(table) {
    const container = document.getElementById('workshop-drill-list');
    container.innerHTML = '';

    const tableDrills = table?.rules?.workshop_drills || [];
    const byTech = new Map();
    for (const d of tableDrills) {
      byTech.set(d.technique, d);
    }

    const drills = CANONICAL_DRILLS.map((canon) => {
      const matched = byTech.get(canon.technique) || tableDrills.find((d) => d.id === canon.id);
      return {
        id: matched?.id || canon.id,
        technique: canon.technique,
        name: matched?.name || canon.name,
        description: matched?.description || canon.description,
      };
    });

    if (!drills.some((d) => d.id === this.selectedDrillId)) {
      this.selectedDrillId = drills[0].id;
    }

    for (const d of drills) {
      const card = document.createElement('button');
      card.type = 'button';
      card.className = `drill-card ${d.id === this.selectedDrillId ? 'selected' : ''}`;
      card.innerHTML = `
        <div class="drill-card-top">
          <span>${d.name}</span>
          <span class="drill-tech">${d.technique}</span>
        </div>
        <div class="drill-desc">${d.description}</div>
      `;
      card.addEventListener('click', () => {
        this.selectedDrillId = d.id;
        this.renderWorkshopDrills(table);
      });
      container.appendChild(card);
    }
  }

  _initTuningAndCameraTab() {
    const pushTuning = () => {
      this.bridge.sendCommand({ type: 'UpdateTuning', tuning: { ...this.tuning } });
    };

    const bindSlider = (id, valId, fmt, setter) => {
      const slider = document.getElementById(id);
      const valEl = document.getElementById(valId);
      slider.addEventListener('input', () => {
        const v = Number(slider.value);
        valEl.textContent = fmt(v);
        setter(v);
        pushTuning();
      });
    };

    bindSlider('tune-slope', 'tune-slope-val', (v) => `${v.toFixed(1)}°`, (v) => (this.tuning.slope_deg = v));
    bindSlider('tune-wear', 'tune-wear-val', (v) => `${Math.round(v * 100)}%`, (v) => (this.tuning.rubber_wear = v));
    bindSlider('tune-flip-power', 'tune-flip-power-val', (v) => `${Math.round(v * 100)}%`, (v) => (this.tuning.flipper_power = v));
    bindSlider('tune-wax', 'tune-wax-val', (v) => `${Math.round(v * 100)}%`, (v) => (this.tuning.wax_level = v));

    const shakerChk = document.getElementById('tune-shaker');
    shakerChk.addEventListener('change', () => {
      this.tuning.shaker_perturbation = shakerChk.checked;
      pushTuning();
    });

    const glassPhysChk = document.getElementById('tune-glass-phys');
    glassPhysChk.addEventListener('change', () => {
      this.tuning.glass_enabled = glassPhysChk.checked;
      pushTuning();
    });

    // Camera Presets (both drawer & bottom HUD)
    const setCameraPreset = (preset) => {
      this.cameraRig.applyPreset(preset);
      document.querySelectorAll('[data-cam-btn]').forEach((b) => {
        b.classList.toggle('active', b.dataset.camBtn === preset);
      });
      document.querySelectorAll('.hud-btn[data-preset]').forEach((b) => {
        b.classList.toggle('active', b.dataset.preset === preset);
      });
    };

    document.querySelectorAll('[data-cam-btn]').forEach((b) => {
      b.addEventListener('click', () => setCameraPreset(b.dataset.camBtn));
    });
    document.querySelectorAll('.hud-btn[data-preset]').forEach((b) => {
      b.addEventListener('click', () => setCameraPreset(b.dataset.preset));
    });
    setCameraPreset('standing');

    const fovSlider = document.getElementById('cam-fov');
    const fovVal = document.getElementById('cam-fov-val');
    fovSlider.addEventListener('input', () => {
      const v = Number(fovSlider.value);
      fovVal.textContent = `${v}°`;
      this.cameraRig.setFov(v);
    });

    const eyeSlider = document.getElementById('cam-eye-height');
    const eyeVal = document.getElementById('cam-eye-height-val');
    eyeSlider.addEventListener('input', () => {
      const v = Number(eyeSlider.value);
      eyeVal.textContent = `${v.toFixed(2)} m`;
      this.cameraRig.setEyeHeight(v);
    });

    const pitchSlider = document.getElementById('cam-pitch');
    const pitchVal = document.getElementById('cam-pitch-val');
    pitchSlider.addEventListener('input', () => {
      const v = Number(pitchSlider.value);
      pitchVal.textContent = `${v.toFixed(1)}°`;
      this.cameraRig.setPitchOffset(v);
    });

    const renderStyleSel = document.getElementById('render-style-select');
    if (renderStyleSel) {
      renderStyleSel.addEventListener('change', () => {
        this.renderer3d.setRenderStyle(renderStyleSel.value);
      });
    }

    const glassReflChk = document.getElementById('render-glass-reflections');
    glassReflChk.addEventListener('change', () => {
      this.renderer3d.setGlassReflections(glassReflChk.checked);
    });

    const blurChk = document.getElementById('render-motion-blur');
    blurChk.addEventListener('change', () => {
      this.renderer3d.setMotionBlur(blurChk.checked);
    });

    const dbgChk = document.getElementById('render-debug-overlay');
    const hudDbgBtn = document.getElementById('hud-debug-btn');
    const toggleDebug = (forceVal = null) => {
      const next = forceVal !== null ? forceVal : !this.debugOverlay.enabled;
      this.debugOverlay.setEnabled(next);
      dbgChk.checked = next;
      hudDbgBtn.classList.toggle('active', next);
    };
    dbgChk.addEventListener('change', () => toggleDebug(dbgChk.checked));
    hudDbgBtn.addEventListener('click', () => toggleDebug());
    this.toggleDebug = toggleDebug;

    // Audio bus sliders
    const bindAudio = (id, valId, key) => {
      const s = document.getElementById(id);
      const vEl = document.getElementById(valId);
      s.addEventListener('input', () => {
        const v = Number(s.value);
        vEl.textContent = `${Math.round(v * 100)}%`;
        this.audio.setBusVolumes({ [key]: v });
      });
    };
    bindAudio('audio-mech', 'audio-mech-val', 'mechanical');
    bindAudio('audio-music', 'audio-music-val', 'music');
    bindAudio('audio-voice', 'audio-voice-val', 'voice');
  }

  _initReplayTab() {
    const statusEl = document.getElementById('replay-io-status');

    document.getElementById('btn-replay-start').addEventListener('click', () => {
      this.bridge.sendCommand({ type: 'StartReplay' });
      statusEl.textContent = 'Replay playback started.';
    });

    document.getElementById('btn-replay-stop').addEventListener('click', () => {
      this.bridge.sendCommand({ type: 'StopReplay' });
      statusEl.textContent = 'Replay playback stopped.';
    });

    document.getElementById('btn-replay-export').addEventListener('click', () => {
      const out = this.bridge.sendCommand({ type: 'ExportReplay' });
      const jsonStr = typeof out === 'string' ? out : JSON.stringify(out, null, 2);
      const blob = new Blob([jsonStr], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `pinball-replay-${this.bridge.currentTableId || 'table'}.json`;
      a.click();
      URL.revokeObjectURL(url);
      statusEl.textContent = `Exported replay JSON (${jsonStr.length} bytes).`;
    });

    const importInput = document.getElementById('replay-import-input');
    importInput.addEventListener('change', async () => {
      const file = importInput.files?.[0];
      if (!file) return;
      const text = await file.text();
      this.bridge.sendCommand({ type: 'ImportReplay', replay_json: text });
      this.bridge.sendCommand({ type: 'StartReplay' });
      statusEl.textContent = `Imported and started replay from ${file.name}.`;
      importInput.value = '';
    });
  }

  _initServiceTab() {
    document.getElementById('btn-service-key').addEventListener('click', () => {
      this.bridge.pushInput('ServiceKey');
    });
    document.getElementById('btn-service-drain').addEventListener('click', () => {
      this.bridge.sendCommand({ type: 'DrainBall', ball_index: 0 });
    });
    document.getElementById('btn-service-reset').addEventListener('click', () => {
      this.bridge.sendCommand({ type: 'ResetBall' });
    });
  }

  bindTable(table) {
    this.renderWorkshopDrills(table);
    this.serviceMatrix.bindTable(table);

    // Populate mode launcher dropdown
    const modeSelect = document.getElementById('mode-select');
    modeSelect.innerHTML = '';
    const modes = table?.rules?.modes || [];
    if (!modes.length) {
      modeSelect.innerHTML = '<option value="">No modes in table</option>';
    } else {
      for (const m of modes) {
        const opt = document.createElement('option');
        opt.value = m.id;
        opt.textContent = m.name ? `${m.name} (${m.id})` : m.id;
        modeSelect.appendChild(opt);
      }
    }

    // Update tuning slope default from table dimensions
    if (table?.dimensions?.slope_deg) {
      this.tuning.slope_deg = table.dimensions.slope_deg;
      const slopeSlider = document.getElementById('tune-slope');
      slopeSlider.value = String(this.tuning.slope_deg);
      document.getElementById('tune-slope-val').textContent = `${this.tuning.slope_deg.toFixed(1)}°`;
    }
  }

  updateFromSnapshot(snap) {
    if (!snap) return;

    // 1. Workshop drill progress (UX-9)
    const ws = snap.workshop;
    if (ws) {
      document.getElementById('ws-drill-id').textContent = ws.drill_id || '—';
      const st = String(ws.status || 'Ready').toUpperCase();
      const stEl = document.getElementById('ws-status');
      stEl.textContent = st;
      stEl.className = `status-pill mono ${st.toLowerCase()}`;
      document.getElementById('ws-counts').textContent = `${ws.attempts || 0} / ${ws.successes || 0}`;
      document.getElementById('ws-rate').textContent = `${((ws.success_rate || 0) * 100).toFixed(1)}%`;
      document.getElementById('ws-message').textContent = ws.message || '';
    }

    // 2. Replay status (UX-11)
    const rs = snap.replay_state || { state: 'Idle' };
    const rsBadge = document.getElementById('replay-state-badge');
    const rsDetail = document.getElementById('replay-detail-text');
    rsBadge.textContent = String(rs.state || 'Idle').toUpperCase();
    if (rs.state === 'Recording') {
      rsDetail.textContent = `${rs.event_count || 0} inputs`;
    } else if (rs.state === 'Playing') {
      rsDetail.textContent = `Tick ${rs.current_tick || 0} / ${rs.total_ticks || 0}`;
    } else {
      rsDetail.textContent = 'Ready';
    }
    const hashHex =
      typeof snap.state_hash === 'number' || typeof snap.state_hash === 'bigint'
        ? `0x${BigInt(snap.state_hash).toString(16)}`
        : String(snap.state_hash ?? '0x0');
    document.getElementById('replay-hash-text').textContent = hashHex;

    // 3. Loop Last Shot auto-respawn when ball drains (UX-8)
    if (this.loopLastShot) {
      const ball0 = snap.balls?.[0];
      const inPlayNow = Boolean(ball0 && ball0.in_play && ball0.pos?.y > 0.05);
      const now = performance.now();
      if (this.wasBallInPlay && !inPlayNow && now - this.lastAutoLoopAt > 450) {
        this._applyPlaceBall(this.lastShotSpec.pos, this.lastShotSpec.vel);
      } else {
        this.wasBallInPlay = inPlayNow;
      }
    }

    // 4. Live Service Matrix & Fault Alerts (UX-13)
    this.serviceMatrix.updateFromSnapshot(snap);
  }
}
