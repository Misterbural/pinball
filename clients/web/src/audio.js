import { readVec3 } from './renderer3d.js';

/**
 * Procedural WebAudio Pinball Synthesizer (AU-1 .. AU-4).
 * - Continuous spatialized ball rolling modulated by speed & SurfaceKind
 * - Impulse-scaled impact synthesis (Wood, Rubber, Metal, Plastic, Wireform, Glass)
 * - Solenoid coil thumps & leaf-switch ticks
 * - Separate Mechanical / Music / Voice mixing buses
 */
export class PinballAudio {
  constructor() {
    this.ctx = null;
    this.compressor = null;
    this.masterGain = null;
    this.buses = {
      Mechanical: null,
      Music: null,
      Voice: null,
      Sfx: null,
    };
    this.volumes = {
      mechanical: 0.85,
      music: 0.65,
      voice: 0.85,
    };
    this.muted = false;
    this.tableWidth = 0.51435;

    // Continuous rolling nodes
    this.rollSource = null;
    this.rollFilter = null;
    this.rollGain = null;
    this.rollPanner = null;
    this.noiseBuffer = null;
    this.lastRollEventAt = 0;
    this.activeMusicCues = new Map();
  }

  setTableWidth(width) {
    this.tableWidth = width || 0.51435;
  }

  isRunning() {
    return Boolean(this.ctx && this.ctx.state === 'running');
  }

  async ensureUnlocked() {
    if (!this.ctx) {
      const AudioCtx = window.AudioContext || window.webkitAudioContext;
      if (!AudioCtx) return false;
      this.ctx = new AudioCtx();
      this._buildGraph();
    }
    if (this.ctx.state === 'suspended') {
      try {
        await this.ctx.resume();
      } catch {
        return false;
      }
    }
    return this.ctx.state === 'running';
  }

  _buildGraph() {
    const ctx = this.ctx;
    this.compressor = ctx.createDynamicsCompressor();
    this.compressor.threshold.value = -14;
    this.compressor.knee.value = 12;
    this.compressor.ratio.value = 4;
    this.compressor.attack.value = 0.002;
    this.compressor.release.value = 0.12;

    this.masterGain = ctx.createGain();
    this.masterGain.gain.value = this.muted ? 0 : 1.0;

    this.compressor.connect(this.masterGain);
    this.masterGain.connect(ctx.destination);

    this.buses.Mechanical = ctx.createGain();
    this.buses.Mechanical.gain.value = this.volumes.mechanical;
    this.buses.Mechanical.connect(this.compressor);

    this.buses.Sfx = this.buses.Mechanical;

    this.buses.Music = ctx.createGain();
    this.buses.Music.gain.value = this.volumes.music;
    this.buses.Music.connect(this.compressor);

    this.buses.Voice = ctx.createGain();
    this.buses.Voice.gain.value = this.volumes.voice;
    this.buses.Voice.connect(this.compressor);

    // Pre-generate 2-second noise buffer for rolling & transients
    const sampleRate = ctx.sampleRate;
    const len = sampleRate * 2;
    this.noiseBuffer = ctx.createBuffer(1, len, sampleRate);
    const data = this.noiseBuffer.getChannelData(0);
    let b0 = 0;
    let b1 = 0;
    let b2 = 0;
    for (let i = 0; i < len; i++) {
      const white = Math.random() * 2 - 1;
      b0 = 0.99765 * b0 + white * 0.099046;
      b1 = 0.96300 * b1 + white * 0.2965164;
      b2 = 0.57000 * b2 + white * 1.0526913;
      data[i] = Math.max(-1, Math.min(1, (b0 + b1 + b2 + white * 0.1848) * 0.16));
    }

    // Continuous ball rolling oscillator/filter chain
    this.rollFilter = ctx.createBiquadFilter();
    this.rollFilter.type = 'bandpass';
    this.rollFilter.frequency.value = 260;
    this.rollFilter.Q.value = 1.6;

    this.rollGain = ctx.createGain();
    this.rollGain.gain.value = 0.0;

    this.rollPanner = ctx.createStereoPanner();
    this.rollPanner.pan.value = 0;

    this.rollSource = ctx.createBufferSource();
    this.rollSource.buffer = this.noiseBuffer;
    this.rollSource.loop = true;
    this.rollSource.connect(this.rollFilter);
    this.rollFilter.connect(this.rollGain);
    this.rollGain.connect(this.rollPanner);
    this.rollPanner.connect(this.buses.Mechanical);
    this.rollSource.start();
  }

  setMuted(muted) {
    this.muted = Boolean(muted);
    if (this.masterGain && this.ctx) {
      this.masterGain.gain.setTargetAtTime(this.muted ? 0 : 1, this.ctx.currentTime, 0.02);
    }
  }

  setBusVolumes({ mechanical, music, voice }) {
    if (mechanical !== undefined) {
      this.volumes.mechanical = Math.max(0, Math.min(1, mechanical));
      if (this.buses.Mechanical && this.ctx) {
        this.buses.Mechanical.gain.setTargetAtTime(
          this.volumes.mechanical,
          this.ctx.currentTime,
          0.02
        );
      }
    }
    if (music !== undefined) {
      this.volumes.music = Math.max(0, Math.min(1, music));
      if (this.buses.Music && this.ctx) {
        this.buses.Music.gain.setTargetAtTime(this.volumes.music, this.ctx.currentTime, 0.02);
      }
    }
    if (voice !== undefined) {
      this.volumes.voice = Math.max(0, Math.min(1, voice));
      if (this.buses.Voice && this.ctx) {
        this.buses.Voice.gain.setTargetAtTime(this.volumes.voice, this.ctx.currentTime, 0.02);
      }
    }
  }

  _panForPos(pos) {
    const p = readVec3(pos);
    const norm = (p.x / this.tableWidth) * 2 - 1;
    return Math.max(-0.85, Math.min(0.85, norm));
  }

  processSnapshot(snap) {
    if (!this.isRunning() || !snap) return;

    const nowMs = performance.now();
    let bestRoll = null;
    let transients = 0;

    for (const ev of snap.audio_events || []) {
      if (ev.kind === 'Roll') {
        if (!bestRoll || (ev.speed || 0) > (bestRoll.speed || 0)) {
          bestRoll = ev;
        }
        continue;
      }

      if (transients >= 10) continue;
      transients++;

      if (ev.kind === 'Impact') {
        this._playImpact(ev);
      } else if (ev.kind === 'Coil' || ev.kind === 'Mechanism') {
        this._playCoilOrMechanism(ev);
      } else if (ev.kind === 'Switch') {
        this._playSwitchTick(ev);
      } else if (ev.kind === 'Cue') {
        this._playCue(ev);
      } else if (ev.kind === 'StopCue') {
        this._stopCue(ev.cue_id);
      }
    }

    if (bestRoll) {
      this.lastRollEventAt = nowMs;
      this._updateRoll(bestRoll.speed || 0, bestRoll.surface || 'Wood', bestRoll.pos);
    } else if (snap.balls?.length) {
      // Fallback continuous roll from primary active playfield ball if explicit Roll events absent
      let fastest = null;
      let maxSpeed = 0;
      for (const b of snap.balls) {
        const p = readVec3(b.pos);
        const v = readVec3(b.vel);
        const spd = Math.hypot(v.x, v.y, v.z);
        if (p.z < 0.03 && spd > maxSpeed) {
          maxSpeed = spd;
          fastest = b;
        }
      }
      if (fastest && maxSpeed > 0.12 && nowMs - this.lastRollEventAt > 60) {
        this._updateRoll(maxSpeed, 'Wood', fastest.pos);
      } else if (nowMs - this.lastRollEventAt > 60) {
        this._updateRoll(0, 'Wood', { x: this.tableWidth * 0.5, y: 0, z: 0 });
      }
    } else {
      this._updateRoll(0, 'Wood', { x: this.tableWidth * 0.5, y: 0, z: 0 });
    }
  }

  _updateRoll(speed, surface, pos) {
    const ctx = this.ctx;
    const t = ctx.currentTime;
    const clampedSpeed = Math.max(0, Math.min(8.0, speed));

    if (clampedSpeed < 0.08) {
      this.rollGain.gain.setTargetAtTime(0.0, t, 0.035);
      return;
    }

    let baseFreq = 190;
    let speedMult = 65;
    let q = 1.5;
    let gainScale = 0.085;

    if (surface === 'Plastic') {
      baseFreq = 500;
      speedMult = 135;
      q = 2.6;
      gainScale = 0.105;
    } else if (surface === 'Metal') {
      baseFreq = 860;
      speedMult = 200;
      q = 3.4;
      gainScale = 0.115;
    } else if (surface === 'Wireform') {
      baseFreq = 1600;
      speedMult = 300;
      q = 6.2;
      gainScale = 0.125;
    } else if (surface === 'Rubber') {
      baseFreq = 140;
      speedMult = 35;
      q = 1.0;
      gainScale = 0.04;
    } else if (surface === 'Glass') {
      baseFreq = 1150;
      speedMult = 180;
      q = 4.0;
      gainScale = 0.06;
    }

    const level = Math.min(0.24, (clampedSpeed / 4.5) * gainScale);
    this.rollFilter.frequency.setTargetAtTime(baseFreq + clampedSpeed * speedMult, t, 0.03);
    this.rollFilter.Q.setTargetAtTime(q, t, 0.04);
    this.rollGain.gain.setTargetAtTime(level, t, 0.03);
    this.rollPanner.pan.setTargetAtTime(this._panForPos(pos), t, 0.03);
  }

  _playImpact(ev) {
    const ctx = this.ctx;
    const t = ctx.currentTime;
    const amp = Math.max(0.04, Math.min(0.65, (ev.impulse || 0.08) * 1.6));
    const surface = ev.surface || 'Wood';

    const panner = ctx.createStereoPanner();
    panner.pan.value = this._panForPos(ev.pos);
    panner.connect(this.buses.Mechanical);

    const osc = ctx.createOscillator();
    const g = ctx.createGain();

    if (surface === 'Metal' || surface === 'Wireform') {
      osc.type = 'triangle';
      const base = surface === 'Wireform' ? 1950 : 1220;
      osc.frequency.setValueAtTime(base + Math.random() * 240, t);
      osc.frequency.exponentialRampToValueAtTime(base * 0.72, t + 0.07);
      g.gain.setValueAtTime(amp * 0.45, t);
      g.gain.exponentialRampToValueAtTime(0.001, t + 0.085);
      osc.connect(g).connect(panner);
      osc.start(t);
      osc.stop(t + 0.09);
    } else if (surface === 'Rubber') {
      osc.type = 'sine';
      osc.frequency.setValueAtTime(145 + amp * 90, t);
      osc.frequency.exponentialRampToValueAtTime(52, t + 0.055);
      g.gain.setValueAtTime(amp * 0.7, t);
      g.gain.exponentialRampToValueAtTime(0.001, t + 0.06);
      osc.connect(g).connect(panner);
      osc.start(t);
      osc.stop(t + 0.065);
    } else {
      // Wood, Plastic, Glass
      osc.type = 'sine';
      const freq = surface === 'Plastic' ? 540 : surface === 'Glass' ? 1600 : 250;
      osc.frequency.setValueAtTime(freq, t);
      osc.frequency.exponentialRampToValueAtTime(freq * 0.45, t + 0.045);
      g.gain.setValueAtTime(amp * 0.55, t);
      g.gain.exponentialRampToValueAtTime(0.001, t + 0.05);
      osc.connect(g).connect(panner);
      osc.start(t);
      osc.stop(t + 0.055);
    }
  }

  _playCoilOrMechanism(ev) {
    const ctx = this.ctx;
    const t = ctx.currentTime;
    const panner = ctx.createStereoPanner();
    panner.pan.value = this._panForPos(ev.pos);
    panner.connect(this.buses.Mechanical);

    // Solenoid low body punch
    const thud = ctx.createOscillator();
    const thudGain = ctx.createGain();
    thud.type = 'sine';
    thud.frequency.setValueAtTime(125, t);
    thud.frequency.exponentialRampToValueAtTime(46, t + 0.045);
    thudGain.gain.setValueAtTime(0.32, t);
    thudGain.gain.exponentialRampToValueAtTime(0.001, t + 0.055);
    thud.connect(thudGain).connect(panner);
    thud.start(t);
    thud.stop(t + 0.06);

    // Solenoid metallic click transient
    const noise = ctx.createBufferSource();
    noise.buffer = this.noiseBuffer;
    const filt = ctx.createBiquadFilter();
    filt.type = 'bandpass';
    filt.frequency.value = 1750;
    filt.Q.value = 2.0;
    const ng = ctx.createGain();
    ng.gain.setValueAtTime(0.24, t);
    ng.gain.exponentialRampToValueAtTime(0.001, t + 0.018);
    noise.connect(filt).connect(ng).connect(panner);
    noise.start(t);
    noise.stop(t + 0.02);
  }

  _playSwitchTick(ev) {
    const ctx = this.ctx;
    const t = ctx.currentTime;
    const osc = ctx.createOscillator();
    const g = ctx.createGain();
    osc.type = 'square';
    osc.frequency.setValueAtTime(3400, t);
    g.gain.setValueAtTime(0.045, t);
    g.gain.exponentialRampToValueAtTime(0.0005, t + 0.009);
    osc.connect(g).connect(this.buses.Mechanical);
    osc.start(t);
    osc.stop(t + 0.012);
  }

  _playCue(ev) {
    const ctx = this.ctx;
    const t = ctx.currentTime;
    const channel = ev.channel || 'Sfx';
    const bus = this.buses[channel] || this.buses.Mechanical;

    // Synthesize clean harmonic callout / music chime per cue hash (zero copyrighted files)
    const idStr = ev.cue_id || 'cue';
    let hash = 0;
    for (let i = 0; i < idStr.length; i++) {
      hash = (hash * 31 + idStr.charCodeAt(i)) >>> 0;
    }
    const scaleNotes = [261.63, 293.66, 329.63, 392.0, 440.0, 523.25, 587.33, 659.25];
    const root = scaleNotes[hash % scaleNotes.length];

    const notes = channel === 'Voice' ? [root, root * 1.25, root * 1.5] : [root, root * 1.5];
    notes.forEach((freq, idx) => {
      const osc = ctx.createOscillator();
      const g = ctx.createGain();
      osc.type = channel === 'Music' ? 'sawtooth' : 'triangle';
      const start = t + idx * 0.055;
      osc.frequency.setValueAtTime(freq, start);
      g.gain.setValueAtTime(0.09, start);
      g.gain.exponentialRampToValueAtTime(0.0008, start + 0.22);
      osc.connect(g).connect(bus);
      osc.start(start);
      osc.stop(start + 0.24);
    });
  }

  _stopCue(cueId) {
    if (!cueId) return;
    const handle = this.activeMusicCues.get(cueId);
    if (handle) {
      try {
        handle.stop?.();
      } catch {
        // ignore already stopped
      }
      this.activeMusicCues.delete(cueId);
    }
  }
}
