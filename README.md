# REX-rs — pure-Rust video player (egui + libmpv, optional libvlc)

REX Player-style UI with fully customisable themes. No web layer, no Kotlin.

## Build
- Rust: https://rustup.rs
- libmpv dev files — Debian/Ubuntu `sudo apt install libmpv-dev pkg-config` · macOS `brew install mpv` ·
  Windows: libmpv dev build (`libmpv-2.dll` beside the exe, `mpv.lib` on the linker path)
- `cargo run --release -- [files / folders / .m3u ...]`
- Optional libvlc engine: install VLC dev files, then `cargo run --release --features vlc` and pick "libvlc" in Settings → Playback
- Optional: `yt-dlp` on PATH for web links

## Features
Playback: files / folders / URLs / M3U, drag & drop, resume + watched marks, speed 0.25–4×, loop file, A–B loop, frame step,
chapters, audio & subtitle tracks, external subtitles, subtitle & audio delay, screenshot, HDR→SDR tone mapping, volume to 130%.
Picture: brightness/contrast/saturation/gamma/hue, aspect ratio, rotate, flip, zoom, pan.
Playlist: shuffle, repeat, filter, sort, save M3U. Modes: mini player (always on top), shorts mode, sleep timer, media info window.
Gestures (mouse/touch): swipe-seek, volume & brightness drags, double-tap seek, hold for 2×, scroll/Ctrl+scroll.
Network: WebDAV & FTP browsing, SMB by path, Jellyfin library browsing/streaming, URL play.
Share: serve a folder on your LAN with a QR code for phones/TVs.
Themes: 8 presets, custom colours for background/panel/accent/text, glass opacity, corner radius, text size, save/import/export your own themes, custom subtitle colours.

## Keys
Space pause · ←/→ seek (Shift ×6) · ↑/↓ volume · M mute · F fullscreen · P playlist · N/B next/prev · . frame step · S screenshot ·
[ ] speed · L A–B loop · I mini player · H shorts · +/- zoom · R reset view

Config lives in your OS config dir under `rexrs/` (settings.json, history.json).

## Releases (GitHub Actions)
Push a tag to build Linux + Windows binaries and publish them on the Releases page:
```
git tag v0.3.0
git push origin v0.3.0
```
Linux: `rexrs-linux-x86_64.tar.gz` (needs `libmpv2`). Windows: `rexrs-windows-x86_64.zip` (includes `libmpv-2.dll`).
