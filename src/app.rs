use crate::{
    backend::{MpvBackend, PlayerBackend, TrackKind},
    history::History,
    net::{self, Entry, JfSession, Server, Task},
    playlist::{Playlist, Repeat},
    settings::Settings,
    share::Share,
    theme::{self, Theme},
};
use eframe::egui_glow;
use egui::{Color32, Pos2, Vec2};
use libmpv2::render::{OpenGLInitParams, RenderContext, RenderParam, RenderParamApiType};
use std::{
    ffi::{c_void, CString},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Wraps eframe's GL loader so mpv can resolve GL functions.
pub struct GlLoader(&'static dyn Fn(&std::ffi::CStr) -> *const c_void);

fn get_proc_address(l: &GlLoader, name: &str) -> *mut c_void {
    let c = CString::new(name).unwrap();
    (l.0)(&c) as *mut c_void
}

/// mpv's render context is only ever used from the GL/UI thread (egui paint callback),
/// but holds a raw pointer, so we assert Send/Sync for the callback closure.
pub struct SendCtx(pub RenderContext);
unsafe impl Send for SendCtx {}

pub const EQ_NAMES: [&str; 5] = ["brightness", "contrast", "saturation", "gamma", "hue"];
pub const ASPECTS: [&str; 6] = ["Auto", "16:9", "4:3", "21:9", "1:1", "Stretch"];

/// UI → player intents, collected while drawing and applied afterwards.
pub enum Action {
    TogglePause,
    Seek(f64),
    SeekRel(f64),
    Volume(f32),
    ToggleMute,
    Speed(f64),
    ToggleLoopFile,
    Audio(i64),
    Sub(Option<i64>),
    SubAdd,
    FrameStep,
    Screenshot,
    OpenFiles,
    OpenFolder,
    Next,
    Prev,
    PlayIndex(usize),
    RemoveIndex(usize),
    ClearPlaylist,
    ToggleShuffle,
    CycleRepeat,
    SavePlaylist,
    SortPlaylist,
    Fullscreen,
    Eq(usize, i64),
    Aspect(usize),
    Rotate,
    Flip(bool),
    Zoom(f64),
    Pan(f64, f64),
    ResetView,
    AbLoop,
    Chapter(f64),
    Sleep(Option<u64>),
    ToggleMini,
    ToggleShorts,
    AudioDelay(f64),
    SubDelay(f64),
    ToneMapping(bool),
}

#[derive(Clone, Copy, PartialEq)]
enum GMode {
    Seek,
    Volume,
    Brightness,
    Swipe,
    Pan,
}

struct Gesture {
    mode: Option<GMode>,
    start_pos: f64,
    start_vol: f32,
    start_bri: i64,
    acc: Vec2,
    seek_to: f64,
    start_pt: Pos2,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Server(usize),
    Jellyfin,
}

#[derive(Default)]
pub struct NetState {
    pub source: Option<Source>,
    pub current: String,
    pub stack: Vec<String>,
    pub entries: Vec<Entry>,
    pub task: Option<Task<Vec<Entry>>>,
    pub login_task: Option<Task<JfSession>>,
    pub error: Option<String>,
    pub new_server: Server,
    pub jf_server: String,
    pub jf_user: String,
    pub jf_pass: String,
    pub smb_path: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Appearance,
    Playback,
    Subtitles,
    Gestures,
}

pub struct App {
    pub player: Box<dyn PlayerBackend>,
    pub render: Option<Arc<Mutex<SendCtx>>>,
    pub settings: Settings,
    pub history: History,
    pub playlist: Playlist,
    applied_theme: Option<Theme>,

    pub show_playlist: bool,
    pub show_settings: bool,
    pub show_network: bool,
    pub show_share: bool,
    pub show_info: bool,
    pub show_url: bool,
    pub tab: Tab,

    last_activity: Instant,
    last_save: Instant,
    pending_seek: Option<f64>,
    pub volume: f32,
    pub muted: bool,
    pub speed: f64,
    pub loop_file: bool,
    pub sub_delay: f64,
    pub audio_delay: f64,
    pub tone_map: bool,
    pub eq: [i64; 5],
    pub aspect: usize,
    pub rotate: i64,
    pub zoom: f64,
    pub pan: (f64, f64),
    pub ab_state: u8,
    pub mini: bool,
    pub shorts: bool,
    pub sleep_deadline: Option<Instant>,

    gesture: Option<Gesture>,
    press_start: Option<Instant>,
    boost: bool,

    pub url_input: String,
    pub playlist_filter: String,
    pub theme_name_input: String,
    pub toast: Option<(String, Instant)>,
    pub net: NetState,
    pub share: Option<Share>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Vec<PathBuf>) -> Self {
        let settings = Settings::load();
        theme::apply(&cc.egui_ctx, &settings.theme);

        let render;
        let mut player: Box<dyn PlayerBackend>;
        #[cfg(feature = "vlc")]
        let use_vlc = settings.engine == "vlc";
        #[cfg(not(feature = "vlc"))]
        let use_vlc = false;

        if use_vlc {
            #[cfg(feature = "vlc")]
            {
                player = Box::new(crate::vlc::VlcBackend::new().expect("libvlc not found"));
                render = None;
            }
            #[cfg(not(feature = "vlc"))]
            {
                unreachable!()
            }
        } else {
            let mut mpv = MpvBackend::new(&settings.hwdec).expect("libmpv not found/initialised");
            let gpa = cc.get_proc_address.expect("needs the glow renderer");
            // SAFETY: eframe keeps the loader alive for the whole app lifetime.
            let gpa: &'static dyn Fn(&std::ffi::CStr) -> *const c_void = unsafe { std::mem::transmute(gpa) };
            let mut rc = RenderContext::new(
                unsafe { mpv.mpv.ctx.as_mut() },
                [
                    RenderParam::ApiType(RenderParamApiType::OpenGl),
                    RenderParam::InitParams(OpenGLInitParams { get_proc_address, ctx: GlLoader(gpa) }),
                ],
            )
            .expect("mpv render context");
            let ctx = cc.egui_ctx.clone();
            rc.set_update_callback(move || ctx.request_repaint());
            render = Some(Arc::new(Mutex::new(SendCtx(rc))));
            player = Box::new(mpv);
        }

        let volume = settings.volume;
        let _ = player.set_volume(volume as i64);
        let mut app = Self {
            player,
            render,
            history: History::load(),
            playlist: Playlist::default(),
            applied_theme: Some(settings.theme.clone()),
            show_playlist: false,
            show_settings: false,
            show_network: false,
            show_share: false,
            show_info: false,
            show_url: false,
            tab: Tab::Appearance,
            last_activity: Instant::now(),
            last_save: Instant::now(),
            pending_seek: None,
            volume,
            muted: false,
            speed: 1.0,
            loop_file: false,
            sub_delay: 0.0,
            audio_delay: 0.0,
            tone_map: true,
            eq: [0; 5],
            aspect: 0,
            rotate: 0,
            zoom: 0.0,
            pan: (0.0, 0.0),
            ab_state: 0,
            mini: false,
            shorts: false,
            sleep_deadline: None,
            gesture: None,
            press_start: None,
            boost: false,
            url_input: String::new(),
            playlist_filter: String::new(),
            theme_name_input: String::new(),
            toast: None,
            net: NetState::default(),
            share: None,
            settings,
        };
        let _ = app.player.set_opt("tone-mapping", "bt.2390");
        app.apply_sub_style();
        for a in args {
            app.playlist.add_path(&a);
        }
        if !app.playlist.items.is_empty() {
            app.play_index(0);
        }
        app
    }

    pub fn say(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    pub fn apply_sub_style(&mut self) {
        let s = &self.settings;
        let _ = self.player.set_opt("sub-color", &Theme::hex(s.sub_color));
        let _ = self.player.set_opt("sub-border-color", &Theme::hex(s.sub_border));
        if !s.sub_font.is_empty() {
            let _ = self.player.set_opt("sub-font", &s.sub_font.clone());
        }
        let _ = self.player.set_opt("sub-scale", &s.sub_scale.to_string());
    }

    fn remember_current(&mut self) {
        if let Some(p) = self.player.current_path() {
            self.history.update(&p, self.player.position(), self.player.duration());
        }
    }

    pub fn start(&mut self, item: String) {
        self.remember_current();
        self.pending_seek = if self.settings.resume { self.history.resume_point(&item) } else { None };
        if let Err(e) = self.player.load(&item) {
            self.say(format!("Could not open: {e}"));
        }
        let _ = self.player.set_paused(false);
        self.ab_state = 0;
    }

    pub fn play_index(&mut self, i: usize) {
        if let Some(item) = self.playlist.play_index(i) {
            self.start(item);
        }
    }

    pub fn enqueue(&mut self, paths: Vec<PathBuf>) {
        let first_new = self.playlist.items.len();
        let idle = self.playlist.current.is_none();
        for p in paths {
            self.playlist.add_path(&p);
        }
        if self.playlist.items.len() > first_new && idle {
            self.play_index(first_new);
        }
    }

    pub fn enqueue_urls(&mut self, items: Vec<(String, String)>) {
        let first_new = self.playlist.items.len();
        let idle = self.playlist.current.is_none();
        for (url, name) in items {
            self.playlist.add_named(url, name);
        }
        if self.playlist.items.len() > first_new && idle {
            self.play_index(first_new);
        }
    }

    // ---------------------------------------------------------------- network
    pub fn net_load(&mut self, id: String) {
        self.net.error = None;
        match self.net.source {
            Some(Source::Server(i)) => {
                if let Some(s) = self.settings.servers.get(i).cloned() {
                    let id2 = id.clone();
                    self.net.task = Some(net::spawn(move || net::list_server(&s, &id2)));
                }
            }
            Some(Source::Jellyfin) => {
                if let Some(j) = self.settings.jellyfin.clone() {
                    let id2 = id.clone();
                    self.net.task = Some(net::spawn(move || net::jf_list(&j, &id2)));
                }
            }
            None => {}
        }
        self.net.current = id;
    }

    pub fn net_open(&mut self, src: Source) {
        let start = match src {
            Source::Server(i) => self.settings.servers.get(i).map(net::start_id).unwrap_or_default(),
            Source::Jellyfin => String::new(),
        };
        self.net.source = Some(src);
        self.net.stack.clear();
        self.net.entries.clear();
        self.net_load(start);
    }

    pub fn net_enter(&mut self, id: String) {
        let cur = self.net.current.clone();
        self.net.stack.push(cur);
        self.net_load(id);
    }

    pub fn net_up(&mut self) {
        if let Some(prev) = self.net.stack.pop() {
            self.net_load(prev);
        }
    }

    fn poll_tasks(&mut self) {
        if let Some(r) = self.net.task.as_ref().and_then(|t| t.poll()) {
            self.net.task = None;
            match r {
                Ok(v) => self.net.entries = v,
                Err(e) => self.net.error = Some(e),
            }
        }
        if let Some(r) = self.net.login_task.as_ref().and_then(|t| t.poll()) {
            self.net.login_task = None;
            match r {
                Ok(s) => {
                    self.settings.jellyfin = Some(s);
                    self.settings.save();
                    self.net_open(Source::Jellyfin);
                }
                Err(e) => self.net.error = Some(e),
            }
        }
    }

    // ---------------------------------------------------------------- actions
    fn apply(&mut self, ctx: &egui::Context, a: Action) {
        match a {
            Action::TogglePause => {
                let p = self.player.paused();
                let _ = self.player.set_paused(!p);
            }
            Action::Seek(s) => {
                let _ = self.player.seek_abs(s);
            }
            Action::SeekRel(d) => {
                let t = (self.player.position() + d).clamp(0.0, self.player.duration().max(0.0));
                let _ = self.player.seek_abs(t);
            }
            Action::Volume(v) => {
                self.volume = v;
                self.settings.volume = v;
                let _ = self.player.set_volume(v as i64);
            }
            Action::ToggleMute => {
                self.muted = !self.muted;
                let _ = self.player.set_mute(self.muted);
            }
            Action::Speed(s) => {
                self.speed = s;
                let _ = self.player.set_speed(s);
            }
            Action::ToggleLoopFile => {
                self.loop_file = !self.loop_file;
                let _ = self.player.set_opt("loop-file", if self.loop_file { "inf" } else { "no" });
            }
            Action::Audio(id) => {
                let _ = self.player.select_audio(id);
            }
            Action::Sub(id) => {
                let _ = self.player.select_sub(id);
            }
            Action::SubAdd => {
                if let Some(f) = rfd::FileDialog::new().add_filter("Subtitles", &["srt", "ass", "ssa", "vtt", "sub"]).pick_file() {
                    let _ = self.player.add_subtitle(&f.to_string_lossy());
                }
            }
            Action::FrameStep => {
                let _ = self.player.frame_step();
            }
            Action::Screenshot => {
                let _ = self.player.screenshot();
                self.say("Screenshot saved to Pictures");
            }
            Action::OpenFiles => {
                if let Some(files) = rfd::FileDialog::new().pick_files() {
                    self.enqueue(files);
                }
            }
            Action::OpenFolder => {
                if let Some(d) = rfd::FileDialog::new().pick_folder() {
                    self.enqueue(vec![d]);
                }
            }
            Action::Next => {
                if let Some(i) = self.playlist.next() {
                    self.start(i);
                }
            }
            Action::Prev => {
                if self.player.position() > 5.0 {
                    let _ = self.player.seek_abs(0.0);
                } else if let Some(i) = self.playlist.prev() {
                    self.start(i);
                }
            }
            Action::PlayIndex(i) => self.play_index(i),
            Action::RemoveIndex(i) => self.playlist.remove(i),
            Action::ClearPlaylist => self.playlist.clear(),
            Action::ToggleShuffle => self.playlist.shuffle = !self.playlist.shuffle,
            Action::SortPlaylist => self.playlist.sort_by_name(),
            Action::CycleRepeat => {
                self.playlist.repeat = match self.playlist.repeat {
                    Repeat::Off => Repeat::All,
                    Repeat::All => Repeat::One,
                    Repeat::One => Repeat::Off,
                }
            }
            Action::SavePlaylist => {
                if let Some(f) = rfd::FileDialog::new().set_file_name("playlist.m3u8").save_file() {
                    let _ = self.playlist.save_m3u(&f);
                }
            }
            Action::Fullscreen => {
                let fs = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fs));
            }
            Action::Eq(i, v) => {
                self.eq[i] = v.clamp(-100, 100);
                let _ = self.player.set_opt(EQ_NAMES[i], &self.eq[i].to_string());
            }
            Action::Aspect(i) => {
                self.aspect = i;
                let _ = self.player.set_opt("keepaspect", if i == 5 { "no" } else { "yes" });
                let _ = self.player.set_opt("video-aspect-override", if i == 0 || i == 5 { "-1" } else { ASPECTS[i] });
            }
            Action::Rotate => {
                self.rotate = (self.rotate + 90) % 360;
                let _ = self.player.set_opt("video-rotate", &self.rotate.to_string());
            }
            Action::Flip(h) => {
                let _ = self.player.command("vf", &["toggle", if h { "hflip" } else { "vflip" }]);
            }
            Action::Zoom(d) => {
                self.zoom = (self.zoom + d).clamp(-1.0, 3.0);
                let _ = self.player.set_opt("video-zoom", &self.zoom.to_string());
            }
            Action::Pan(dx, dy) => {
                self.pan = ((self.pan.0 + dx).clamp(-2.0, 2.0), (self.pan.1 + dy).clamp(-2.0, 2.0));
                let _ = self.player.set_opt("video-pan-x", &self.pan.0.to_string());
                let _ = self.player.set_opt("video-pan-y", &self.pan.1.to_string());
            }
            Action::ResetView => {
                self.zoom = 0.0;
                self.pan = (0.0, 0.0);
                self.rotate = 0;
                for (k, v) in [("video-zoom", "0"), ("video-pan-x", "0"), ("video-pan-y", "0"), ("video-rotate", "0")] {
                    let _ = self.player.set_opt(k, v);
                }
            }
            Action::AbLoop => {
                let _ = self.player.command("ab-loop", &[]);
                self.ab_state = (self.ab_state + 1) % 3;
                let m = ["A–B loop off", "Loop start (A) set", "A–B loop on"][self.ab_state as usize];
                self.say(m);
            }
            Action::Chapter(t) => {
                let _ = self.player.seek_abs(t);
            }
            Action::Sleep(m) => {
                self.sleep_deadline = m.map(|m| Instant::now() + Duration::from_secs(m * 60));
                self.say(match m {
                    Some(m) => format!("Sleep timer: {m} min"),
                    None => "Sleep timer off".into(),
                });
            }
            Action::ToggleMini => {
                self.mini = !self.mini;
                if self.mini {
                    self.show_playlist = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(420.0, 250.0)));
                    ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
                } else {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1100.0, 650.0)));
                    ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
                }
            }
            Action::ToggleShorts => {
                self.shorts = !self.shorts;
                let _ = self.player.set_opt("panscan", if self.shorts { "1.0" } else { "0.0" });
                self.say(if self.shorts { "Shorts mode: swipe up/down for next/previous" } else { "Shorts mode off" });
            }
            Action::AudioDelay(d) => {
                self.audio_delay = d;
                let _ = self.player.set_opt("audio-delay", &d.to_string());
            }
            Action::SubDelay(d) => {
                self.sub_delay = d;
                let _ = self.player.set_opt("sub-delay", &d.to_string());
            }
            Action::ToneMapping(on) => {
                self.tone_map = on;
                let _ = self.player.set_opt("tone-mapping", if on { "bt.2390" } else { "clip" });
            }
        }
    }
}

pub fn fmt_time(t: f64) -> String {
    let s = t.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

pub fn icon_btn(ui: &mut egui::Ui, text: &str, tip: &str) -> bool {
    ui.add(egui::Button::new(egui::RichText::new(text).size(18.0))).on_hover_text(tip).clicked()
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut actions: Vec<Action> = Vec::new();

        // theme changes apply live
        if self.applied_theme.as_ref() != Some(&self.settings.theme) {
            theme::apply(ctx, &self.settings.theme);
            self.applied_theme = Some(self.settings.theme.clone());
        }
        let th = self.settings.theme.clone();
        self.poll_tasks();

        // ---- input -------------------------------------------------------------
        if ctx.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.any_pressed() || i.key_pressed(egui::Key::Space)) {
            self.last_activity = Instant::now();
        }
        let step = self.settings.seek_step;
        ctx.input(|i| {
            use egui::Key::*;
            let sh = i.modifiers.shift;
            if i.key_pressed(Space) { actions.push(Action::TogglePause); }
            if i.key_pressed(ArrowRight) { actions.push(Action::SeekRel(if sh { step * 6.0 } else { step })); }
            if i.key_pressed(ArrowLeft) { actions.push(Action::SeekRel(if sh { -step * 6.0 } else { -step })); }
            if i.key_pressed(ArrowUp) { actions.push(Action::Volume((self.volume + 5.0).min(130.0))); }
            if i.key_pressed(ArrowDown) { actions.push(Action::Volume((self.volume - 5.0).max(0.0))); }
            if i.key_pressed(M) { actions.push(Action::ToggleMute); }
            if i.key_pressed(F) { actions.push(Action::Fullscreen); }
            if i.key_pressed(P) { self.show_playlist = !self.show_playlist; }
            if i.key_pressed(N) { actions.push(Action::Next); }
            if i.key_pressed(B) { actions.push(Action::Prev); }
            if i.key_pressed(Period) { actions.push(Action::FrameStep); }
            if i.key_pressed(S) { actions.push(Action::Screenshot); }
            if i.key_pressed(OpenBracket) { actions.push(Action::Speed((self.speed - 0.25).max(0.25))); }
            if i.key_pressed(CloseBracket) { actions.push(Action::Speed((self.speed + 0.25).min(4.0))); }
            if i.key_pressed(L) { actions.push(Action::AbLoop); }
            if i.key_pressed(R) { actions.push(Action::ResetView); }
            if i.key_pressed(I) { actions.push(Action::ToggleMini); }
            if i.key_pressed(H) { actions.push(Action::ToggleShorts); }
            if i.key_pressed(Equals) { actions.push(Action::Zoom(0.1)); }
            if i.key_pressed(Minus) { actions.push(Action::Zoom(-0.1)); }
            if i.key_pressed(Escape) && i.viewport().fullscreen.unwrap_or(false) { actions.push(Action::Fullscreen); }
        });
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            self.enqueue(dropped);
        }

        // ---- playback bookkeeping ---------------------------------------------
        if let Some(t) = self.pending_seek {
            if self.player.duration() > 0.0 {
                let _ = self.player.seek_abs(t);
                self.pending_seek = None;
            }
        }
        if self.player.eof_reached() && self.pending_seek.is_none() {
            self.remember_current();
            if let Some(i) = self.playlist.next() {
                self.start(i);
            }
        }
        if let Some(d) = self.sleep_deadline {
            if Instant::now() >= d {
                let _ = self.player.set_paused(true);
                self.sleep_deadline = None;
                self.say("Sleep timer: paused");
            }
        }
        if self.last_save.elapsed() > Duration::from_secs(5) {
            self.remember_current();
            self.history.save();
            self.settings.save();
            self.last_save = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_millis(250));

        let paused = self.player.paused();
        let controls_visible = self.last_activity.elapsed() < Duration::from_secs_f32(self.settings.hide_secs.max(0.5)) || paused;
        if !controls_visible {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
        let (pos, dur) = (self.player.position(), self.player.duration());
        let title = self
            .player
            .media_title()
            .or_else(|| self.player.current_path().map(|p| Playlist::file_name(&p)))
            .unwrap_or_else(|| "Drop a video here, or press 📂".into());
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{title} — REX-rs")));

        // ---- side panels -------------------------------------------------------
        self.playlist_panel(ctx, &th, &mut actions);

        // ---- video surface + gestures -----------------------------------------
        let mut hud: Option<String> = None;
        egui::CentralPanel::default().frame(egui::Frame::none().fill(th.background)).show(ctx, |ui| {
            let rect = ui.max_rect();
            if let Some(render) = self.render.clone() {
                let cb = egui::PaintCallback {
                    rect,
                    callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                        let fbo = painter.intermediate_fbo().map(|f| f.0.get() as i32).unwrap_or(0);
                        let vp = info.viewport_in_pixels();
                        if let Ok(r) = render.lock() {
                            let _ = r.0.render::<GlLoader>(fbo, vp.width_px, vp.height_px, true);
                        }
                    })),
                };
                ui.painter().add(cb);
            } else {
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Video plays in the libvlc window — this window is the remote control", egui::FontId::proportional(16.0), th.text_dim);
            }

            let resp = ui.interact(rect, ui.id().with("video"), egui::Sense::click_and_drag());

            // scroll: volume, Ctrl+scroll: zoom
            if resp.hovered() {
                let (sy, ctrl) = ctx.input(|i| (i.raw_scroll_delta.y, i.modifiers.ctrl));
                if sy != 0.0 {
                    if ctrl { actions.push(Action::Zoom(sy as f64 * 0.003)); }
                    else { actions.push(Action::Volume((self.volume + sy.signum() * 3.0).clamp(0.0, 130.0))); hud = Some(format!("Volume {:.0}%", self.volume)); }
                }
            }

            // long-press = 2× speed while held
            let down = resp.is_pointer_button_down_on() && !resp.dragged();
            let mut swallow = false;
            if down {
                let t0 = *self.press_start.get_or_insert_with(Instant::now);
                if t0.elapsed() > Duration::from_millis(600) && !self.boost {
                    self.boost = true;
                    let _ = self.player.set_speed(2.0);
                }
                ctx.request_repaint();
            } else if self.press_start.is_some() {
                if self.boost {
                    let _ = self.player.set_speed(self.speed);
                    self.boost = false;
                    swallow = true;
                }
                self.press_start = None;
            }

            if self.settings.gestures {
                if resp.drag_started() {
                    self.gesture = Some(Gesture {
                        mode: None, start_pos: pos, start_vol: self.volume, start_bri: self.eq[0], acc: Vec2::ZERO, seek_to: pos,
                        start_pt: resp.interact_pointer_pos().unwrap_or(rect.center()),
                    });
                }
                if resp.dragged() {
                    let d = resp.drag_delta();
                    let panmod = ctx.input(|i| i.modifiers.ctrl || i.modifiers.alt);
                    let sens = self.settings.gesture_seek_sens as f64;
                    let shorts = self.shorts;
                    if let Some(g) = self.gesture.as_mut() {
                        g.acc += d;
                        if g.mode.is_none() && g.acc.length() > 12.0 {
                            g.mode = Some(if panmod { GMode::Pan }
                                else if shorts && g.acc.y.abs() > g.acc.x.abs() { GMode::Swipe }
                                else if g.acc.x.abs() > g.acc.y.abs() { GMode::Seek }
                                else if g.start_pt.x < rect.center().x { GMode::Brightness }
                                else { GMode::Volume });
                        }
                        match g.mode {
                            Some(GMode::Seek) => {
                                g.seek_to = (g.start_pos + g.acc.x as f64 * sens).clamp(0.0, dur.max(0.0));
                                hud = Some(format!("{} → {}", fmt_time(g.start_pos), fmt_time(g.seek_to)));
                            }
                            Some(GMode::Volume) => {
                                let v = (g.start_vol - g.acc.y * 0.25).clamp(0.0, 130.0);
                                actions.push(Action::Volume(v));
                                hud = Some(format!("Volume {v:.0}%"));
                            }
                            Some(GMode::Brightness) => {
                                let b = (g.start_bri as f32 - g.acc.y * 0.3).clamp(-100.0, 100.0) as i64;
                                actions.push(Action::Eq(0, b));
                                hud = Some(format!("Brightness {b}"));
                            }
                            Some(GMode::Pan) => actions.push(Action::Pan(d.x as f64 / rect.width() as f64, d.y as f64 / rect.height() as f64)),
                            Some(GMode::Swipe) | None => {}
                        }
                    }
                }
                if resp.drag_stopped() {
                    if let Some(g) = self.gesture.take() {
                        match g.mode {
                            Some(GMode::Seek) => actions.push(Action::Seek(g.seek_to)),
                            Some(GMode::Swipe) if g.acc.y < -80.0 => actions.push(Action::Next),
                            Some(GMode::Swipe) if g.acc.y > 80.0 => actions.push(Action::Prev),
                            _ => {}
                        }
                    }
                }
            }

            if resp.double_clicked() {
                // the first click of the double-click already toggled pause: undo it
                actions.push(Action::TogglePause);
                let fx = resp.interact_pointer_pos().map(|p| (p.x - rect.left()) / rect.width()).unwrap_or(0.5);
                if fx < 0.33 { actions.push(Action::SeekRel(-step)); hud = Some(format!("−{step:.0}s")); }
                else if fx > 0.66 { actions.push(Action::SeekRel(step)); hud = Some(format!("+{step:.0}s")); }
                else { actions.push(Action::Fullscreen); }
            } else if resp.clicked() && !swallow {
                actions.push(Action::TogglePause);
            }

            if controls_visible && !self.shorts {
                ui.painter().text(rect.left_top() + egui::vec2(20.0, 16.0), egui::Align2::LEFT_TOP, &title, egui::FontId::proportional(18.0), Color32::from_white_alpha(225));
            }
            if self.boost {
                ui.painter().text(rect.center_top() + egui::vec2(0.0, 24.0), egui::Align2::CENTER_TOP, "⏩ 2×", egui::FontId::proportional(22.0), th.accent);
            }
        });
        if let Some(h) = hud {
            self.say(h);
        }

        // ---- control bar -------------------------------------------------------
        if controls_visible {
            self.control_bar(ctx, &th, pos, dur, paused, &mut actions);
        }

        // ---- floating windows --------------------------------------------------
        self.settings_window(ctx, &th, &mut actions);
        self.network_window(ctx);
        self.share_window(ctx, &th);
        self.info_window(ctx);
        self.url_window(ctx);

        // ---- toast ---------------------------------------------------------------
        if let Some((msg, t)) = &self.toast {
            if t.elapsed() < Duration::from_millis(1800) {
                egui::Area::new(egui::Id::new("toast")).anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]).show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).fill(th.glass_fill()).show(ui, |ui| ui.label(msg));
                });
            } else {
                self.toast = None;
            }
        }

        for a in actions {
            self.apply(ctx, a);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.remember_current();
        self.history.save();
        self.settings.save();
    }
}

impl App {
    fn control_bar(&mut self, ctx: &egui::Context, th: &Theme, pos: f64, dur: f64, paused: bool, actions: &mut Vec<Action>) {
        let audio = self.player.tracks(TrackKind::Audio);
        let subs = self.player.tracks(TrackKind::Sub);
        let chapters = self.player.chapters();
        let width = (ctx.screen_rect().width() - 32.0).clamp(280.0, 880.0);
        let off = if self.show_playlist && !self.mini { -165.0 } else { 0.0 };
        let _ = th;

        egui::Window::new("controls")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_BOTTOM, [off, if self.mini { -8.0 } else { -24.0 }])
            .fixed_size([width, 0.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(fmt_time(pos)).color(th.text_dim));
                    let mut p = pos as f32;
                    ui.spacing_mut().slider_width = (ui.available_width() - 70.0).max(50.0);
                    if ui.add(egui::Slider::new(&mut p, 0.0..=dur.max(1.0) as f32).show_value(false)).changed() {
                        actions.push(Action::Seek(p as f64));
                    }
                    ui.label(egui::RichText::new(fmt_time(dur)).color(th.text_dim));
                });

                if self.mini {
                    ui.horizontal(|ui| {
                        if icon_btn(ui, "⏮", "Previous") { actions.push(Action::Prev); }
                        if icon_btn(ui, if paused { "▶" } else { "⏸" }, "Play / pause") { actions.push(Action::TogglePause); }
                        if icon_btn(ui, "⏭", "Next") { actions.push(Action::Next); }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_btn(ui, "⤢", "Exit mini player (I)") { actions.push(Action::ToggleMini); }
                        });
                    });
                    return;
                }

                ui.horizontal_wrapped(|ui| {
                    ui.menu_button(egui::RichText::new("📂").size(18.0), |ui| {
                        if ui.button("Open files…").clicked() { actions.push(Action::OpenFiles); ui.close_menu(); }
                        if ui.button("Open folder…").clicked() { actions.push(Action::OpenFolder); ui.close_menu(); }
                        if ui.button("Open URL…").clicked() { self.show_url = true; ui.close_menu(); }
                        if ui.button("Network / Jellyfin…").clicked() { self.show_network = true; ui.close_menu(); }
                        if ui.button("Share to nearby devices…").clicked() { self.show_share = true; ui.close_menu(); }
                    });
                    if icon_btn(ui, "⏮", "Previous (B)") { actions.push(Action::Prev); }
                    if icon_btn(ui, "⏪", "Back (←)") { actions.push(Action::SeekRel(-self.settings.seek_step)); }
                    if ui.add(egui::Button::new(egui::RichText::new(if paused { "▶" } else { "⏸" }).size(26.0)).min_size(egui::vec2(48.0, 40.0))).clicked() {
                        actions.push(Action::TogglePause);
                    }
                    if icon_btn(ui, "⏩", "Forward (→)") { actions.push(Action::SeekRel(self.settings.seek_step)); }
                    if icon_btn(ui, "⏭", "Next (N)") { actions.push(Action::Next); }
                    if icon_btn(ui, "⏯", "Frame step (.)") { actions.push(Action::FrameStep); }
                    if icon_btn(ui, "🔁", "A–B loop (L)") { actions.push(Action::AbLoop); }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_btn(ui, "⛶", "Fullscreen (F)") { actions.push(Action::Fullscreen); }
                        if icon_btn(ui, "▫", "Mini player (I)") { actions.push(Action::ToggleMini); }
                        if icon_btn(ui, "☰", "Playlist (P)") { self.show_playlist = !self.show_playlist; }
                        self.more_menu(ui, actions);

                        ui.menu_button(egui::RichText::new("💬").size(18.0), |ui| {
                            if ui.selectable_label(!subs.iter().any(|t| t.selected), "Off").clicked() { actions.push(Action::Sub(None)); ui.close_menu(); }
                            for t in &subs {
                                if ui.selectable_label(t.selected, &t.label).clicked() { actions.push(Action::Sub(Some(t.id))); ui.close_menu(); }
                            }
                            ui.separator();
                            if ui.button("Load subtitle file…").clicked() { actions.push(Action::SubAdd); ui.close_menu(); }
                            ui.label("Delay (s)");
                            let mut d = self.sub_delay as f32;
                            if ui.add(egui::Slider::new(&mut d, -10.0..=10.0)).changed() { actions.push(Action::SubDelay(d as f64)); }
                            if ui.button("Subtitle style…").clicked() { self.tab = Tab::Subtitles; self.show_settings = true; ui.close_menu(); }
                        });
                        ui.menu_button(egui::RichText::new("🎧").size(18.0), |ui| {
                            if audio.is_empty() { ui.label("No audio tracks"); }
                            for t in &audio {
                                if ui.selectable_label(t.selected, &t.label).clicked() { actions.push(Action::Audio(t.id)); ui.close_menu(); }
                            }
                            ui.separator();
                            ui.label("Audio delay (s)");
                            let mut d = self.audio_delay as f32;
                            if ui.add(egui::Slider::new(&mut d, -5.0..=5.0)).changed() { actions.push(Action::AudioDelay(d as f64)); }
                        });
                        if !chapters.is_empty() {
                            ui.menu_button(egui::RichText::new("📑").size(18.0), |ui| {
                                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                                    for (name, t) in &chapters {
                                        if ui.button(format!("{}  {name}", fmt_time(*t))).clicked() { actions.push(Action::Chapter(*t)); ui.close_menu(); }
                                    }
                                });
                            });
                        }
                        let mut v = self.volume;
                        ui.spacing_mut().slider_width = 90.0;
                        if ui.add(egui::Slider::new(&mut v, 0.0..=130.0).show_value(false)).changed() { actions.push(Action::Volume(v)); }
                        let vi = if self.muted || self.volume == 0.0 { "🔇" } else if self.volume < 50.0 { "🔉" } else { "🔊" };
                        if icon_btn(ui, vi, "Mute (M)") { actions.push(Action::ToggleMute); }
                    });
                });
            });
    }

    /// The ⋯ menu: speed, video adjustments, view, shorts, sleep timer, tools.
    fn more_menu(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui.menu_button(egui::RichText::new("⚙").size(18.0), |ui| {
            ui.set_min_width(260.0);
            ui.label("Speed");
            let mut sp = self.speed as f32;
            if ui.add(egui::Slider::new(&mut sp, 0.25..=4.0).suffix("×")).changed() { actions.push(Action::Speed(sp as f64)); }
            let mut lf = self.loop_file;
            if ui.checkbox(&mut lf, "Loop this file").changed() { actions.push(Action::ToggleLoopFile); }
            let mut tm = self.tone_map;
            if ui.checkbox(&mut tm, "HDR → SDR tone mapping").changed() { actions.push(Action::ToneMapping(tm)); }
            let mut sh = self.shorts;
            if ui.checkbox(&mut sh, "Shorts mode (H)").changed() { actions.push(Action::ToggleShorts); }
            ui.separator();

            ui.collapsing("Picture", |ui| {
                for (i, name) in ["Brightness", "Contrast", "Saturation", "Gamma", "Hue"].iter().enumerate() {
                    let mut v = self.eq[i] as f32;
                    ui.label(*name);
                    if ui.add(egui::Slider::new(&mut v, -100.0..=100.0)).changed() { actions.push(Action::Eq(i, v as i64)); }
                }
                if ui.button("Reset picture").clicked() { for i in 0..5 { actions.push(Action::Eq(i, 0)); } }
            });
            ui.collapsing("View", |ui| {
                egui::ComboBox::from_id_salt("aspect").selected_text(format!("Aspect: {}", ASPECTS[self.aspect])).show_ui(ui, |ui| {
                    for (i, a) in ASPECTS.iter().enumerate() {
                        if ui.selectable_label(self.aspect == i, *a).clicked() { actions.push(Action::Aspect(i)); }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("⟳ Rotate").clicked() { actions.push(Action::Rotate); }
                    if ui.button("↔ Flip H").clicked() { actions.push(Action::Flip(true)); }
                    if ui.button("↕ Flip V").clicked() { actions.push(Action::Flip(false)); }
                });
                ui.horizontal(|ui| {
                    if ui.button("🔍+").clicked() { actions.push(Action::Zoom(0.1)); }
                    if ui.button("🔍−").clicked() { actions.push(Action::Zoom(-0.1)); }
                    if ui.button("Reset view (R)").clicked() { actions.push(Action::ResetView); }
                });
                ui.label(egui::RichText::new("Ctrl/Alt + drag = pan · Ctrl + scroll = zoom").small().color(self.settings.theme.text_dim));
            });
            ui.collapsing("Sleep timer", |ui| {
                ui.horizontal_wrapped(|ui| {
                    for m in [15u64, 30, 60, 90] {
                        if ui.button(format!("{m} min")).clicked() { actions.push(Action::Sleep(Some(m))); }
                    }
                    if ui.button("Off").clicked() { actions.push(Action::Sleep(None)); }
                });
            });
            ui.separator();
            if ui.button("📸 Screenshot (S)").clicked() { actions.push(Action::Screenshot); ui.close_menu(); }
            if ui.button("ℹ Media info").clicked() { self.show_info = true; ui.close_menu(); }
            if ui.button("🎨 Settings & themes").clicked() { self.show_settings = true; ui.close_menu(); }
            ui.label(egui::RichText::new(format!("Engine: {}", self.player.name())).small().color(self.settings.theme.text_dim));
        });
    }
}
