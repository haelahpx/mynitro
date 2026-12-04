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

function escapeMarkup(s) {
    return GLib.markup_escape_text(String(s || ''), -1);
}

/**
 * Builds Pango markup for word-by-word karaoke highlighting + smart windowing
 * around the active word so long lines never clip the word being sung.
 */
function buildKaraokeMarkup(text, progress, maxChars, accentHex) {
    const words = String(text || '').trim().split(/\s+/).filter(Boolean);
    if (words.length === 0) return '';

    const p = Math.max(0, Math.min(1, progress));
    const curIdx = Math.min(words.length - 1, Math.floor(p * words.length));

    // Select a readable slice of words centered around curIdx if the full line exceeds maxChars
    let start = 0;
    let end = words.length;
    if (text.length > maxChars) {
        let len = words[curIdx].length;
        start = curIdx;
        end = curIdx + 1;
        while (start > 0 || end < words.length) {
            let expanded = false;
            if (end < words.length && len + 1 + words[end].length <= maxChars) {
                len += 1 + words[end].length;
                end++;
                expanded = true;
            }
            if (start > 0 && len + 1 + words[start - 1].length <= maxChars) {
                len += 1 + words[start - 1].length;
                start--;
                expanded = true;
            }
            if (!expanded) break;
        }
    }

    const parts = [];
    if (start > 0) parts.push('<span foreground="#ffffff45">…</span>');
    for (let i = start; i < end; i++) {
        const w = escapeMarkup(words[i]);
        if (i < curIdx) {
            parts.push(`<span foreground="#ffffff" weight="700">${w}</span>`);
        } else if (i === curIdx) {
            parts.push(`<span foreground="${accentHex}" weight="800" size="108%">${w}</span>`);
        } else {
            parts.push(`<span foreground="#ffffff78" weight="500">${w}</span>`);
        }
    }
    if (end < words.length) parts.push('<span foreground="#ffffff45">…</span>');
    return parts.join(' ');
}

export default class MyNitroExtension extends Extension {
    enable() {
        this._session = new Soup.Session();
        this._session.timeout = 2;
        this._decoder = new TextDecoder('utf-8');
        this._currentPos = 'center';
        this._inFlight = false;
        this._lastLineIdx = -2;
        this._lastData = null;
        this._lastPollMs = 0;

        this._buildIndicator(this._currentPos);

        this._poll();
        this._timerId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 500, () => {
            this._poll();
            return GLib.SOURCE_CONTINUE;
        });
        // Smooth 200ms karaoke word progression tick between polls
        this._karaokeId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 200, () => {
            if (this._lastData) this._renderBarLyrics(this._lastData);
            return GLib.SOURCE_CONTINUE;
        });
    }

    disable() {
        if (this._timerId) {
            GLib.source_remove(this._timerId);
            this._timerId = null;
        }
        if (this._karaokeId) {
            GLib.source_remove(this._karaokeId);
            this._karaokeId = null;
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

    _buildIndicator(position) {
        if (this._indicator) {
            this._indicator.destroy();
            this._indicator = null;
        }

        this._indicator = new PanelMenu.Button(0.5, 'MyNitro', false);

        const barBox = new St.BoxLayout({
            style_class: 'mynitro-bar-box',
            y_align: Clutter.ActorAlign.CENTER,
        });

        this._barLabel = new St.Label({
            text: 'MyNitro',
            style_class: 'mynitro-bar-label',
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._barLabel.clutter_text.set_ellipsize(Pango.EllipsizeMode.END);
        barBox.add_child(this._barLabel);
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

        // Popover: AI Quota (5h & Weekly)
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
            const head = new St.Label({ text: `${title}: 0%`, style_class: 'mynitro-ai-head' });
            const sub = new St.Label({ text: '5h: ready · Weekly: 0%', style_class: 'mynitro-ai-sub' });
            const track = new St.Widget({ style_class: 'mynitro-bar-bg', x_expand: true });
            const fill = new St.Widget({ style_class: cls, width: 4 });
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
            } catch (_) {
                if (this._barLabel) this._barLabel.set_text('MyNitro');
            }
        });
    }

    _renderBarLyrics(d) {
        if (!this._barLabel) return;
        const cfg = d.config || {};
        const maxChars = cfg.max_lyric_chars || 52;
        const m = d.media;
        const isPlaying = m && m.status === 'Playing' && m.title;
        if (!isPlaying || cfg.show_lyrics === false) return;

        // Interpolate playback position smoothly between 500ms daemon polls
        const elapsed = Math.min(0.6, Math.max(0, (Date.now() - this._lastPollMs) / 1000));
        const pos = (m.position_sec || 0) + elapsed;

        const lines = m.lyrics_lines || [];
        const idx = m.current_line_index;

        this._barLabel.set_style_class_name('mynitro-bar-lyric');

        if (m.current_lyric && idx != null && lines[idx]) {
            let wordProgress = 1.0;
            if (m.is_synced) {
                const startT = lines[idx].time;
                const nextT = lines[idx + 1] ? lines[idx + 1].time : (m.length_sec || startT + 4.0);
                const span = Math.max(0.8, Math.min(12.0, nextT - startT));
                wordProgress = Math.max(0, Math.min(1, (pos - startT) / span));
            }

            if (idx !== this._lastLineIdx) {
                this._lastLineIdx = idx;
                this._barLabel.opacity = 135;
                this._barLabel.ease({
                    opacity: 255,
                    duration: 220,
                    mode: Clutter.AnimationMode.EASE_OUT_QUAD,
                });
            }

            const karaoke = buildKaraokeMarkup(m.current_lyric, wordProgress, maxChars, '#64d2ff');
            this._barLabel.clutter_text.set_markup(`<span foreground="#64d2ff">♪</span>  ${karaoke}`);

            // Also update popover active lyric with matching karaoke highlight
            if (this._popLyricCur) {
                this._popLyricCur.clutter_text.set_markup(
                    buildKaraokeMarkup(m.current_lyric, wordProgress, 999, '#64d2ff')
                );
            }
        } else {
            const fallback = `${m.title}${m.artist ? ' — ' + m.artist : ''}`;
            const clipped = fallback.length > maxChars ? `${fallback.slice(0, maxChars - 1)}…` : fallback;
            this._barLabel.clutter_text.set_markup(
                `<span foreground="#64d2ff">♪</span>  <span foreground="#ffffff" weight="600">${escapeMarkup(clipped)}</span>`
            );
        }
    }

    _render(d) {
        this._lastData = d;
        this._lastPollMs = Date.now();
        const cfg = d.config || {};
        const desiredPos = cfg.bar_position || 'center';
        if (desiredPos !== this._currentPos) {
            this._currentPos = desiredPos;
            this._buildIndicator(desiredPos);
        }

        const isPlaying = d.media && d.media.status === 'Playing' && d.media.title;

        if (isPlaying && cfg.show_lyrics !== false) {
            this._renderBarLyrics(d);
        } else {
            this._lastLineIdx = -2;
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
            this._barLabel.set_style_class_name('mynitro-bar-label');
            this._barLabel.clutter_text.set_markup(escapeMarkup(parts.length ? parts.join(' · ') : 'MyNitro'));
        }

        // Popover: Media
        if (d.media && d.media.title) {
            this._popTrack.set_text(d.media.title);
            this._popArtist.set_text(`${d.media.artist || d.media.player} · ${d.media.status}`);
            this._popLyricCur.set_text(d.media.current_lyric || (d.media.lyrics_loading ? 'Syncing lyrics…' : ''));
            this._popLyricNext.set_text(d.media.next_lyric || '');
            this._btnPlay.set_label(d.media.status === 'Playing' ? 'Pause' : 'Play');
        } else {
            this._popTrack.set_text('Nothing playing');
            this._popArtist.set_text('Play music in Spotify, YouTube, or browser for live lyrics');
            this._popLyricCur.set_text('');
            this._popLyricNext.set_text('');
            this._btnPlay.set_label('Play');
        }

        // Popover: AI Quotas (Remaining % or Disabled)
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

        // Popover: System Summary
        const cT = d.cpu_temp != null ? `${d.cpu_temp}°C` : '--';
        const gT = d.gpu_temp != null ? `${d.gpu_temp}°C` : '--';
        this._popSys.set_text(`CPU ${cT} · GPU ${gT} · Free ${fmtGb(d.disk_free_bytes)} · ${d.fan_mode}`);
    }
}
