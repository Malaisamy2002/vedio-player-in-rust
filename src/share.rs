//! Share a folder with nearby devices: tiny HTTP server + QR code for the URL.
//! Phones/TVs on the same Wi-Fi can open the link and stream/download.
use anyhow::{anyhow, Result};
use std::{
    fs,
    net::UdpSocket,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tiny_http::{Header, Response, Server};

pub struct Share {
    pub url: String,
    pub qr: Vec<Vec<bool>>,
    pub dir: PathBuf,
    stop: Arc<AtomicBool>,
}

impl Drop for Share {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn local_ip() -> String {
    UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| s.connect("8.8.8.8:80").map(|_| s))
        .and_then(|s| s.local_addr())
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".into())
}

fn mime(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "srt" | "vtt" => "text/plain; charset=utf-8",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        _ => "application/octet-stream",
    }
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn listing(dir: &Path, rel: &str) -> String {
    let mut rows: Vec<(bool, String)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (e.path().is_dir(), e.file_name().to_string_lossy().to_string()))
        .collect();
    rows.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.to_lowercase().cmp(&b.1.to_lowercase())));
    let mut h = String::from(
        "<!doctype html><meta name=viewport content='width=device-width,initial-scale=1'><title>REX-rs share</title>\
         <style>body{font:16px system-ui;background:#111318;color:#e6e8f0;margin:0;padding:16px}a{color:#aec6ff;text-decoration:none;display:block;padding:12px;border-bottom:1px solid #222}</style>",
    );
    h.push_str(&format!("<h2>/{}</h2>", html_escape(rel)));
    if !rel.is_empty() {
        h.push_str("<a href='..'>⬆ ..</a>");
    }
    for (is_dir, name) in rows {
        let href = name.bytes().map(|c| if c.is_ascii_alphanumeric() || b"-_.~".contains(&c) { (c as char).to_string() } else { format!("%{c:02X}") }).collect::<String>();
        h.push_str(&format!("<a href='{href}{}'>{} {}</a>", if is_dir { "/" } else { "" }, if is_dir { "📁" } else { "🎬" }, html_escape(&name)));
    }
    h
}

pub fn start(dir: PathBuf) -> Result<Share> {
    let server = Server::http("0.0.0.0:0").map_err(|e| anyhow!("{e}"))?;
    let port = server.server_addr().to_ip().map(|a| a.port()).ok_or_else(|| anyhow!("no port"))?;
    let url = format!("http://{}:{}/", local_ip(), port);
    let code = qrcode::QrCode::new(url.as_bytes()).map_err(|e| anyhow!("{e}"))?;
    let w = code.width();
    let colors = code.to_colors();
    let qr = (0..w).map(|y| (0..w).map(|x| colors[y * w + x] == qrcode::Color::Dark).collect()).collect();

    let stop = Arc::new(AtomicBool::new(false));
    let (stop2, root) = (stop.clone(), dir.clone());
    std::thread::spawn(move || {
        while !stop2.load(Ordering::Relaxed) {
            let Ok(Some(req)) = server.recv_timeout(Duration::from_millis(250)) else { continue };
            let rel = crate::net::pct_decode(req.url().split('?').next().unwrap_or("/")).trim_matches('/').to_string();
            if rel.split('/').any(|p| p == "..") {
                let _ = req.respond(Response::from_string("forbidden").with_status_code(403));
                continue;
            }
            let target = root.join(&rel);
            if target.is_dir() {
                let html = listing(&target, &rel);
                let hdr = Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..]).unwrap();
                let _ = req.respond(Response::from_string(html).with_header(hdr));
            } else if let Ok(f) = fs::File::open(&target) {
                let hdr = Header::from_bytes(&b"Content-Type"[..], mime(&target).as_bytes()).unwrap();
                let _ = req.respond(Response::from_file(f).with_header(hdr));
            } else {
                let _ = req.respond(Response::from_string("not found").with_status_code(404));
            }
        }
    });
    Ok(Share { url, qr, dir, stop })
}
