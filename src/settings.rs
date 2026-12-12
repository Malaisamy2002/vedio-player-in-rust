//! All user preferences, persisted as JSON in the config dir.
use crate::{net::{JfSession, Server}, theme::Theme};
use egui::Color32;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub custom_themes: Vec<Theme>,
    pub engine: String, // "mpv" | "vlc" (vlc needs --features vlc, restart required)
    pub seek_step: f64,
    pub hide_secs: f32,
    pub resume: bool,
    pub gestures: bool,
    pub gesture_seek_sens: f32, // seconds per dragged pixel
    pub hwdec: String,
    pub volume: f32,
    pub sub_color: Color32,
    pub sub_border: Color32,
    pub sub_font: String,
    pub sub_scale: f64,
    pub servers: Vec<Server>,
    pub jellyfin: Option<JfSession>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            custom_themes: vec![],
            engine: "mpv".into(),
            seek_step: 10.0,
            hide_secs: 3.0,
            resume: true,
            gestures: true,
            gesture_seek_sens: 0.5,
            hwdec: "auto-safe".into(),
            volume: 100.0,
            sub_color: Color32::WHITE,
            sub_border: Color32::BLACK,
            sub_font: String::new(),
            sub_scale: 1.0,
            servers: vec![],
            jellyfin: None,
        }
    }
}

fn file() -> Option<PathBuf> {
    let mut d = dirs::config_dir()?;
    d.push("rexrs");
    fs::create_dir_all(&d).ok()?;
    d.push("settings.json");
    Some(d)
}

impl Settings {
    pub fn load() -> Self {
        file().and_then(|f| fs::read_to_string(f).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        if let (Some(f), Ok(s)) = (file(), serde_json::to_string_pretty(self)) {
            let _ = fs::write(f, s);
        }
    }
}
