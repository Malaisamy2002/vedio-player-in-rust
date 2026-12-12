//! Engine abstraction. libmpv is the primary engine (renders inside the UI);
//! libvlc (feature "vlc") is an alternative engine with its own video window.
use anyhow::{anyhow, Result};

#[derive(Clone, Debug)]
pub struct Track {
    pub id: i64,
    pub label: String,
    pub selected: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    Audio,
    Sub,
}

pub trait PlayerBackend {
    fn load(&mut self, path: &str) -> Result<()>;
    fn set_paused(&mut self, paused: bool) -> Result<()>;
    fn seek_abs(&mut self, secs: f64) -> Result<()>;
    fn set_volume(&mut self, vol: i64) -> Result<()>;
    fn set_mute(&mut self, mute: bool) -> Result<()>;
    fn set_speed(&mut self, speed: f64) -> Result<()>;
    fn position(&self) -> f64;
    fn duration(&self) -> f64;
    fn paused(&self) -> bool;
    fn eof_reached(&self) -> bool;
    fn current_path(&self) -> Option<String>;
    fn media_title(&self) -> Option<String>;
    fn name(&self) -> &'static str;
    #[allow(dead_code)]
    fn renders_in_ui(&self) -> bool {
        true
    }

    // ---- optional features (engines that lack them keep these defaults) ----
    fn select_audio(&mut self, _id: i64) -> Result<()> { Ok(()) }
    fn select_sub(&mut self, _id: Option<i64>) -> Result<()> { Ok(()) }
    fn add_subtitle(&mut self, _path: &str) -> Result<()> { Ok(()) }
    fn tracks(&self, _kind: TrackKind) -> Vec<Track> { vec![] }
    fn chapters(&self) -> Vec<(String, f64)> { vec![] }
    fn info(&self) -> Vec<(String, String)> { vec![] }
    fn frame_step(&mut self) -> Result<()> { Ok(()) }
    fn screenshot(&mut self) -> Result<()> { Ok(()) }
    /// Generic engine option (mpv property). Used for zoom/pan/eq/aspect/rotate/sub style/etc.
    fn set_opt(&mut self, _name: &str, _value: &str) -> Result<()> { Ok(()) }
    /// Generic engine command (mpv command), e.g. `vf toggle hflip`, `ab-loop`.
    fn command(&mut self, _name: &str, _args: &[&str]) -> Result<()> { Ok(()) }
}

pub struct MpvBackend {
    pub mpv: libmpv2::Mpv,
}

/// Quote one argument for mpv's command-string parser.
fn mpv_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

fn e<E: std::fmt::Debug>(err: E) -> anyhow::Error {
    anyhow!("{err:?}")
}

impl MpvBackend {
    pub fn new(hwdec: &str) -> Result<Self> {
        let shots = dirs::picture_dir().unwrap_or_default().to_string_lossy().to_string();
        let hw = hwdec.to_string();
        let mpv = libmpv2::Mpv::with_initializer(move |i| {
            i.set_property("vo", "libmpv")?;
            i.set_property("log-file", "mpv-debug.log")?;
            i.set_property("msg-level", "all=v")?;
            i.set_property("hwdec", hw.as_str())?;
            i.set_property("keep-open", "yes")?; // we detect EOF ourselves
            i.set_property("osc", "no")?;
            i.set_property("input-default-bindings", "no")?;
            i.set_property("sub-auto", "fuzzy")?;
            i.set_property("ytdl", "yes")?;
            i.set_property("screenshot-directory", shots.as_str())?;
            Ok(())
        })
        .map_err(e)?;
        Ok(Self { mpv })
    }
    /// Run an mpv command with every argument double-quoted and escaped.
    /// libmpv2's `Mpv::command` joins args with spaces and no quoting, so paths
    /// containing spaces would be split. Inside double quotes mpv understands
    /// \\ and \" escapes, so Windows paths and odd characters stay literal.
    fn run(&self, name: &str, args: &[&str]) -> Result<()> {
        let quoted: Vec<String> = args.iter().map(|a| mpv_quote(a)).collect();
        let refs: Vec<&str> = quoted.iter().map(|s| s.as_str()).collect();
        self.mpv.command(name, &refs).map_err(e)
    }
    fn s(&self, name: &str) -> String {
        self.mpv.get_property::<String>(name).unwrap_or_default()
    }
}

impl PlayerBackend for MpvBackend {
    fn name(&self) -> &'static str { "libmpv" }
    fn load(&mut self, path: &str) -> Result<()> { self.run("loadfile", &[path, "replace"]) }
    fn set_paused(&mut self, p: bool) -> Result<()> { self.mpv.set_property("pause", p).map_err(e) }
    fn seek_abs(&mut self, s: f64) -> Result<()> { self.run("seek", &[&s.to_string(), "absolute"]) }
    fn set_volume(&mut self, v: i64) -> Result<()> { self.mpv.set_property("volume", v).map_err(e) }
    fn set_mute(&mut self, m: bool) -> Result<()> { self.mpv.set_property("mute", m).map_err(e) }
    fn set_speed(&mut self, s: f64) -> Result<()> { self.mpv.set_property("speed", s).map_err(e) }
    fn position(&self) -> f64 { self.mpv.get_property("time-pos").unwrap_or(0.0) }
    fn duration(&self) -> f64 { self.mpv.get_property("duration").unwrap_or(0.0) }
    fn paused(&self) -> bool { self.mpv.get_property("pause").unwrap_or(false) }
    fn eof_reached(&self) -> bool { self.mpv.get_property("eof-reached").unwrap_or(false) }
    fn current_path(&self) -> Option<String> { self.mpv.get_property::<String>("path").ok() }
    fn media_title(&self) -> Option<String> { self.mpv.get_property::<String>("media-title").ok() }

    fn select_audio(&mut self, id: i64) -> Result<()> { self.mpv.set_property("aid", id).map_err(e) }
    fn select_sub(&mut self, id: Option<i64>) -> Result<()> {
        match id {
            Some(i) => self.mpv.set_property("sid", i),
            None => self.mpv.set_property("sid", "no"),
        }
        .map_err(e)
    }
    fn add_subtitle(&mut self, path: &str) -> Result<()> { self.run("sub-add", &[path, "select"]) }
    fn frame_step(&mut self) -> Result<()> { self.run("frame-step", &[]) }
    fn screenshot(&mut self) -> Result<()> { self.run("screenshot", &["video"]) }
    fn set_opt(&mut self, name: &str, value: &str) -> Result<()> { self.mpv.set_property(name, value).map_err(e) }
    fn command(&mut self, name: &str, args: &[&str]) -> Result<()> { self.run(name, args) }

    fn tracks(&self, kind: TrackKind) -> Vec<Track> {
        let want = if kind == TrackKind::Audio { "audio" } else { "sub" };
        let count: i64 = self.mpv.get_property("track-list/count").unwrap_or(0);
        let mut out = Vec::new();
        for n in 0..count {
            if self.s(&format!("track-list/{n}/type")) != want {
                continue;
            }
            let id: i64 = self.mpv.get_property(&format!("track-list/{n}/id")).unwrap_or(0);
            let lang = self.s(&format!("track-list/{n}/lang"));
            let title = self.s(&format!("track-list/{n}/title"));
            let codec = self.s(&format!("track-list/{n}/codec"));
            let selected: bool = self.mpv.get_property(&format!("track-list/{n}/selected")).unwrap_or(false);
            let mut label = format!("#{id}");
            for part in [lang, title, codec] {
                if !part.is_empty() {
                    label.push_str(&format!(" · {part}"));
                }
            }
            out.push(Track { id, label, selected });
        }
        out
    }

    fn chapters(&self) -> Vec<(String, f64)> {
        let n: i64 = self.mpv.get_property("chapter-list/count").unwrap_or(0);
        (0..n)
            .map(|i| {
                let title = self.s(&format!("chapter-list/{i}/title"));
                let time: f64 = self.mpv.get_property(&format!("chapter-list/{i}/time")).unwrap_or(0.0);
                (if title.is_empty() { format!("Chapter {}", i + 1) } else { title }, time)
            })
            .collect()
    }

    fn info(&self) -> Vec<(String, String)> {
        let mut v = vec![];
        let mut add = |k: &str, val: String| {
            if !val.is_empty() {
                v.push((k.to_string(), val));
            }
        };
        add("Title", self.s("media-title"));
        add("Path", self.s("path"));
        add("Container", self.s("file-format"));
        let (w, h): (i64, i64) = (self.mpv.get_property("width").unwrap_or(0), self.mpv.get_property("height").unwrap_or(0));
        if w > 0 {
            add("Resolution", format!("{w}×{h}"));
        }
        add("Video codec", self.s("video-codec"));
        add("Audio codec", self.s("audio-codec-name"));
        let fps: f64 = self.mpv.get_property("container-fps").unwrap_or(0.0);
        if fps > 0.0 {
            add("Frame rate", format!("{fps:.3} fps"));
        }
        add("Pixel format", self.s("video-params/pixelformat"));
        add("Colour matrix", self.s("video-params/colormatrix"));
        add("Hardware decoder", self.s("hwdec-current"));
        let size: i64 = self.mpv.get_property("file-size").unwrap_or(0);
        if size > 0 {
            add("File size", format!("{:.1} MiB", size as f64 / 1048576.0));
        }
        let drops: i64 = self.mpv.get_property("frame-drop-count").unwrap_or(0);
        add("Dropped frames", drops.to_string());
        v
    }
}
