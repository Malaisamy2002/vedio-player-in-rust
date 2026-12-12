//! Playlist with shuffle/repeat, folder scan, filter/sort and M3U import/export.
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const VIDEO_EXT: &[&str] = &[
    "mp4", "mkv", "avi", "mov", "webm", "flv", "wmv", "m4v", "ts", "mpg", "mpeg", "3gp", "ogv", "mp3", "flac", "m4a", "ogg", "wav", "opus",
];

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Repeat {
    #[default]
    Off,
    One,
    All,
}

#[derive(Default)]
pub struct Playlist {
    pub items: Vec<String>,
    pub names: HashMap<String, String>, // friendly names for URLs (Jellyfin etc.)
    pub current: Option<usize>,
    pub shuffle: bool,
    pub repeat: Repeat,
}

fn is_media(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).map(|e| VIDEO_EXT.contains(&e.to_ascii_lowercase().as_str())).unwrap_or(false)
}

fn pseudo_rand(n: usize) -> usize {
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(1) as usize;
    t.wrapping_mul(2654435761) % n.max(1)
}

impl Playlist {
    pub fn add_path(&mut self, path: &Path) {
        if path.is_dir() {
            let mut files: Vec<PathBuf> =
                fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file() && is_media(p)).collect();
            files.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
            for f in files {
                self.items.push(f.to_string_lossy().to_string());
            }
        } else if matches!(path.extension().and_then(|e| e.to_str()), Some("m3u" | "m3u8")) {
            self.load_m3u(path);
        } else {
            self.items.push(path.to_string_lossy().to_string());
        }
    }

    pub fn add_named(&mut self, url: String, name: String) {
        self.names.insert(url.clone(), name);
        self.items.push(url);
    }

    pub fn load_m3u(&mut self, path: &Path) {
        let base = path.parent().unwrap_or(Path::new("."));
        if let Ok(text) = fs::read_to_string(path) {
            for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
                if line.contains("://") {
                    self.items.push(line.to_string());
                } else {
                    let p = Path::new(line);
                    let full = if p.is_absolute() { p.to_path_buf() } else { base.join(p) };
                    self.items.push(full.to_string_lossy().to_string());
                }
            }
        }
    }

    pub fn save_m3u(&self, path: &Path) -> std::io::Result<()> {
        let mut s = String::from("#EXTM3U\n");
        for i in &self.items {
            s.push_str(i);
            s.push('\n');
        }
        fs::write(path, s)
    }

    pub fn sort_by_name(&mut self) {
        let cur = self.current.and_then(|c| self.items.get(c).cloned());
        let names = self.names.clone();
        self.items.sort_by_key(|i| names.get(i).cloned().unwrap_or_else(|| Self::file_name(i)).to_lowercase());
        self.current = cur.and_then(|c| self.items.iter().position(|i| *i == c));
    }

    pub fn next(&mut self) -> Option<String> {
        if self.items.is_empty() {
            return None;
        }
        let cur = self.current.unwrap_or(usize::MAX);
        let idx = if self.repeat == Repeat::One && self.current.is_some() {
            cur
        } else if self.shuffle && self.items.len() > 1 {
            let mut r = pseudo_rand(self.items.len());
            if r == cur {
                r = (r + 1) % self.items.len();
            }
            r
        } else if cur == usize::MAX {
            0
        } else if cur + 1 < self.items.len() {
            cur + 1
        } else if self.repeat == Repeat::All {
            0
        } else {
            return None;
        };
        self.current = Some(idx);
        Some(self.items[idx].clone())
    }

    pub fn prev(&mut self) -> Option<String> {
        let cur = self.current?;
        let idx = if cur > 0 { cur - 1 } else if self.repeat == Repeat::All { self.items.len() - 1 } else { 0 };
        self.current = Some(idx);
        self.items.get(idx).cloned()
    }

    pub fn play_index(&mut self, i: usize) -> Option<String> {
        let item = self.items.get(i)?.clone();
        self.current = Some(i);
        Some(item)
    }

    pub fn remove(&mut self, i: usize) {
        if i >= self.items.len() {
            return;
        }
        self.items.remove(i);
        self.current = match self.current {
            Some(c) if c == i => None,
            Some(c) if c > i => Some(c - 1),
            other => other,
        };
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.current = None;
    }

    pub fn file_name(item: &str) -> String {
        Path::new(item).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| item.to_string())
    }

    pub fn name_of(&self, item: &str) -> String {
        self.names.get(item).cloned().unwrap_or_else(|| Self::file_name(item))
    }
}
