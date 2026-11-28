//! This PC as a media source (contract 10, "Media"): what plays here, from Windows' system media
//! sessions (`GlobalSystemMediaTransportControlsSessionManager`, the same list the volume flyout
//! shows), with each session's picture as `media_art`, and the commands other devices send.
//!
//! One thread owns every WinRT and Core Audio object (multithreaded apartment). It reads the
//! sessions once a second and hands the state to the core (`media_set`) only when something a
//! viewer cannot work out by itself changed: a title, a state, the controls, the volume, or a jump
//! of the position (a seek). The core then sends at most four updates a second and nothing when
//! the state is unchanged, so the contract's rate is kept twice over. Commands, picture requests
//! and volume requests reach the thread through a channel and are answered at once.
//!
//! The media volume is the default output device's master volume (0 to 100). Linux (MPRIS over
//! D-Bus) is not built: it reports nothing.

use std::sync::{mpsc, Mutex};

use axihub_core::{MediaAction, MediaCommandRequest, MediaPlayback, MediaVolume, PostedMediaSession};
use tauri::{AppHandle, Manager};

use crate::phase2::report;

/// A position further than this from where the last state says it should be is a seek: sent again.
pub const SEEK_SLACK_MS: i64 = 2500;
/// Pictures larger than this are left out (the contract's limit for `media_art`).
pub const MAX_ART_BYTES: usize = 512 * 1024;

enum Cmd {
    Art(String),
    Command(MediaCommandRequest),
    Volume(u32),
}

#[derive(Default)]
pub struct MediaSource {
    tx: Mutex<Option<mpsc::Sender<Cmd>>>,
}

pub fn init(app: &AppHandle) {
    app.manage(MediaSource::default());
}

fn send(app: &AppHandle, cmd: Cmd) {
    if let Some(tx) = app.state::<MediaSource>().tx.lock().unwrap().as_ref() {
        let _ = tx.send(cmd);
    }
}

pub fn on_art_requested(app: &AppHandle, art_key: &str) {
    send(app, Cmd::Art(art_key.to_string()));
}

pub fn on_command(app: &AppHandle, ev: &MediaCommandRequest) {
    send(app, Cmd::Command(ev.clone()));
}

pub fn on_volume(app: &AppHandle, level: u32) {
    send(app, Cmd::Volume(level));
}

/// Starts the reader thread (once).
pub fn start(app: &AppHandle) {
    let state = app.state::<MediaSource>();
    let mut slot = state.tx.lock().unwrap();
    if slot.is_some() {
        return;
    }
    let (tx, rx) = mpsc::channel();
    *slot = Some(tx);
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("axihub-media".into()).spawn(move || imp::run(app, rx));
    if let Err(e) = spawned {
        eprintln!("axihub: media: could not start: {e}");
    }
}

// ---------------------------------------------------------------- what changed (plain data, tested)

/// Whether a new reading must go to the core: anything but the position changed, or the position
/// moved away from where the previous reading says it should be by now (a seek, a skip).
pub fn needs_update(prev: Option<&(Vec<PostedMediaSession>, Option<MediaVolume>)>, next: &(Vec<PostedMediaSession>, Option<MediaVolume>), now_ms: u64) -> bool {
    let Some((ps, pv)) = prev else { return true };
    let (ns, nv) = next;
    if pv != nv || ps.len() != ns.len() {
        return true;
    }
    for (a, b) in ps.iter().zip(ns) {
        let same = a.id == b.id
            && a.app_id == b.app_id
            && a.title == b.title
            && a.artist == b.artist
            && a.album == b.album
            && a.duration_ms == b.duration_ms
            && a.state == b.state
            && a.actions == b.actions
            && a.art_key == b.art_key
            && (a.rate - b.rate).abs() < 1e-6;
        if !same {
            return true;
        }
        if let (Some(pa), Some(pb)) = (a.position_ms, b.position_ms) {
            let elapsed = if a.state == MediaPlayback::Playing { (now_ms.saturating_sub(a.position_at) as f64 * a.rate) as i64 } else { 0 };
            let expected = pa as i64 + elapsed;
            let actual = pb as i64 + if b.state == MediaPlayback::Playing { (now_ms.saturating_sub(b.position_at) as f64 * b.rate) as i64 } else { 0 };
            if (expected - actual).abs() > SEEK_SLACK_MS {
                return true;
            }
        } else if a.position_ms.is_some() != b.position_ms.is_some() {
            return true;
        }
    }
    false
}

/// A readable name for a session's app from its AppUserModelID: "Spotify.exe" -> "Spotify",
/// "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic" -> "Media Player", "MSEdge" -> "Microsoft Edge".
pub fn app_name(aumid: &str) -> String {
    let lower = aumid.to_lowercase();
    let known: [(&str, &str); 9] = [
        ("spotify", "Spotify"),
        ("msedge", "Microsoft Edge"),
        ("chrome", "Chrome"),
        ("firefox", "Firefox"),
        ("zunemusic", "Media Player"),
        ("zunevideo", "Movies & TV"),
        ("vlc", "VLC"),
        ("foobar2000", "foobar2000"),
        ("itunes", "iTunes"),
    ];
    if let Some((_, name)) = known.iter().find(|(k, _)| lower.contains(k)) {
        return name.to_string();
    }
    let base = aumid.rsplit('!').next().unwrap_or(aumid);
    let base = base.rsplit(['\\', '/']).next().unwrap_or(base);
    let base = base.strip_suffix(".exe").or_else(|| base.strip_suffix(".EXE")).unwrap_or(base);
    let base = base.split('_').next().unwrap_or(base);
    let base = base.rsplit('.').next().unwrap_or(base);
    if base.is_empty() {
        "An app".into()
    } else {
        base.to_string()
    }
}

/// Whether bytes are a PNG or a JPEG (all `media_art` takes).
pub fn is_png_or_jpeg(b: &[u8]) -> bool {
    b.starts_with(&[0x89, b'P', b'N', b'G']) || b.starts_with(&[0xFF, 0xD8, 0xFF])
}

/// The commands a session's controls allow, in the contract's words.
pub fn actions_from(play: bool, pause: bool, toggle: bool, next: bool, previous: bool, seek: bool, stop: bool) -> Vec<MediaAction> {
    let mut a = Vec::new();
    for (on, action) in [
        (play, MediaAction::Play),
        (pause, MediaAction::Pause),
        (toggle || (play && pause), MediaAction::Toggle),
        (next, MediaAction::Next),
        (previous, MediaAction::Previous),
        (seek, MediaAction::Seek),
        (stop, MediaAction::Stop),
    ] {
        if on {
            a.push(action);
        }
    }
    a
}

#[cfg(windows)]
mod imp {
    use std::collections::HashMap;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use axihub_core::{MediaAction, MediaPlayback, MediaVolume, PostedMediaSession};
    use tauri::AppHandle;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    use windows::Storage::Streams::DataReader;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

    use super::{report, Cmd};
    use crate::phase2::now_ms;
    use crate::platform::fnv1a64;

    /// Windows' `DateTime` and `TimeSpan` count 100 ns ticks; `DateTime` from 1601.
    const TICKS_PER_MS: i64 = 10_000;
    const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;

    struct Reading {
        posted: Vec<PostedMediaSession>,
        volume: Option<MediaVolume>,
        /// art key -> picture, for the core's requests.
        art: HashMap<String, Vec<u8>>,
    }

    pub fn run(app: AppHandle, rx: mpsc::Receiver<Cmd>) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let manager = match Manager::RequestAsync().and_then(|o| o.join()) {
            Ok(m) => m,
            Err(e) => {
                report(&app, "media", format!("Windows' media sessions are not available: {e}"));
                return;
            }
        };
        let volume: Option<IAudioEndpointVolume> = endpoint_volume();
        let mut last: Option<(Vec<PostedMediaSession>, Option<MediaVolume>)> = None;
        let mut art: HashMap<String, Vec<u8>> = HashMap::new();
        let mut next_poll = Instant::now();
        loop {
            let wait = next_poll.saturating_duration_since(Instant::now());
            match rx.recv_timeout(wait) {
                Ok(Cmd::Art(key)) => {
                    if let (Some(bytes), Some(hub)) = (art.get(&key), crate::hub::current(&app)) {
                        if let Err(e) = hub.media_art(&key, bytes.clone()) {
                            report(&app, "media", format!("could not hand over a picture: {e}"));
                        }
                    }
                    continue;
                }
                Ok(Cmd::Command(c)) => {
                    command(&app, &manager, &c.session_id, c.action, c.position_ms);
                    next_poll = Instant::now() + Duration::from_millis(250);
                    continue;
                }
                Ok(Cmd::Volume(level)) => {
                    if let Some(v) = &volume {
                        let f = (level.min(100) as f32) / 100.0;
                        if let Err(e) = unsafe { v.SetMasterVolumeLevelScalar(f, std::ptr::null()) } {
                            report(&app, "media", format!("could not set the volume: {e}"));
                        }
                    }
                    next_poll = Instant::now() + Duration::from_millis(150);
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            next_poll = Instant::now() + Duration::from_secs(1);
            let Some(hub) = crate::hub::current(&app) else { continue };
            let reading = read(&manager, volume.as_ref(), &art);
            art = reading.art;
            let next = (reading.posted, reading.volume);
            if super::needs_update(last.as_ref(), &next, now_ms() as u64) {
                if let Err(e) = hub.media_set(next.0.clone(), next.1.clone()) {
                    report(&app, "media", format!("could not report what plays: {e}"));
                }
                last = Some(next);
            }
        }
    }

    fn endpoint_volume() -> Option<IAudioEndpointVolume> {
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
            dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
        }
    }

    fn read(manager: &Manager, volume: Option<&IAudioEndpointVolume>, known_art: &HashMap<String, Vec<u8>>) -> Reading {
        let mut posted = Vec::new();
        let mut art = HashMap::new();
        let current = manager.GetCurrentSession().ok().and_then(|s| s.SourceAppUserModelId().ok()).map(|h| h.to_string());
        if let Ok(list) = manager.GetSessions() {
            let mut seen: HashMap<String, u32> = HashMap::new();
            for s in list {
                let Some((p, key_bytes)) = session(&s, known_art) else { continue };
                let n = seen.entry(p.id.clone()).or_insert(0);
                *n += 1;
                let mut p = p;
                if *n > 1 {
                    p.id = format!("{}#{n}", p.id);
                }
                if let (Some(k), Some(b)) = (&p.art_key, key_bytes) {
                    art.insert(k.clone(), b);
                }
                posted.push(p);
            }
        }
        // The one Windows treats as current comes first.
        if let Some(cur) = current {
            if let Some(i) = posted.iter().position(|p| p.app_id == cur) {
                let c = posted.remove(i);
                posted.insert(0, c);
            }
        }
        posted.truncate(16);
        let volume = volume.and_then(|v| unsafe {
            let level = v.GetMasterVolumeLevelScalar().ok()?;
            let muted = v.GetMute().ok()?.as_bool();
            Some(MediaVolume { level: (level * 100.0).round() as u32, max: 100, muted })
        });
        Reading { posted, volume, art }
    }

    fn session(s: &Session, known_art: &HashMap<String, Vec<u8>>) -> Option<(PostedMediaSession, Option<Vec<u8>>)> {
        let app_id = s.SourceAppUserModelId().ok()?.to_string();
        let info = s.GetPlaybackInfo().ok()?;
        let state = match info.PlaybackStatus().ok()? {
            Status::Playing => MediaPlayback::Playing,
            Status::Paused => MediaPlayback::Paused,
            Status::Changing | Status::Opened => MediaPlayback::Buffering,
            _ => MediaPlayback::Stopped,
        };
        let props = s.TryGetMediaPropertiesAsync().and_then(|o| o.join()).ok()?;
        let title = props.Title().map(|h| h.to_string()).unwrap_or_default();
        if title.trim().is_empty() && state == MediaPlayback::Stopped {
            return None;
        }
        let artist = props.Artist().map(|h| h.to_string()).unwrap_or_default();
        let album = props.AlbumTitle().map(|h| h.to_string()).unwrap_or_default();
        let c = info.Controls().ok()?;
        let on = |r: windows::core::Result<bool>| r.unwrap_or(false);
        let actions = super::actions_from(
            on(c.IsPlayEnabled()),
            on(c.IsPauseEnabled()),
            on(c.IsPlayPauseToggleEnabled()),
            on(c.IsNextEnabled()),
            on(c.IsPreviousEnabled()),
            on(c.IsPlaybackPositionEnabled()),
            on(c.IsStopEnabled()),
        );
        let rate = info.PlaybackRate().ok().and_then(|r| r.Value().ok()).unwrap_or(1.0);
        let (duration_ms, position_ms, position_at) = match s.GetTimelineProperties() {
            Ok(t) => {
                let end = t.EndTime().map(|d| d.Duration).unwrap_or(0) - t.StartTime().map(|d| d.Duration).unwrap_or(0);
                let pos = t.Position().map(|d| d.Duration).unwrap_or(0);
                let at = t.LastUpdatedTime().map(|d| d.UniversalTime).unwrap_or(0);
                let at_ms = if at > UNIX_EPOCH_TICKS { ((at - UNIX_EPOCH_TICKS) / TICKS_PER_MS) as u64 } else { 0 };
                if end > 0 {
                    (Some((end / TICKS_PER_MS) as u64), Some((pos.max(0) / TICKS_PER_MS) as u64), at_ms)
                } else {
                    (None, None, at_ms)
                }
            }
            Err(_) => (None, None, 0),
        };
        let art_key = format!("{:016x}", fnv1a64(&[app_id.as_bytes(), title.as_bytes(), artist.as_bytes(), album.as_bytes()]));
        let bytes = known_art.get(&art_key).cloned().or_else(|| thumbnail(&props));
        let art_key = bytes.as_ref().map(|_| art_key);
        Some((
            PostedMediaSession {
                id: app_id.clone(),
                app_name: super::app_name(&app_id),
                app_id,
                title,
                artist,
                album,
                duration_ms,
                position_ms,
                position_at,
                rate,
                state,
                actions,
                art_key,
            },
            bytes,
        ))
    }

    fn thumbnail(props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties) -> Option<Vec<u8>> {
        let r = props.Thumbnail().ok()?;
        let stream = r.OpenReadAsync().and_then(|o| o.join()).ok()?;
        let size = stream.Size().ok()? as usize;
        if size == 0 || size > super::MAX_ART_BYTES {
            return None;
        }
        let reader = DataReader::CreateDataReader(&stream).ok()?;
        let loaded = reader.LoadAsync(size as u32).and_then(|o| o.join()).ok()? as usize;
        let mut buf = vec![0u8; loaded];
        reader.ReadBytes(&mut buf).ok()?;
        super::is_png_or_jpeg(&buf).then_some(buf)
    }

    fn command(app: &AppHandle, manager: &Manager, id: &str, action: MediaAction, position_ms: Option<u64>) {
        let base = id.split('#').next().unwrap_or(id);
        let Ok(list) = manager.GetSessions() else { return };
        let Some(s) = list.into_iter().find(|s| s.SourceAppUserModelId().map(|h| h == base).unwrap_or(false)) else {
            report(app, "media", format!("no media session {id}"));
            return;
        };
        let r = match action {
            MediaAction::Play => s.TryPlayAsync(),
            MediaAction::Pause => s.TryPauseAsync(),
            MediaAction::Toggle => s.TryTogglePlayPauseAsync(),
            MediaAction::Next => s.TrySkipNextAsync(),
            MediaAction::Previous => s.TrySkipPreviousAsync(),
            MediaAction::Stop => s.TryStopAsync(),
            MediaAction::Seek => s.TryChangePlaybackPositionAsync(position_ms.unwrap_or(0) as i64 * TICKS_PER_MS),
        }
        .and_then(|o| o.join());
        if let Err(e) = r {
            report(app, "media", format!("{action:?} on {id} failed: {e}"));
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::sync::mpsc;

    use tauri::AppHandle;

    use super::Cmd;

    /// Linux (MPRIS) is not built yet: nothing is reported and commands are ignored.
    pub fn run(_app: AppHandle, rx: mpsc::Receiver<Cmd>) {
        while rx.recv().is_ok() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(title: &str, state: MediaPlayback, pos: u64, at: u64) -> PostedMediaSession {
        PostedMediaSession {
            id: "Spotify.exe".into(),
            app_id: "Spotify.exe".into(),
            app_name: "Spotify".into(),
            title: title.into(),
            artist: "The Paper Lanterns".into(),
            album: String::new(),
            duration_ms: Some(225_000),
            position_ms: Some(pos),
            position_at: at,
            rate: 1.0,
            state,
            actions: vec![MediaAction::Toggle],
            art_key: None,
        }
    }

    #[test]
    fn a_position_that_moves_with_time_is_not_news_but_a_seek_is() {
        let a = (vec![s("Slow Tide", MediaPlayback::Playing, 10_000, 1_000)], None);
        // One second later the player reports 11 s at the new time: what a viewer already shows.
        let b = (vec![s("Slow Tide", MediaPlayback::Playing, 11_000, 2_000)], None);
        assert!(!needs_update(Some(&a), &b, 2_000));
        // A seek to 90 s.
        let c = (vec![s("Slow Tide", MediaPlayback::Playing, 90_000, 2_000)], None);
        assert!(needs_update(Some(&a), &c, 2_000));
        // Paused, another title, a volume change: always news.
        assert!(needs_update(Some(&a), &(vec![s("Slow Tide", MediaPlayback::Paused, 11_000, 2_000)], None), 2_000));
        assert!(needs_update(Some(&a), &(vec![s("Harbour", MediaPlayback::Playing, 0, 2_000)], None), 2_000));
        assert!(needs_update(Some(&a), &(a.0.clone(), Some(MediaVolume { level: 40, max: 100, muted: false })), 2_000));
        assert!(needs_update(None, &a, 0));
    }

    #[test]
    fn app_names_read_well() {
        assert_eq!(app_name("Spotify.exe"), "Spotify");
        assert_eq!(app_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "Media Player");
        assert_eq!(app_name("MSEdge"), "Microsoft Edge");
        assert_eq!(app_name("Contoso.Player_abc!App"), "App");
        assert_eq!(app_name("Tidal.exe"), "Tidal");
    }

    #[test]
    fn pictures_and_controls() {
        assert!(is_png_or_jpeg(&[0x89, b'P', b'N', b'G', 0x0D]));
        assert!(is_png_or_jpeg(&[0xFF, 0xD8, 0xFF, 0xE0]));
        assert!(!is_png_or_jpeg(b"GIF89a"));
        assert_eq!(actions_from(true, true, false, true, false, false, false), vec![MediaAction::Play, MediaAction::Pause, MediaAction::Toggle, MediaAction::Next]);
        assert!(actions_from(false, false, false, false, false, false, false).is_empty());
    }
}
