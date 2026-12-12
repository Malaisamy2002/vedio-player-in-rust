//! Side panel + floating windows: playlist, settings/themes, network, share, info, URL.
use crate::{
    app::{fmt_time, icon_btn, Action, App, Source, Tab},
    net,
    playlist::{Playlist, Repeat},
    share,
    theme::{self, Theme},
};
use egui::Color32;

impl App {
    // ------------------------------------------------------------------ playlist
    pub fn playlist_panel(&mut self, ctx: &egui::Context, th: &Theme, actions: &mut Vec<Action>) {
        if !self.show_playlist || self.mini {
            return;
        }
        egui::SidePanel::right("playlist")
            .resizable(true)
            .default_width(330.0)
            .frame(egui::Frame::none().fill(th.glass_fill()).inner_margin(12.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Playlist");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_btn(ui, "🗑", "Clear") { actions.push(Action::ClearPlaylist); }
                        if icon_btn(ui, "💾", "Save as M3U") { actions.push(Action::SavePlaylist); }
                        if icon_btn(ui, "↧", "Sort by name") { actions.push(Action::SortPlaylist); }
                        let rep = match self.playlist.repeat { Repeat::Off => "➡", Repeat::All => "🔁", Repeat::One => "🔂" };
                        if icon_btn(ui, rep, "Repeat: off / all / one") { actions.push(Action::CycleRepeat); }
                        let sh = if self.playlist.shuffle { "🔀 on" } else { "🔀" };
                        if icon_btn(ui, sh, "Shuffle") { actions.push(Action::ToggleShuffle); }
                    });
                });
                ui.add(egui::TextEdit::singleline(&mut self.playlist_filter).hint_text("🔍 Filter").desired_width(f32::INFINITY));
                ui.separator();
                let filter = self.playlist_filter.to_lowercase();
                egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
                    for (i, item) in self.playlist.items.iter().enumerate() {
                        let name = self.playlist.name_of(item);
                        if !filter.is_empty() && !name.to_lowercase().contains(&filter) {
                            continue;
                        }
                        let current = self.playlist.current == Some(i);
                        let watched = self.history.is_watched(item);
                        ui.horizontal(|ui| {
                            let mark = if current { "▶ " } else if watched { "✓ " } else { "   " };
                            let mut text = egui::RichText::new(format!("{mark}{name}"));
                            if current { text = text.color(th.accent).strong(); }
                            else if watched { text = text.color(th.text_dim); }
                            if ui.selectable_label(current, text).clicked() { actions.push(Action::PlayIndex(i)); }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("✕").clicked() { actions.push(Action::RemoveIndex(i)); }
                            });
                        });
                    }
                });
            });
    }

    // ------------------------------------------------------------------ settings
    pub fn settings_window(&mut self, ctx: &egui::Context, th: &Theme, actions: &mut Vec<Action>) {
        if !self.show_settings {
            return;
        }
        let _ = actions;
        let mut open = true;
        let mut sub_changed = false;
        egui::Window::new("Settings").open(&mut open).default_width(430.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Appearance, "🎨 Appearance");
                ui.selectable_value(&mut self.tab, Tab::Playback, "▶ Playback");
                ui.selectable_value(&mut self.tab, Tab::Subtitles, "💬 Subtitles");
                ui.selectable_value(&mut self.tab, Tab::Gestures, "✋ Gestures");
            });
            ui.separator();
            match self.tab {
                Tab::Appearance => {
                    let mut chosen: Option<Theme> = None;
                    egui::ComboBox::from_id_salt("preset").selected_text(format!("Theme: {}", self.settings.theme.name)).show_ui(ui, |ui| {
                        ui.label("Presets");
                        for p in theme::presets() {
                            if ui.selectable_label(self.settings.theme.name == p.name, &p.name).clicked() { chosen = Some(p); }
                        }
                        if !self.settings.custom_themes.is_empty() {
                            ui.separator();
                            ui.label("My themes");
                            for p in &self.settings.custom_themes {
                                if ui.selectable_label(self.settings.theme.name == p.name, &p.name).clicked() { chosen = Some(p.clone()); }
                            }
                        }
                    });
                    if let Some(c) = chosen { self.settings.theme = c; }

                    let t = &mut self.settings.theme;
                    egui::Grid::new("colors").num_columns(2).show(ui, |ui| {
                        for (label, col) in [
                            ("Background", &mut t.background),
                            ("Panels (glass)", &mut t.glass),
                            ("Accent", &mut t.accent),
                            ("Text", &mut t.text),
                            ("Dim text", &mut t.text_dim),
                        ] {
                            ui.label(label);
                            ui.color_edit_button_srgba(col);
                            ui.end_row();
                        }
                    });
                    ui.add(egui::Slider::new(&mut t.glass_opacity, 0.2..=1.0).text("Glass opacity"));
                    ui.add(egui::Slider::new(&mut t.rounding, 0.0..=28.0).text("Corner radius"));
                    ui.add(egui::Slider::new(&mut t.font_scale, 0.8..=1.5).text("Text size"));
                    ui.checkbox(&mut t.frosted, "Frosted edge & deeper shadow");
                    ui.label(egui::RichText::new("Note: egui can't blur the video behind panels; “glass” is a translucent fill.").small().color(th.text_dim));
                    ui.separator();

                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.theme_name_input).hint_text("Name for this theme").desired_width(160.0));
                        if ui.button("💾 Save as my theme").clicked() && !self.theme_name_input.trim().is_empty() {
                            let mut nt = self.settings.theme.clone();
                            nt.name = self.theme_name_input.trim().to_string();
                            self.settings.custom_themes.retain(|c| c.name != nt.name);
                            self.settings.custom_themes.push(nt.clone());
                            self.settings.theme = nt;
                            self.theme_name_input.clear();
                            self.settings.save();
                        }
                    });
                    let cur = self.settings.theme.name.clone();
                    if self.settings.custom_themes.iter().any(|c| c.name == cur) && ui.button("🗑 Delete this custom theme").clicked() {
                        self.settings.custom_themes.retain(|c| c.name != cur);
                        self.settings.theme = Theme::default();
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Export theme…").clicked() {
                            if let Some(f) = rfd::FileDialog::new().set_file_name("theme.json").save_file() {
                                if let Ok(s) = serde_json::to_string_pretty(&self.settings.theme) { let _ = std::fs::write(f, s); }
                            }
                        }
                        if ui.button("Import theme…").clicked() {
                            if let Some(f) = rfd::FileDialog::new().add_filter("Theme", &["json"]).pick_file() {
                                if let Some(t) = std::fs::read_to_string(f).ok().and_then(|s| serde_json::from_str::<Theme>(&s).ok()) {
                                    self.settings.custom_themes.retain(|c| c.name != t.name);
                                    self.settings.custom_themes.push(t.clone());
                                    self.settings.theme = t;
                                }
                            }
                        }
                    });
                }
                Tab::Playback => {
                    ui.add(egui::Slider::new(&mut self.settings.seek_step, 1.0..=60.0).text("Seek step (s)"));
                    ui.add(egui::Slider::new(&mut self.settings.hide_secs, 1.0..=10.0).text("Hide controls after (s)"));
                    ui.checkbox(&mut self.settings.resume, "Resume where I left off");
                    egui::ComboBox::from_id_salt("hwdec").selected_text(format!("Hardware decoding: {}", self.settings.hwdec)).show_ui(ui, |ui| {
                        for h in ["auto-safe", "auto", "no", "vaapi", "nvdec", "d3d11va", "videotoolbox"] {
                            ui.selectable_value(&mut self.settings.hwdec, h.to_string(), h);
                        }
                    });
                    egui::ComboBox::from_id_salt("engine").selected_text(format!("Engine: {}", self.settings.engine)).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.settings.engine, "mpv".to_string(), "mpv (recommended)");
                        ui.selectable_value(&mut self.settings.engine, "vlc".to_string(), "libvlc (needs --features vlc)");
                    });
                    ui.label(egui::RichText::new("Decoder and engine changes apply after restart.").small().color(th.text_dim));
                }
                Tab::Subtitles => {
                    egui::Grid::new("subcol").num_columns(2).show(ui, |ui| {
                        ui.label("Text colour");
                        sub_changed |= ui.color_edit_button_srgba(&mut self.settings.sub_color).changed();
                        ui.end_row();
                        ui.label("Outline colour");
                        sub_changed |= ui.color_edit_button_srgba(&mut self.settings.sub_border).changed();
                        ui.end_row();
                    });
                    sub_changed |= ui.add(egui::Slider::new(&mut self.settings.sub_scale, 0.5..=3.0).text("Size")).changed();
                    ui.horizontal(|ui| {
                        ui.label("Font");
                        sub_changed |= ui.add(egui::TextEdit::singleline(&mut self.settings.sub_font).hint_text("e.g. Noto Sans")).changed();
                    });
                    if ui.button("Reset subtitle style").clicked() {
                        self.settings.sub_color = Color32::WHITE;
                        self.settings.sub_border = Color32::BLACK;
                        self.settings.sub_scale = 1.0;
                        self.settings.sub_font.clear();
                        sub_changed = true;
                    }
                }
                Tab::Gestures => {
                    ui.checkbox(&mut self.settings.gestures, "Enable gestures (mouse or touch)");
                    ui.add(egui::Slider::new(&mut self.settings.gesture_seek_sens, 0.1..=3.0).text("Swipe-seek: seconds per pixel"));
                    ui.separator();
                    for l in [
                        "Drag horizontally → seek (applies on release)",
                        "Drag up/down on the right half → volume",
                        "Drag up/down on the left half → brightness",
                        "Double-click left / right third → −/+ seek step",
                        "Double-click centre → fullscreen",
                        "Press & hold → 2× speed while held",
                        "Scroll → volume · Ctrl+scroll → zoom",
                        "Ctrl/Alt + drag → pan the picture",
                        "Shorts mode (H): swipe up = next, down = previous",
                    ] {
                        ui.label(l);
                    }
                }
            }
        });
        if sub_changed {
            self.apply_sub_style();
        }
        if !open {
            self.show_settings = false;
            self.settings.save();
        }
    }

    // ------------------------------------------------------------------ network
    pub fn network_window(&mut self, ctx: &egui::Context) {
        if !self.show_network {
            return;
        }
        let mut open = true;
        let (mut open_src, mut del, mut enter, mut up) = (None::<Source>, None::<usize>, None::<String>, false);
        let (mut to_play, mut login, mut logout) = (Vec::<(String, String)>::new(), false, false);
        let mut add_server = false;

        egui::Window::new("Network & Jellyfin").open(&mut open).default_size([520.0, 560.0]).show(ctx, |ui| {
            ui.collapsing("Servers (WebDAV · FTP · SMB)", |ui| {
                for (i, s) in self.settings.servers.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.button(format!("🖧 {} ({})", s.name, s.kind.label())).clicked() { open_src = Some(Source::Server(i)); }
                        if ui.small_button("✕").clicked() { del = Some(i); }
                    });
                }
                ui.separator();
                let ns = &mut self.net.new_server;
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut ns.name).hint_text("Name").desired_width(110.0));
                    egui::ComboBox::from_id_salt("kind").selected_text(ns.kind.label()).show_ui(ui, |ui| {
                        for k in [net::Kind::WebDav, net::Kind::Ftp, net::Kind::Smb] {
                            let l = k.label();
                            ui.selectable_value(&mut ns.kind, k, l);
                        }
                    });
                });
                let hint = if ns.kind == net::Kind::WebDav { "https://host/remote.php/dav/files/me" } else { "host or IP" };
                ui.add(egui::TextEdit::singleline(&mut ns.host).hint_text(hint).desired_width(f32::INFINITY));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut ns.port).hint_text("port").desired_width(60.0));
                    ui.add(egui::TextEdit::singleline(&mut ns.root).hint_text("start folder").desired_width(150.0));
                });
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut ns.user).hint_text("user").desired_width(110.0));
                    ui.add(egui::TextEdit::singleline(&mut ns.pass).password(true).hint_text("password").desired_width(110.0));
                });
                if ui.button("➕ Save server").clicked() && !ns.name.trim().is_empty() && !ns.host.trim().is_empty() { add_server = true; }
            });

            ui.collapsing("Jellyfin", |ui| {
                if let Some(j) = &self.settings.jellyfin {
                    ui.label(format!("Signed in as {} @ {}", j.user, j.server));
                    ui.horizontal(|ui| {
                        if ui.button("📚 Browse library").clicked() { open_src = Some(Source::Jellyfin); }
                        if ui.button("Sign out").clicked() { logout = true; }
                    });
                } else {
                    ui.add(egui::TextEdit::singleline(&mut self.net.jf_server).hint_text("http://server:8096").desired_width(f32::INFINITY));
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.net.jf_user).hint_text("user").desired_width(130.0));
                        ui.add(egui::TextEdit::singleline(&mut self.net.jf_pass).password(true).hint_text("password").desired_width(130.0));
                    });
                    if ui.button("Sign in").clicked() { login = true; }
                }
            });
            ui.separator();

            if let Some(Source::Server(i)) = self.net.source {
                if let Some(s) = self.settings.servers.get(i) {
                    if s.kind == net::Kind::Smb {
                        ui.label("SMB: type the path inside the server (share/folder/file.mkv)");
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.net.smb_path).desired_width(300.0));
                            if ui.button("▶ Play").clicked() && !self.net.smb_path.is_empty() {
                                let url = net::smb_url(s, &self.net.smb_path);
                                to_play.push((url, self.net.smb_path.rsplit('/').next().unwrap_or("").to_string()));
                            }
                        });
                    }
                }
            }

            if self.net.source.is_some() {
                ui.horizontal(|ui| {
                    if ui.add_enabled(!self.net.stack.is_empty(), egui::Button::new("⬆ Up")).clicked() { up = true; }
                    if ui.button("➕ Add all files").clicked() {
                        for e in &self.net.entries { if let Some(p) = &e.play { to_play.push((p.clone(), e.name.clone())); } }
                    }
                    if self.net.task.is_some() { ui.spinner(); }
                });
                if let Some(err) = &self.net.error { ui.colored_label(Color32::LIGHT_RED, err); }
                egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
                    for e in &self.net.entries {
                        if e.is_dir {
                            if ui.button(format!("📁 {}", e.name)).clicked() { enter = Some(e.id.clone()); }
                        } else if ui.button(format!("🎬 {}", e.name)).clicked() {
                            if let Some(p) = &e.play { to_play.push((p.clone(), e.name.clone())); }
                        }
                    }
                });
            }
        });

        if add_server {
            let s = self.net.new_server.clone();
            self.settings.servers.push(s);
            self.net.new_server = net::Server::default();
            self.settings.save();
        }
        if let Some(i) = del {
            self.settings.servers.remove(i);
            self.net.source = None;
            self.settings.save();
        }
        if logout {
            self.settings.jellyfin = None;
            self.net.source = None;
            self.settings.save();
        }
        if login {
            let (s, u, p) = (self.net.jf_server.clone(), self.net.jf_user.clone(), self.net.jf_pass.clone());
            self.net.login_task = Some(net::spawn(move || net::jf_login(&s, &u, &p)));
            self.net.error = None;
        }
        if let Some(src) = open_src { self.net_open(src); }
        if let Some(id) = enter { self.net_enter(id); }
        if up { self.net_up(); }
        if !to_play.is_empty() { self.enqueue_urls(to_play); }
        if !open { self.show_network = false; }
    }

    // ------------------------------------------------------------------ share
    pub fn share_window(&mut self, ctx: &egui::Context, th: &Theme) {
        if !self.show_share {
            return;
        }
        let mut open = true;
        let (mut start, mut stop) = (false, false);
        egui::Window::new("Share to nearby devices").open(&mut open).default_width(340.0).show(ctx, |ui| {
            match &self.share {
                None => {
                    ui.label("Serve a folder on your Wi-Fi. Phones, tablets and TVs open the link (or scan the QR) and stream or download.");
                    if ui.button("📁 Choose folder & start sharing").clicked() { start = true; }
                }
                Some(s) => {
                    ui.label(format!("Sharing: {}", s.dir.display()));
                    ui.add(egui::TextEdit::singleline(&mut s.url.clone()).desired_width(f32::INFINITY));
                    let n = s.qr.len();
                    let size = 220.0;
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
                    let painter = ui.painter_at(rect);
                    painter.rect_filled(rect, 8.0, Color32::WHITE);
                    let cell = size / (n as f32 + 4.0);
                    for (y, row) in s.qr.iter().enumerate() {
                        for (x, dark) in row.iter().enumerate() {
                            if *dark {
                                let p = rect.min + egui::vec2((x as f32 + 2.0) * cell, (y as f32 + 2.0) * cell);
                                painter.rect_filled(egui::Rect::from_min_size(p, egui::vec2(cell + 0.5, cell + 0.5)), 0.0, Color32::BLACK);
                            }
                        }
                    }
                    ui.label(egui::RichText::new("Anyone on this network can open this link while sharing is on.").small().color(th.text_dim));
                    if ui.button("⏹ Stop sharing").clicked() { stop = true; }
                }
            }
        });
        if start {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                match share::start(dir) {
                    Ok(s) => self.share = Some(s),
                    Err(e) => self.say(format!("Share failed: {e}")),
                }
            }
        }
        if stop { self.share = None; }
        if !open { self.show_share = false; }
    }

    // ------------------------------------------------------------------ info
    pub fn info_window(&mut self, ctx: &egui::Context) {
        if !self.show_info {
            return;
        }
        let rows = self.player.info();
        let mut open = true;
        egui::Window::new("Media info").open(&mut open).default_width(420.0).show(ctx, |ui| {
            if rows.is_empty() { ui.label("Nothing playing."); }
            egui::Grid::new("info").num_columns(2).striped(true).show(ui, |ui| {
                for (k, v) in rows {
                    ui.label(egui::RichText::new(k).color(self.settings.theme.text_dim));
                    ui.add(egui::Label::new(v).wrap());
                    ui.end_row();
                }
            });
            ui.label(format!("Position {} · Engine {}", fmt_time(self.player.position()), self.player.name()));
        });
        if !open { self.show_info = false; }
    }

    // ------------------------------------------------------------------ URL
    pub fn url_window(&mut self, ctx: &egui::Context) {
        if !self.show_url {
            return;
        }
        let mut open = true;
        let mut play = None::<String>;
        egui::Window::new("Open URL").open(&mut open).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.url_input).desired_width(440.0).hint_text("http(s), rtsp, hls, smb, ftp… (yt-dlp links work if yt-dlp is installed)"));
            if ui.button("▶ Play").clicked() && !self.url_input.trim().is_empty() {
                play = Some(self.url_input.trim().to_string());
            }
        });
        if let Some(u) = play {
            self.playlist.items.push(u.clone());
            self.playlist.current = Some(self.playlist.items.len() - 1);
            self.start(u);
            self.url_input.clear();
            self.show_url = false;
        }
        if !open { self.show_url = false; }
        let _ = Playlist::default;
    }
}
