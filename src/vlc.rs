//! Experimental libvlc engine (build with `--features vlc`). libvlc opens its own
//! video window; the egui window then acts as the remote/control panel.
use crate::backend::PlayerBackend;
use anyhow::{anyhow, Result};
use vlc::{Instance, Media, MediaPlayer, MediaPlayerAudioEx, State};

pub struct VlcBackend {
    inst: Instance,
    player: MediaPlayer,
    path: Option<String>,
}

impl VlcBackend {
    pub fn new() -> Result<Self> {
        let inst = Instance::new().ok_or_else(|| anyhow!("libvlc not found"))?;
        let player = MediaPlayer::new(&inst).ok_or_else(|| anyhow!("cannot create libvlc player"))?;
        Ok(Self { inst, player, path: None })
    }
}

impl PlayerBackend for VlcBackend {
    fn name(&self) -> &'static str { "libvlc" }
    fn renders_in_ui(&self) -> bool { false }
    fn load(&mut self, path: &str) -> Result<()> {
        let md = if path.contains("://") { Media::new_location(&self.inst, path) } else { Media::new_path(&self.inst, path) }
            .ok_or_else(|| anyhow!("cannot open media"))?;
        self.player.set_media(&md);
        self.player.play().map_err(|_| anyhow!("vlc play failed"))?;
        self.path = Some(path.to_string());
        Ok(())
    }
    fn set_paused(&mut self, p: bool) -> Result<()> { self.player.set_pause(p); Ok(()) }
    fn seek_abs(&mut self, s: f64) -> Result<()> { self.player.set_time((s * 1000.0) as i64); Ok(()) }
    fn set_volume(&mut self, v: i64) -> Result<()> { let _ = self.player.set_volume(v as i32); Ok(()) }
    fn set_mute(&mut self, m: bool) -> Result<()> { self.player.set_mute(m); Ok(()) }
    fn set_speed(&mut self, s: f64) -> Result<()> { let _ = self.player.set_rate(s as f32); Ok(()) }
    fn position(&self) -> f64 { self.player.get_time().unwrap_or(0) as f64 / 1000.0 }
    fn duration(&self) -> f64 { self.player.get_media().and_then(|m| m.duration()).unwrap_or(0) as f64 / 1000.0 }
    fn paused(&self) -> bool { matches!(self.player.state(), State::Paused) }
    fn eof_reached(&self) -> bool { matches!(self.player.state(), State::Ended) }
    fn current_path(&self) -> Option<String> { self.path.clone() }
    fn media_title(&self) -> Option<String> { None }
}
