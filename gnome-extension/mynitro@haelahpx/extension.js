import GLib from 'gi://GLib';
import Clutter from 'gi://Clutter';
import Pango from 'gi://Pango';
import St from 'gi://St';
import Soup from 'gi://Soup?version=3.0';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';
import { Extension } from 'resource:///org/gnome/shell/extensions/extension.js';

const DAEMON_URL = 'http://127.0.0.1:48765';

function fmtReset(secs) {
    if (!secs || secs <= 0) return 'ready';
    const d = Math.floor(secs / 86400);
    const h = Math.floor((secs % 86400) / 3600);
    const m = Math.floor((secs % 3600) / 60);
    if (d > 0) return `${d}d ${h}h`;
    if (h > 0) return `${h}h ${m}m`;
    return `${m}m`;
}

function fmtGb(bytes) {
    if (!bytes || bytes <= 0) return '0 GB';
    return `${(bytes / (1024 ** 3)).toFixed(1)} GB`;
}

/**
 * A single animated slot supporting:
 * - Liquid 60fps continuous clip-sweep karaoke highlight (dim base + clipped bright overlay)
 * - Smooth GPU pixel panning for lines wider than the fixed stage width
 * - Zero layout-width changes so GNOME's clock never shifts
 */
function createLyricSlot() {
    const root = new St.Widget({
        layout_manager: new Clutter.BinLayout(),
        y_align: Clutter.ActorAlign.CENTER,
        x_align: Clutter.ActorAlign.START,
    });

    const dimLbl = new St.Label({
        text: '',
        style_class: 'mynitro-lyric-dim',
        y_align: Clutter.ActorAlign.CENTER,
        x_align: Clutter.ActorAlign.START,
    });
    dimLbl.clutter_text.set_ellipsize(Pango.EllipsizeMode.NONE);

    const litClip = new St.Widget({
        layout_manager: new Clutter.BinLayout(),
        clip_to_allocation: true,
        y_align: Clutter.ActorAlign.CENTER,
        x_align: Clutter.ActorAlign.START,
        width: 0,
    });

    const litLbl = new St.Label({
        text: '',
        style_class: 'mynitro-lyric-lit',
        y_align: Clutter.ActorAlign.CENTER,
        x_align: Clutter.ActorAlign.START,
    });
    litLbl.clutter_text.set_ellipsize(Pango.EllipsizeMode.NONE);

    litClip.add_child(litLbl);
    root.add_child(dimLbl);
    root.add_child(litClip);

    return { root, dimLbl, litClip, litLbl };
}

export default class MyNitroExtension extends Extension {
    enable() {
        this._session = new Soup.Session();
        this._session.timeout = 2;
        this._decoder = new TextDecoder('utf-8');
        this._currentPos = 'center';
        this._inFlight = false;
        this._lastData = null;
        this._activeSlotIdx = 0;
        this._displayedKey = '';
        this._stageWidthPx = 320;
        this._inLyricsMode = false;

        this._buildIndicator(this._currentPos);

        this._poll();
        this._timerId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 500, () => {
            this._poll();
            return GLib.SOURCE_CONTINUE;
        });
    }

    disable() {
        if (this._timerId) {
            GLib.source_remove(this._timerId);
            this._timerId = null;
        }
        if (this._indicator) {
            this._indicator.destroy();
            this._indicator = null;
        }
        if (this._session) {
            this._session.abort();
            this._session = null;
        }
    }

    /**
     * Smooth 60fps Clutter crossfade + vertical slide between two stacked slots,
     * with continuous GPU clip-sweep & pixel panning for synced lyrics.
     */
    _crossfadeSlot({ text, isLyrics, sweepStartFrac = 1.0, remainingMs = 0, slideUp = true }) {
        if (!this._slots) return;
        const outIdx = this._activeSlotIdx;
        const inIdx = 1 - outIdx;
        const outS = this._slots[outIdx];
        const inS = this._slots[inIdx];

        outS.root.remove_all_transitions();
        outS.litClip.remove_all_transitions();
        inS.root.remove_all_transitions();
        inS.litClip.remove_all_transitions();

        const dir = slideUp ? 1 : -1;

        outS.root.ease({
            opacity: 0,
            translation_y: -12 * dir,
            duration: 240,
            mode: Clutter.AnimationMode.EASE_OUT_CUBIC,
            onComplete: () => {
                outS.root.translation_y = 0;
                outS.root.translation_x = 0;
            },
        });

        inS.dimLbl.set_style_class_name(isLyrics ? 'mynitro-lyric-dim' : 'mynitro-bar-label');
        inS.litLbl.set_style_class_name(isLyrics ? 'mynitro-lyric-lit' : 'mynitro-bar-label');
        inS.dimLbl.set_text(text);
        inS.litLbl.set_text(text);

        const [, natW] = inS.dimLbl.get_preferred_width(-1);
        const fullW = Math.max(1, Math.ceil(natW));
        const stageW = this._stageWidthPx;

        // Center short lines inside the fixed-width stage; start long lines at x=0 and pan smoothly
        const startX = fullW < stageW ? Math.round((stageW - fullW) / 2) : 0;
        inS.root.translation_x = startX;
        inS.root.translation_y = 12 * dir;
        inS.root.opacity = 0;

        inS.root.ease({
            opacity: 255,
            translation_y: 0,
            duration: 300,
            mode: Clutter.AnimationMode.EASE_OUT_CUBIC,
        });

        if (isLyrics && remainingMs > 120) {
            // Continuous 60fps GPU clip-sweep across every letter (zero word jumps!)
            const startW = Math.round(fullW * Math.max(0, Math.min(1, sweepStartFrac)));
            inS.litClip.set_width(startW);
            inS.litClip.ease({
                width: fullW,
                duration: remainingMs,
                mode: Clutter.AnimationMode.LINEAR,
            });

            // Continuous 60fps GPU pixel panning for lines wider than fixed stage
            if (fullW > stageW) {
                const overflow = fullW - stageW + 10;
                inS.root.ease({
                    translation_x: -overflow,
                    duration: Math.max(400, remainingMs - 200),
                    delay: 250,
                    mode: Clutter.AnimationMode.EASE_IN_OUT_SINE,
                });
            }
        } else {
            inS.litClip.set_width(fullW);
        }

        this._activeSlotIdx = inIdx;
    }

    _buildIndicator(position) {
        if (this._indicator) {
            this._indicator.destroy();
            this._indicator = null;
        }

        this._indicator = new PanelMenu.Button(0.5, 'MyNitro', false);
        this._displayedKey = '';
        this._inLyricsMode = false;

        const barBox = new St.BoxLayout({
            style_class: 'mynitro-bar-box',
            y_align: Clutter.ActorAlign.CENTER,
        });

        this._noteIcon = new St.Label({
            text: '♪',
            style_class: 'mynitro-note-icon',
            y_align: Clutter.ActorAlign.CENTER,
            visible: false,
        });
        barBox.add_child(this._noteIcon);

        // Fixed-width clipped stage so GNOME's clock NEVER shifts when lyrics change length
        this._stage = new St.Widget({
            style_class: 'mynitro-stage',
            layout_manager: new Clutter.BinLayout(),
            clip_to_allocation: true,
            y_align: Clutter.ActorAlign.CENTER,
            width: this._stageWidthPx,
        });

        const s0 = createLyricSlot();
        const s1 = createLyricSlot();
        s0.dimLbl.set_style_class_name('mynitro-bar-label');
        s0.dimLbl.set_text('MyNitro');
        s0.litClip.set_width(0);
        s1.root.opacity = 0;

        this._slots = [s0, s1];
        this._activeSlotIdx = 0;

        this._stage.add_child(s0.root);
        this._stage.add_child(s1.root);
        barBox.add_child(this._stage);
        this._indicator.add_child(barBox);

        // Popover: Now Playing & Lyrics
        this._mediaSection = new PopupMenu.PopupBaseMenuItem({ reactive: false });
        const mediaBox = new St.BoxLayout({ vertical: true, style_class: 'mynitro-pop-box' });
        mediaBox.add_child(new St.Label({ text: 'NOW PLAYING', style_class: 'mynitro-section-title' }));
        this._popTrack = new St.Label({ text: 'No active player', style_class: 'mynitro-track-title' });
        this._popArtist = new St.Label({ text: '', style_class: 'mynitro-track-artist' });
        this._popLyricCur = new St.Label({ text: '', style_class: 'mynitro-lyric-cur' });
        this._popLyricCur.clutter_text.set_line_wrap(true);
        this._popLyricNext = new St.Label({ text: '', style_class: 'mynitro-lyric-next' });
        this._popLyricNext.clutter_text.set_line_wrap(true);

        const mediaRow = new St.BoxLayout({ style_class: 'mynitro-media-row' });
        const btnPrev = new St.Button({ label: 'Prev', style_class: 'mynitro-btn' });
        this._btnPlay = new St.Button({ label: 'Play / Pause', style_class: 'mynitro-btn' });
        const btnNext = new St.Button({ label: 'Next', style_class: 'mynitro-btn' });
        btnPrev.connect('clicked', () => this._post('/api/media', { action: 'previous' }));
        this._btnPlay.connect('clicked', () => this._post('/api/media', { action: 'play_pause' }));
        btnNext.connect('clicked', () => this._post('/api/media', { action: 'next' }));
        mediaRow.add_child(btnPrev);
        mediaRow.add_child(this._btnPlay);
        mediaRow.add_child(btnNext);

        mediaBox.add_child(this._popTrack);
        mediaBox.add_child(this._popArtist);
        mediaBox.add_child(this._popLyricCur);
        mediaBox.add_child(this._popLyricNext);
        mediaBox.add_child(mediaRow);
        this._mediaSection.add_child(mediaBox);
        this._indicator.menu.addMenuItem(this._mediaSection);

        this._indicator.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());

        // Popover: AI Quota (Remaining % or Disabled)
        const aiItem = new PopupMenu.PopupBaseMenuItem({ reactive: false });
        const aiBox = new St.BoxLayout({ vertical: true, style_class: 'mynitro-pop-box' });
        aiBox.add_child(new St.Label({ text: 'AI QUOTA (5-HOUR / WEEKLY)', style_class: 'mynitro-section-title' }));

        this._aiWidgets = {};
        for (const [key, title, cls] of [
            ['claude', 'Claude Code', 'mynitro-bar-fill-claude'],
            ['gemini', 'Gemini CLI', 'mynitro-bar-fill-gemini'],
            ['gpt', 'GPT / Codex', 'mynitro-bar-fill-gpt'],
        ]) {
            const row = new St.BoxLayout({ vertical: true, style_class: 'mynitro-ai-row' });
            const head = new St.Label({ text: `${title}`, style_class: 'mynitro-ai-head' });
            const sub = new St.Label({ text: 'Checking…', style_class: 'mynitro-ai-sub' });
            const track = new St.Widget({ style_class: 'mynitro-bar-bg', x_expand: true });
            const fill = new St.Widget({ style_class: cls, width: 0 });
            track.add_child(fill);
            row.add_child(head);
            row.add_child(sub);
            row.add_child(track);
            aiBox.add_child(row);
            this._aiWidgets[key] = { title, head, sub, fill };
        }
        aiItem.add_child(aiBox);
        this._indicator.menu.addMenuItem(aiItem);

        this._indicator.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());

        // Popover: System Summary & Quick Fans
        const sysItem = new PopupMenu.PopupBaseMenuItem({ reactive: false });
        const sysBox = new St.BoxLayout({ vertical: true, style_class: 'mynitro-pop-box' });
        this._popSys = new St.Label({ text: 'CPU --°C · GPU --°C · Storage --', style_class: 'mynitro-sys-line' });
        const fanRow = new St.BoxLayout({ style_class: 'mynitro-media-row' });
        for (const [label, cpu, gpu] of [['Auto', 0, 0], ['Cool 70%', 70, 70], ['Max', 100, 100]]) {
            const b = new St.Button({ label, style_class: 'mynitro-btn' });
            b.connect('clicked', () => this._post('/api/fan', { cpu, gpu }));
            fanRow.add_child(b);
        }
        sysBox.add_child(this._popSys);
        sysBox.add_child(fanRow);
        sysItem.add_child(sysBox);
        this._indicator.menu.addMenuItem(sysItem);

        this._indicator.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());

        const openItem = new PopupMenu.PopupMenuItem('Open MyNitro Dashboard');
        openItem.connect('activate', () => this._post('/api/app/open', {}));
        this._indicator.menu.addMenuItem(openItem);

        const idx = position === 'left' ? 1 : 0;
        Main.panel.addToStatusArea('mynitro-topbar', this._indicator, idx, position);
    }

    _post(path, bodyObj) {
        if (!this._session) return;
        const msg = Soup.Message.new('POST', `${DAEMON_URL}${path}`);
        const bytes = new TextEncoder().encode(JSON.stringify(bodyObj));
        msg.set_request_body_from_bytes('application/json', new GLib.Bytes(bytes));
        this._session.send_and_read_async(msg, GLib.PRIORITY_DEFAULT, null, () => {});
    }

    _poll() {
        if (!this._session || this._inFlight) return;
        this._inFlight = true;
        const msg = Soup.Message.new('GET', `${DAEMON_URL}/api/topbar`);
        this._session.send_and_read_async(msg, GLib.PRIORITY_DEFAULT, null, (session, res) => {
            this._inFlight = false;
            try {
                const bytes = session.send_and_read_finish(res);
                if (!bytes || msg.get_status() !== 200) return;
                const data = JSON.parse(this._decoder.decode(bytes.get_data()));
                this._render(data);
            } catch (_) {}
        });
    }

    _render(d) {
        this._lastData = d;
        const cfg = d.config || {};
        const desiredPos = cfg.bar_position || 'center';
        if (desiredPos !== this._currentPos) {
            this._currentPos = desiredPos;
            this._buildIndicator(desiredPos);
        }

        const targetStageW = Math.max(200, Math.min(480, (cfg.max_lyric_chars || 52) * 7));
        if (targetStageW !== this._stageWidthPx) {
            this._stageWidthPx = targetStageW;
            this._stage.set_width(targetStageW);
        }

        const m = d.media;
        const isPlaying = m && m.status === 'Playing' && m.title;

        if (isPlaying && cfg.show_lyrics !== false) {
            if (!this._inLyricsMode) {
                this._inLyricsMode = true;
                this._noteIcon.visible = true;
                this._noteIcon.opacity = 0;
                this._noteIcon.ease({ opacity: 255, duration: 240, mode: Clutter.AnimationMode.EASE_OUT_QUAD });
            }

            const lines = m.lyrics_lines || [];
            const idx = m.current_line_index;

            if (m.current_lyric && idx != null && lines[idx]) {
                const lineKey = `lyric:${m.title}:${idx}`;
                if (lineKey !== this._displayedKey) {
                    this._displayedKey = lineKey;
                    const startT = lines[idx].time;
                    const nextT = lines[idx + 1] ? lines[idx + 1].time : (m.length_sec || startT + 4.0);
                    const totalSpan = Math.max(0.8, Math.min(12.0, nextT - startT));
                    const elapsed = Math.max(0, (m.position_sec || startT) - startT);
                    const frac = Math.max(0, Math.min(0.95, elapsed / totalSpan));
                    const remMs = Math.max(300, Math.round((totalSpan - elapsed) * 1000));

                    this._crossfadeSlot({
                        text: m.current_lyric,
                        isLyrics: true,
                        sweepStartFrac: m.is_synced ? frac : 1.0,
                        remainingMs: m.is_synced ? remMs : 0,
                        slideUp: true,
                    });
                }
            } else {
                const fallback = `${m.title}${m.artist ? ' — ' + m.artist : ''}`;
                const key = `track:${fallback}`;
                if (key !== this._displayedKey) {
                    this._displayedKey = key;
                    this._crossfadeSlot({ text: fallback, isLyrics: false, slideUp: true });
                }
            }
        } else {
            if (this._inLyricsMode) {
                this._inLyricsMode = false;
                this._noteIcon.visible = false;
            }
            const parts = [];
            if (cfg.show_ai !== false && d.ai) {
                if (cfg.show_claude !== false && d.ai.claude.enabled)
                    parts.push(`Claude ${Math.round(d.ai.claude.window_5h_remaining_pct)}%`);
                if (cfg.show_gemini !== false && d.ai.gemini.enabled)
                    parts.push(`Gemini ${Math.round(d.ai.gemini.window_5h_remaining_pct)}%`);
                if (cfg.show_gpt !== false && d.ai.gpt.enabled)
                    parts.push(`GPT ${Math.round(d.ai.gpt.window_5h_remaining_pct)}%`);
            }
            if (cfg.show_temp !== false && d.cpu_temp != null) {
                parts.push(`${d.cpu_temp}°C`);
            }
            const text = parts.length ? parts.join(' · ') : 'MyNitro';
            const modeKey = `idle:${text}`;
            const wasLyrics = this._displayedKey.startsWith('lyric:') || this._displayedKey.startsWith('track:');

            if (wasLyrics || this._displayedKey === '') {
                this._displayedKey = modeKey;
                this._crossfadeSlot({ text, isLyrics: false, slideUp: false });
            } else if (modeKey !== this._displayedKey) {
                this._displayedKey = modeKey;
                const s = this._slots[this._activeSlotIdx];
                s.dimLbl.set_text(text);
                s.litLbl.set_text(text);
                const [, natW] = s.dimLbl.get_preferred_width(-1);
                const fullW = Math.max(1, Math.ceil(natW));
                s.litClip.set_width(fullW);
                s.root.translation_x = fullW < this._stageWidthPx
                    ? Math.round((this._stageWidthPx - fullW) / 2)
                    : 0;
            }
        }

        // Popover: Media
        if (m && m.title) {
            this._popTrack.set_text(m.title);
            this._popArtist.set_text(`${m.artist || m.player} · ${m.status}`);
            this._popLyricCur.set_text(m.current_lyric || (m.lyrics_loading ? 'Syncing lyrics…' : ''));
            this._popLyricNext.set_text(m.next_lyric || '');
            this._btnPlay.set_label(m.status === 'Playing' ? 'Pause' : 'Play');
        } else {
            this._popTrack.set_text('Nothing playing');
            this._popArtist.set_text('Play music in Spotify, YouTube, or browser for live lyrics');
            this._popLyricCur.set_text('');
            this._popLyricNext.set_text('');
            this._btnPlay.set_label('Play');
        }

        // Popover: AI Quotas
        if (d.ai) {
            for (const key of ['claude', 'gemini', 'gpt']) {
                const u = d.ai[key];
                const w = this._aiWidgets[key];
                if (!u || !w) continue;
                if (!u.enabled) {
                    w.head.set_text(`⊘  ${w.title} — Disabled`);
                    w.sub.set_text(u.status_label || 'No Subscription');
                    w.fill.set_width(0);
                } else {
                    const p5 = Math.round(u.window_5h_remaining_pct || 0);
                    const pw = Math.round(u.weekly_remaining_pct || 0);
                    w.head.set_text(`${w.title} — ${p5}% left (5h)`);
                    w.sub.set_text(`5h refreshes: ${fmtReset(u.window_5h_reset_secs)} · Weekly: ${pw}% left (${fmtReset(u.weekly_reset_secs)})`);
                    w.fill.set_width(Math.max(4, Math.round((p5 / 100) * 280)));
                }
            }
        }

        const cT = d.cpu_temp != null ? `${d.cpu_temp}°C` : '--';
        const gT = d.gpu_temp != null ? `${d.gpu_temp}°C` : '--';
        this._popSys.set_text(`CPU ${cT} · GPU ${gT} · Free ${fmtGb(d.disk_free_bytes)} · ${d.fan_mode}`);
    }
}
