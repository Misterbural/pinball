/**
 * Dedicated Canvas2D Backbox LCD Display & Multi-Screen BroadcastChannel Sync (RD-7, RD-8, UX-5).
 */

export const LCD_CHANNEL_NAME = 'pinball_lcd_channel';

export class LcdDisplay {
  constructor(canvas) {
    this.canvas = canvas;
    this.ctx = canvas.getContext('2d');
    this.lastBannerKey = '';
    this.bannerStartMs = 0;
    this.fireFlashUntilMs = 0;
    this.lastState = null;
  }

  triggerVideoFireVisual() {
    this.fireFlashUntilMs = performance.now() + 140;
  }

  render(lcd, opts = {}) {
    const ctx = this.ctx;
    if (!ctx) return;

    const W = this.canvas.width;
    const H = this.canvas.height;
    const now = performance.now();

    const tableName = opts.tableName || 'PINBALL 10KHZ';
    const isShowcase = Boolean(opts.isShowcase);
    const cabinet = opts.cabinet || {};
    const state = lcd || {
      game_state: 'Attract',
      current_player: 1,
      num_players: 1,
      current_ball: 1,
      balls_per_game: 3,
      scores: [0],
      active_modes: [],
      banner_title: '',
      banner_subtitle: '',
      ball_save_remaining_s: 0,
      mode_timers: [],
      counters: [],
      video_mode: null,
    };
    this.lastState = state;

    const accent = isShowcase ? '#22d3ee' : '#f59e0b';
    const secondary = isShowcase ? '#fb923c' : '#38bdf8';

    // 1. Deep phosphor cabinet backdrop
    const bg = ctx.createLinearGradient(0, 0, 0, H);
    bg.addColorStop(0, '#05080c');
    bg.addColorStop(1, '#0a0f16');
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, W, H);

    // Subtle LCD horizontal subpixel lines
    ctx.fillStyle = 'rgba(255, 255, 255, 0.018)';
    for (let y = 0; y < H; y += 4) {
      ctx.fillRect(0, y, W, 1);
    }

    // 2. Top Status Strip
    ctx.fillStyle = 'rgba(20, 27, 36, 0.94)';
    ctx.fillRect(0, 0, W, 46);
    ctx.strokeStyle = 'rgba(56, 72, 92, 0.6)';
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(0, 46.5);
    ctx.lineTo(W, 46.5);
    ctx.stroke();

    ctx.font = '700 20px "JetBrains Mono", monospace';
    ctx.textAlign = 'left';
    ctx.textBaseline = 'middle';
    ctx.fillStyle = '#f1f5f9';
    ctx.fillText(tableName.toUpperCase(), 18, 23);

    // Game phase pill
    const phaseLabel = String(state.game_state || 'Attract').toUpperCase();
    ctx.font = '700 16px "JetBrains Mono", monospace';
    const phaseW = ctx.measureText(phaseLabel).width + 26;
    ctx.fillStyle = isShowcase ? 'rgba(34, 211, 238, 0.18)' : 'rgba(245, 158, 11, 0.18)';
    ctx.strokeStyle = accent;
    this._roundRect(ctx, W * 0.5 - phaseW * 0.5, 9, phaseW, 28, 5, true, true);
    ctx.textAlign = 'center';
    ctx.fillStyle = accent;
    ctx.fillText(phaseLabel, W * 0.5, 23);

    // Right status: Ball counter + Ball Save + Tilt warnings
    ctx.textAlign = 'right';
    ctx.fillStyle = '#e2e8f0';
    ctx.font = '700 20px "JetBrains Mono", monospace';
    ctx.fillText(
      `BALL ${state.current_ball || 1} / ${state.balls_per_game || 3}`,
      W - 18,
      23
    );

    if ((state.ball_save_remaining_s || 0) > 0) {
      const blink = Math.floor(now / 180) % 2 === 0;
      ctx.fillStyle = blink ? '#10b981' : '#065f46';
      this._roundRect(ctx, W - 310, 9, 150, 28, 5, true, false);
      ctx.textAlign = 'center';
      ctx.fillStyle = '#ecfdf5';
      ctx.font = '700 15px "JetBrains Mono", monospace';
      ctx.fillText(`SAVE ${state.ball_save_remaining_s.toFixed(1)}s`, W - 235, 23);
    }

    if ((cabinet.tilt_warnings || 0) > 0 && !cabinet.tilted) {
      ctx.fillStyle = 'rgba(245, 158, 11, 0.2)';
      ctx.strokeStyle = '#f59e0b';
      this._roundRect(ctx, 290, 9, 132, 28, 5, true, true);
      ctx.textAlign = 'center';
      ctx.fillStyle = '#fbbf24';
      ctx.font = '700 15px "JetBrains Mono", monospace';
      ctx.fillText(`WARN x${cabinet.tilt_warnings}`, 356, 23);
    }

    // 3. Tilted Full Override
    if (cabinet.tilted) {
      ctx.fillStyle = 'rgba(127, 29, 29, 0.25)';
      ctx.fillRect(0, 47, W, H - 47);
      ctx.textAlign = 'center';
      ctx.fillStyle = '#ef4444';
      ctx.font = '800 84px "JetBrains Mono", monospace';
      ctx.fillText('T I L T', W * 0.5, H * 0.54);
      ctx.fillStyle = '#fca5a5';
      ctx.font = '700 22px "Inter", sans-serif';
      ctx.fillText('FLIPPERS & COILS LOCKED UNTIL BALL DRAIN', W * 0.5, H * 0.76);
      return;
    }

    // 4. Playable Video Mode (RD-7, RD-8)
    if (state.video_mode && state.video_mode.active) {
      this._renderVideoMode(ctx, state.video_mode, W, H, now, accent, secondary);
      return;
    }

    // 5. Main Scoreboard + Mode Stack + Counters
    const scores = state.scores?.length ? state.scores : [0];
    const numPlayers = Math.max(1, Math.min(4, state.num_players || scores.length));
    const currPlayer = Math.max(1, Math.min(numPlayers, state.current_player || 1));

    // Left / Center Primary Score Block
    const hasSidePanel = (state.active_modes?.length || 0) > 0 || (state.counters?.length || 0) > 0;
    const scoreAreaW = hasSidePanel ? W * 0.60 : W;

    // Active Player Hero Score (shifts cleanly below callout ribbon when a banner is active)
    const activeScore = scores[currPlayer - 1] ?? 0;
    const hasBanner = Boolean(state.banner_title);
    ctx.textAlign = 'center';
    ctx.fillStyle = '#94a3b8';
    ctx.font = '700 18px "JetBrains Mono", monospace';
    ctx.fillText(`PLAYER ${currPlayer}`, scoreAreaW * 0.5, hasBanner ? 112 : 80);

    ctx.fillStyle = accent;
    ctx.shadowColor = isShowcase ? 'rgba(34, 211, 238, 0.45)' : 'rgba(245, 158, 11, 0.45)';
    ctx.shadowBlur = 18;
    ctx.font = hasBanner ? '700 72px "JetBrains Mono", monospace' : '700 82px "JetBrains Mono", monospace';
    ctx.fillText(Number(activeScore).toLocaleString('en-US'), scoreAreaW * 0.5, hasBanner ? 174 : 152);
    ctx.shadowBlur = 0;

    // Multi-player score footer bar
    const slotW = Math.min(220, (scoreAreaW - 44) / numPlayers);
    const startX = scoreAreaW * 0.5 - (slotW * numPlayers) * 0.5;
    for (let i = 0; i < numPlayers; i++) {
      const sx = startX + i * slotW;
      const isCur = i + 1 === currPlayer;
      ctx.fillStyle = isCur ? 'rgba(255, 255, 255, 0.09)' : 'rgba(15, 23, 42, 0.55)';
      ctx.strokeStyle = isCur ? accent : 'rgba(71, 85, 105, 0.48)';
      this._roundRect(ctx, sx + 4, H - 64, slotW - 8, 50, 5, true, true);

      ctx.textAlign = 'left';
      ctx.fillStyle = isCur ? accent : '#94a3b8';
      ctx.font = '700 15px "JetBrains Mono", monospace';
      ctx.fillText(`P${i + 1}`, sx + 14, H - 46);

      ctx.textAlign = 'right';
      ctx.fillStyle = isCur ? '#f8fafc' : '#cbd5e1';
      ctx.font = '700 20px "JetBrains Mono", monospace';
      ctx.fillText(Number(scores[i] ?? 0).toLocaleString('en-US'), sx + slotW - 14, H - 27);
    }

    // Attract hint if idle
    if (phaseLabel === 'ATTRACT' || phaseLabel === 'GAMEOVER') {
      ctx.textAlign = 'center';
      ctx.fillStyle = '#cbd5e1';
      ctx.font = '700 17px "JetBrains Mono", monospace';
      const pulse = 0.55 + 0.45 * Math.sin(now * 0.005);
      ctx.globalAlpha = pulse;
      ctx.fillText('PRESS START [1] TO PLAY · PLUNGE [ENTER / ↓]', scoreAreaW * 0.5, 224);
      ctx.globalAlpha = 1.0;
    }

    // 6. Right Telemetry Column: Active Modes + Timers + Counters (e.g. Boss HP bars)
    if (hasSidePanel) {
      const panelX = scoreAreaW + 8;
      const panelW = W - panelX - 16;
      ctx.fillStyle = 'rgba(15, 23, 35, 0.78)';
      ctx.strokeStyle = 'rgba(56, 72, 92, 0.6)';
      this._roundRect(ctx, panelX, 56, panelW, H - 68, 6, true, true);

      let cursorY = 78;
      ctx.textAlign = 'left';
      ctx.fillStyle = '#94a3b8';
      ctx.font = '700 14px "JetBrains Mono", monospace';
      ctx.fillText('ACTIVE MODES & PROGRESS', panelX + 14, cursorY);
      cursorY += 22;

      const timerByMode = new Map();
      for (const t of state.mode_timers || []) {
        timerByMode.set(t.mode_id, t.remaining_s);
      }

      for (const modeId of (state.active_modes || []).slice(0, 3)) {
        const rem = timerByMode.get(modeId);
        ctx.fillStyle = 'rgba(30, 41, 59, 0.88)';
        ctx.strokeStyle = secondary;
        this._roundRect(ctx, panelX + 12, cursorY, panelW - 24, 30, 4, true, true);

        ctx.textAlign = 'left';
        ctx.fillStyle = '#f8fafc';
        ctx.font = '700 15px "JetBrains Mono", monospace';
        ctx.fillText(modeId.replace(/_/g, ' ').toUpperCase(), panelX + 22, cursorY + 15);

        if (rem !== undefined) {
          ctx.textAlign = 'right';
          ctx.fillStyle = rem < 5 ? '#f87171' : accent;
          ctx.fillText(`${rem.toFixed(1)}s`, panelX + panelW - 22, cursorY + 15);
        }
        cursorY += 36;
      }

      for (const ctr of (state.counters || []).slice(0, 4)) {
        if (cursorY > H - 44) break;
        const maxV = Math.max(1e-5, ctr.max || 100);
        const ratio = Math.max(0, Math.min(1, (ctr.value || 0) / maxV));

        ctx.textAlign = 'left';
        ctx.fillStyle = '#e2e8f0';
        ctx.font = '700 14px "JetBrains Mono", monospace';
        ctx.fillText(ctr.id.replace(/_/g, ' ').toUpperCase(), panelX + 14, cursorY + 8);

        ctx.textAlign = 'right';
        ctx.fillStyle = accent;
        ctx.fillText(
          `${Math.round(ctr.value || 0)} / ${Math.round(maxV)}`,
          panelX + panelW - 14,
          cursorY + 8
        );

        const barY = cursorY + 20;
        const barW = panelW - 28;
        ctx.fillStyle = '#0f172a';
        this._roundRect(ctx, panelX + 14, barY, barW, 12, 3, true, false);
        ctx.fillStyle = ratio > 0.5 ? '#10b981' : ratio > 0.25 ? '#f59e0b' : '#ef4444';
        if (ratio > 0) {
          this._roundRect(ctx, panelX + 14, barY, Math.max(6, barW * ratio), 12, 3, true, false);
        }
        cursorY += 40;
      }
    }

    // 7. Sleek Dedicated Callout Ribbon (NEVER obscures the main player score!)
    if (state.banner_title) {
      const key = `${state.banner_title}|${state.banner_subtitle || ''}`;
      if (key !== this.lastBannerKey) {
        this.lastBannerKey = key;
        this.bannerStartMs = now;
      }
      const age = (now - this.bannerStartMs) / 1000;
      const slideIn = Math.min(1, age / 0.14);

      const stripH = 42;
      const stripY = 52 - (1 - slideIn) * 14;
      const stripX = 16;
      const stripW = hasSidePanel ? scoreAreaW - 28 : W - 32;

      ctx.save();
      ctx.globalAlpha = 0.96 * slideIn;
      const ribGrad = ctx.createLinearGradient(stripX, stripY, stripX + stripW, stripY);
      ribGrad.addColorStop(0, 'rgba(12, 22, 34, 0.94)');
      ribGrad.addColorStop(0.5, 'rgba(20, 34, 52, 0.96)');
      ribGrad.addColorStop(1, 'rgba(12, 22, 34, 0.94)');
      ctx.fillStyle = ribGrad;
      ctx.strokeStyle = accent;
      ctx.lineWidth = 2;
      this._roundRect(ctx, stripX, stripY, stripW, stripH, 5, true, true);

      const titleText = state.banner_title.toUpperCase();
      const subText = state.banner_subtitle ? `  ·  ${state.banner_subtitle}` : '';
      ctx.textBaseline = 'middle';
      ctx.font = '800 20px "JetBrains Mono", monospace';
      const titleW = ctx.measureText(titleText).width;
      ctx.font = '600 16px "Inter", sans-serif';
      const subW = subText ? ctx.measureText(subText).width : 0;
      const totalW = titleW + subW;
      const startTextX = stripX + stripW * 0.5 - totalW * 0.5;

      ctx.textAlign = 'left';
      ctx.fillStyle = '#ffffff';
      ctx.font = '800 20px "JetBrains Mono", monospace';
      ctx.fillText(titleText, startTextX, stripY + stripH * 0.5);

      if (subText) {
        ctx.fillStyle = accent;
        ctx.font = '600 16px "Inter", sans-serif';
        ctx.fillText(subText, startTextX + titleW, stripY + stripH * 0.5);
      }
      ctx.restore();
    } else {
      this.lastBannerKey = '';
    }
  }

  _renderVideoMode(ctx, vm, W, H, now, accent, secondary) {
    const padX = 48;
    const padY = 52;
    const arenaW = W - padX * 2;
    const arenaH = H - padY - 22;

    // Arena frame
    ctx.fillStyle = 'rgba(4, 12, 20, 0.95)';
    ctx.strokeStyle = accent;
    ctx.lineWidth = 2;
    this._roundRect(ctx, padX, padY, arenaW, arenaH, 6, true, true);

    // Horizon grid & lane markers
    ctx.strokeStyle = 'rgba(34, 211, 238, 0.14)';
    ctx.lineWidth = 1;
    for (let i = 1; i < 6; i++) {
      const lx = padX + (arenaW * i) / 6;
      ctx.beginPath();
      ctx.moveTo(lx, padY);
      ctx.lineTo(lx, padY + arenaH);
      ctx.stroke();
    }

    // Header inside video mode
    ctx.textAlign = 'left';
    ctx.fillStyle = accent;
    ctx.font = '700 16px "JetBrains Mono", monospace';
    ctx.fillText(`VIDEO MODE // ${(vm.title || 'ARCADE').toUpperCase()}`, padX + 16, padY + 20);

    ctx.textAlign = 'center';
    ctx.fillStyle = '#f8fafc';
    ctx.fillText(`SCORE ${Number(vm.score || 0).toLocaleString('en-US')}`, W * 0.5, padY + 20);

    ctx.textAlign = 'right';
    ctx.fillStyle = (vm.time_remaining_s || 0) < 5 ? '#f87171' : secondary;
    ctx.fillText(`${(vm.time_remaining_s || 0).toFixed(1)}s`, padX + arenaW - 16, padY + 20);

    // Normalized [0, 1] targets (y=0 top -> y=1 bottom/player)
    const playTop = padY + 38;
    const playH = arenaH - 68;
    for (const tgt of vm.targets || []) {
      if (!tgt.active) continue;
      const nx = Math.max(0.04, Math.min(0.96, tgt.lane_or_x ?? 0.5));
      const ny = Math.max(0.05, Math.min(0.95, tgt.y ?? 0.3));
      const tx = padX + nx * arenaW;
      const ty = playTop + ny * playH;

      ctx.strokeStyle = '#fb7185';
      ctx.fillStyle = 'rgba(244, 63, 94, 0.25)';
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.arc(tx, ty, 15, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();

      // Target reticle cross
      ctx.beginPath();
      ctx.moveTo(tx - 20, ty);
      ctx.lineTo(tx + 20, ty);
      ctx.moveTo(tx, ty - 20);
      ctx.lineTo(tx, ty + 20);
      ctx.stroke();
    }

    // Player vessel at normalized player_x in [0, 1]
    const pxNorm = Math.max(0.04, Math.min(0.96, vm.player_x ?? 0.5));
    const px = padX + pxNorm * arenaW;
    const py = padY + arenaH - 36;

    // Laser beam flash on fire
    if (now < this.fireFlashUntilMs) {
      ctx.strokeStyle = '#22d3ee';
      ctx.lineWidth = 4;
      ctx.beginPath();
      ctx.moveTo(px, py - 14);
      ctx.lineTo(px, playTop);
      ctx.stroke();
    }

    ctx.fillStyle = accent;
    ctx.beginPath();
    ctx.moveTo(px, py - 16);
    ctx.lineTo(px + 20, py + 10);
    ctx.lineTo(px - 20, py + 10);
    ctx.closePath();
    ctx.fill();

    ctx.textAlign = 'center';
    ctx.fillStyle = '#94a3b8';
    ctx.font = '600 11px "JetBrains Mono", monospace';
    ctx.fillText('LEFT FLIPPER [◄] · RIGHT FLIPPER [►] · ACTION BUTTON [FIRE]', W * 0.5, padY + arenaH - 12);
  }

  _roundRect(ctx, x, y, w, h, r, fill, stroke) {
    ctx.beginPath();
    ctx.roundRect(x, y, w, h, r);
    if (fill) ctx.fill();
    if (stroke) ctx.stroke();
  }
}

export class LcdBroadcaster {
  constructor() {
    this.channel =
      typeof BroadcastChannel !== 'undefined' ? new BroadcastChannel(LCD_CHANNEL_NAME) : null;
    this.lastPayload = null;
    if (this.channel) {
      this.channel.onmessage = (ev) => {
        if (ev.data?.type === 'request_sync' && this.lastPayload) {
          this.channel.postMessage(this.lastPayload);
        }
      };
    }
  }

  broadcast(lcd, opts = {}) {
    if (!this.channel) return;
    this.lastPayload = {
      type: 'lcd_frame',
      lcd,
      cabinet: opts.cabinet || {},
      tableName: opts.tableName || 'PINBALL 10KHZ',
      isShowcase: Boolean(opts.isShowcase),
      timestamp: performance.now(),
    };
    this.channel.postMessage(this.lastPayload);
  }

  close() {
    this.channel?.close();
  }
}

export function openPopoutLcdWindow() {
  const url = `${window.location.origin}/lcd.html`;
  return window.open(
    url,
    'pinball-backbox-lcd',
    'width=1024,height=340,menubar=no,toolbar=no,location=no,status=no,resizable=yes'
  );
}

export function startPopoutLcdReceiver(display, onMeta) {
  if (typeof BroadcastChannel === 'undefined') {
    onMeta?.({ connected: false });
    return () => {};
  }

  const channel = new BroadcastChannel(LCD_CHANNEL_NAME);
  let latest = null;
  let lastMsgAt = 0;

  channel.onmessage = (ev) => {
    if (ev.data?.type === 'lcd_frame') {
      latest = ev.data;
      lastMsgAt = performance.now();
      onMeta?.({
        connected: true,
        tableName: latest.tableName,
        isShowcase: latest.isShowcase,
      });
    }
  };

  channel.postMessage({ type: 'request_sync' });

  let rafId = 0;
  const tick = () => {
    if (latest) {
      display.render(latest.lcd, {
        tableName: latest.tableName,
        isShowcase: latest.isShowcase,
        cabinet: latest.cabinet,
      });
      if (performance.now() - lastMsgAt > 2500) {
        onMeta?.({ connected: false, tableName: latest.tableName, isShowcase: latest.isShowcase });
      }
    } else {
      display.render(null, { tableName: 'AWAITING MAIN WINDOW' });
    }
    rafId = requestAnimationFrame(tick);
  };
  rafId = requestAnimationFrame(tick);

  return () => {
    cancelAnimationFrame(rafId);
    channel.close();
  };
}
