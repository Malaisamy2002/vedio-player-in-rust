//! Resume positions + watched flags, persisted as JSON in the user's config dir.
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::PathBuf};

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Entry {
    pub position: f64,
    pub duration: f64,
    pub watched: bool,
}

#[derive(Serialize, Deserialize, Default)]
pub struct History {
    pub entries: HashMap<String, Entry>,
}

fn file() -> Option<PathBuf> {
    let mut d = dirs::config_dir()?;
    d.push("rexrs");
    fs::create_dir_all(&d).ok()?;
    d.push("history.json");
    Some(d)
}

impl History {
    pub fn load() -> Self {
        file().and_then(|f| fs::read_to_string(f).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        if let (Some(f), Ok(s)) = (file(), serde_json::to_string(self)) {
            let _ = fs::write(f, s);
        }
    }
    pub fn update(&mut self, path: &str, pos: f64, dur: f64) {
        if dur <= 0.0 {
            return;
        }
        let en = self.entries.entry(path.to_string()).or_default();
        en.position = pos;
        en.duration = dur;
        if pos / dur > 0.92 {
            en.watched = true;
            en.position = 0.0;
        }
    }
    pub fn resume_point(&self, path: &str) -> Option<f64> {
        self.entries.get(path).filter(|e| e.position > 5.0 && !e.watched).map(|e| e.position)
    }
    pub fn is_watched(&self, path: &str) -> bool {
        self.entries.get(path).map(|e| e.watched).unwrap_or(false)
    }
}
