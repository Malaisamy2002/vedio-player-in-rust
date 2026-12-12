//! Network browsing: WebDAV, FTP, SMB (direct paths), Jellyfin. All blocking calls run on
//! worker threads and report back through `Task`.
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{channel, Receiver};

// ------------------------------------------------------------------ tasks
pub struct Task<T>(Receiver<std::result::Result<T, String>>);

pub fn spawn<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Task<T> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(f().map_err(|e| e.to_string()));
    });
    Task(rx)
}

impl<T> Task<T> {
    pub fn poll(&self) -> Option<std::result::Result<T, String>> {
        self.0.try_recv().ok()
    }
}

// ------------------------------------------------------------------ model
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub enum Kind {
    WebDav,
    Ftp,
    Smb,
}

impl Kind {
    pub fn label(&self) -> &'static str {
        match self {
            Kind::WebDav => "WebDAV",
            Kind::Ftp => "FTP",
            Kind::Smb => "SMB",
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Server {
    pub name: String,
    pub kind: Kind,
    /// WebDAV: full base URL (https://host/dav). FTP/SMB: host name or IP.
    pub host: String,
    pub port: String,
    pub root: String,
    pub user: String,
    pub pass: String,
}

impl Default for Server {
    fn default() -> Self {
        Self { name: String::new(), kind: Kind::WebDav, host: String::new(), port: String::new(), root: String::new(), user: String::new(), pass: String::new() }
    }
}

#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub id: String,           // path / url / Jellyfin item id used to open directories
    pub play: Option<String>, // url handed to the player for files
}

// ------------------------------------------------------------------ helpers
fn b64(input: &str) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let b = input.as_bytes();
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

pub fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn pct_encode(s: &str) -> String {
    s.bytes().map(|c| if c.is_ascii_alphanumeric() || b"-_.~".contains(&c) { (c as char).to_string() } else { format!("%{c:02X}") }).collect()
}

fn with_creds(url: &str, user: &str, pass: &str) -> String {
    if user.is_empty() {
        return url.to_string();
    }
    match url.split_once("://") {
        Some((scheme, rest)) => format!("{scheme}://{}:{}@{rest}", pct_encode(user), pct_encode(pass)),
        None => url.to_string(),
    }
}

fn origin_of(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("http", url));
    format!("{scheme}://{}", rest.split('/').next().unwrap_or(""))
}

// ------------------------------------------------------------------ servers
pub fn start_id(s: &Server) -> String {
    match s.kind {
        Kind::WebDav => s.host.trim_end_matches('/').to_string(),
        Kind::Ftp => s.root.clone(),
        Kind::Smb => String::new(),
    }
}

/// Playback URL for a typed SMB path like `share/folder/movie.mkv`.
pub fn smb_url(s: &Server, path: &str) -> String {
    let port = if s.port.is_empty() { String::new() } else { format!(":{}", s.port) };
    let base = format!("smb://{}{}/{}", s.host, port, path.trim_start_matches('/'));
    with_creds(&base, &s.user, &s.pass)
}

pub fn list_server(s: &Server, id: &str) -> Result<Vec<Entry>> {
    match s.kind {
        Kind::WebDav => list_webdav(s, if id.is_empty() { &s.host } else { id }),
        Kind::Ftp => list_ftp(s, id),
        Kind::Smb => Err(anyhow!("SMB folders can't be listed here — type the share path below, or mount the share in your OS and use Open folder")),
    }
}

fn list_webdav(s: &Server, url: &str) -> Result<Vec<Entry>> {
    let mut req = ureq::request("PROPFIND", url).set("Depth", "1").set("Content-Type", "application/xml");
    if !s.user.is_empty() {
        req = req.set("Authorization", &format!("Basic {}", b64(&format!("{}:{}", s.user, s.pass))));
    }
    let body = req
        .send_string(r#"<?xml version="1.0"?><d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/></d:prop></d:propfind>"#)
        .map_err(|e| anyhow!("WebDAV: {e}"))?
        .into_string()?;
    let lower = body.to_ascii_lowercase();
    let origin = origin_of(url);
    let self_path = pct_decode(url.strip_prefix(&origin).unwrap_or(url)).trim_end_matches('/').to_string();
    let mut out = vec![];
    let mut i = 0;
    while let Some(p) = lower[i..].find("href>") {
        let pos = i + p;
        let start = pos + 5;
        i = start;
        if lower[..pos].rfind('<').map(|t| lower[t..].starts_with("</")).unwrap_or(false) {
            continue; // closing tag
        }
        let href = body[start..].split('<').next().unwrap_or("").trim().to_string();
        if href.is_empty() {
            continue;
        }
        let path = if href.starts_with("http") { href.strip_prefix(&origin).unwrap_or(&href).to_string() } else { href.clone() };
        if pct_decode(&path).trim_end_matches('/') == self_path {
            continue; // the folder itself
        }
        let is_dir = path.ends_with('/');
        let name = pct_decode(path.trim_end_matches('/').rsplit('/').next().unwrap_or(""));
        let full = format!("{origin}{path}");
        out.push(Entry { name, is_dir, id: full.clone(), play: if is_dir { None } else { Some(with_creds(&full, &s.user, &s.pass)) } });
    }
    sort_entries(&mut out);
    Ok(out)
}

fn list_ftp(s: &Server, dir: &str) -> Result<Vec<Entry>> {
    let port = if s.port.is_empty() { "21" } else { s.port.as_str() };
    let mut f = suppaftp::FtpStream::connect(format!("{}:{port}", s.host))?;
    let (u, p) = if s.user.is_empty() { ("anonymous", "anonymous@") } else { (s.user.as_str(), s.pass.as_str()) };
    f.login(u, p)?;
    if !dir.is_empty() {
        f.cwd(dir)?;
    }
    let lines = f.list(None)?;
    let _ = f.quit();
    let mut out = vec![];
    for l in lines {
        let parts: Vec<&str> = l.split_whitespace().collect();
        if parts.len() < 9 {
            continue;
        }
        let name = parts[8..].join(" ");
        if name == "." || name == ".." {
            continue;
        }
        let is_dir = l.starts_with('d');
        let id = format!("{}/{}", dir.trim_end_matches('/'), name);
        let url = format!("ftp://{}:{}{}", s.host, port, id.split('/').map(pct_encode).collect::<Vec<_>>().join("/"));
        out.push(Entry { name, is_dir, id, play: if is_dir { None } else { Some(with_creds(&url, &s.user, &s.pass)) } });
    }
    sort_entries(&mut out);
    Ok(out)
}

fn sort_entries(v: &mut [Entry]) {
    v.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
}

// ------------------------------------------------------------------ Jellyfin
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct JfSession {
    pub server: String,
    pub user_id: String,
    pub token: String,
    pub user: String,
}

pub fn jf_login(server: &str, user: &str, pass: &str) -> Result<JfSession> {
    let server = server.trim().trim_end_matches('/').to_string();
    let v: serde_json::Value = ureq::post(&format!("{server}/Users/AuthenticateByName"))
        .set("X-Emby-Authorization", "MediaBrowser Client=\"REX-rs\", Device=\"Desktop\", DeviceId=\"rexrs-desktop\", Version=\"0.3\"")
        .send_json(serde_json::json!({ "Username": user, "Pw": pass }))
        .map_err(|e| anyhow!("Jellyfin login failed: {e}"))?
        .into_json()?;
    Ok(JfSession {
        server,
        user_id: v["User"]["Id"].as_str().ok_or_else(|| anyhow!("login rejected"))?.into(),
        token: v["AccessToken"].as_str().ok_or_else(|| anyhow!("no token"))?.into(),
        user: user.into(),
    })
}

pub fn jf_list(s: &JfSession, parent: &str) -> Result<Vec<Entry>> {
    let path = if parent.is_empty() {
        format!("/Users/{}/Views", s.user_id)
    } else {
        format!("/Users/{}/Items?ParentId={parent}&SortBy=SortName&Recursive=false", s.user_id)
    };
    let v: serde_json::Value = ureq::get(&format!("{}{path}", s.server)).set("X-Emby-Token", &s.token).call().map_err(|e| anyhow!("Jellyfin: {e}"))?.into_json()?;
    let mut out = vec![];
    for it in v["Items"].as_array().cloned().unwrap_or_default() {
        let (Some(id), Some(name)) = (it["Id"].as_str(), it["Name"].as_str()) else { continue };
        let ty = it["Type"].as_str().unwrap_or("");
        let is_dir = it["IsFolder"].as_bool().unwrap_or(false);
        let play = if is_dir {
            None
        } else if ty == "Audio" {
            Some(format!("{}/Audio/{id}/stream?static=true&api_key={}", s.server, s.token))
        } else {
            Some(format!("{}/Videos/{id}/stream?static=true&api_key={}", s.server, s.token))
        };
        out.push(Entry { name: name.into(), is_dir, id: id.into(), play });
    }
    sort_entries(&mut out);
    Ok(out)
}
