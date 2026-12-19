use crate::downloads::save_json;
use lofty::{
    config::ParseOptions,
    file::{AudioFile, TaggedFileExt},
    probe::Probe,
    tag::Accessor,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

const MAX_TRACKS: usize = 50_000;
const MAX_SCAN_ENTRIES: usize = 250_000;

#[derive(Clone)]
pub struct MusicLibrary {
    file: PathBuf,
    lock: Arc<Mutex<()>>,
}

#[derive(Default, Deserialize, Serialize)]
pub struct Library {
    folders: Vec<Folder>,
}

#[derive(Deserialize, Serialize)]
struct Folder {
    id: Uuid,
    path: PathBuf,
    tracks: Vec<Track>,
    skipped: usize,
}

#[derive(Deserialize, Serialize)]
struct Track {
    path: PathBuf,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    track_number: Option<u32>,
    duration_ms: Option<u64>,
}

impl MusicLibrary {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            file: dir.join("music-library-v1.json"),
            lock: Arc::new(Mutex::new(())),
        }
    }

    fn load(&self) -> Result<Library, String> {
        match fs::read(&self.file) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| {
                "The music index could not be read. Its existing data was not changed.".into()
            }),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(Library::default()),
            Err(err) => Err(format!("Could not open the music index: {err}")),
        }
    }

    fn change(
        &self,
        action: impl FnOnce(&mut Library) -> Result<(), String>,
    ) -> Result<Library, String> {
        let _lock = self
            .lock
            .lock()
            .map_err(|_| "Music library is unavailable.")?;
        let mut library = self.load()?;
        action(&mut library)?;
        save_json(&self.file, &library)
            .map_err(|err| format!("Could not save the music index: {err}"))?;
        Ok(library)
    }

    fn add(&self, path: &Path) -> Result<Library, String> {
        let path = local_folder(path)?;
        self.change(|library| {
            if library.folders.len() >= 100 { return Err("The music library supports up to 100 folders.".into()); }
            if library.folders.iter().any(|folder| overlaps(&folder.path, &path)) {
                return Err("This folder overlaps one already in your library. Use Rescan on that folder or remove it from the index first.".into());
            }
            let remaining = MAX_TRACKS.saturating_sub(library.folders.iter().map(|f| f.tracks.len()).sum::<usize>());
            library.folders.push(scan(path, Uuid::new_v4(), remaining)?);
            Ok(())
        })
    }

    fn update(&self, id: Uuid, rescan: bool) -> Result<Library, String> {
        self.change(|library| {
            let index = library
                .folders
                .iter()
                .position(|f| f.id == id)
                .ok_or("Music folder not found.")?;
            if rescan {
                let path = &library.folders[index].path;
                if &local_folder(path)? != path {
                    return Err(
                        "The folder now points somewhere else. Import its new location separately."
                            .into(),
                    );
                }
                let n = library
                    .folders
                    .iter()
                    .filter(|f| f.id != id)
                    .map(|f| f.tracks.len())
                    .sum::<usize>();
                library.folders[index] = scan(path.clone(), id, MAX_TRACKS.saturating_sub(n))?;
            } else {
                // Removing a folder changes the index only. Never delete user audio.
                library.folders.remove(index);
            }
            Ok(())
        })
    }
}

fn overlaps(a: &Path, b: &Path) -> bool {
    let components = |path: &Path| {
        path.components()
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .collect::<Vec<_>>()
    };
    let (a, b) = (components(a), components(b));
    a.starts_with(&b) || b.starts_with(&a)
}

fn redirected(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.is_symlink()
    }
}

fn local_folder(path: &Path) -> Result<PathBuf, String> {
    let inspect_error = |err| format!("Could not open the music folder: {err}");
    let meta = fs::symlink_metadata(path).map_err(inspect_error)?;
    if redirected(&meta) || !meta.is_dir() {
        return Err("Choose a regular folder, not a link or junction.".into());
    }
    let path = path.canonicalize().map_err(inspect_error)?;
    #[cfg(windows)]
    if !matches!(path.components().next(), Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::VerbatimDisk(_) | std::path::Prefix::Disk(_)))
    {
        return Err("Choose a folder on a drive, not a network share.".into());
    }
    Ok(path)
}

fn scan(path: PathBuf, id: Uuid, remaining: usize) -> Result<Folder, String> {
    let top =
        fs::read_dir(&path).map_err(|err| format!("Could not scan the music folder: {err}"))?;
    let mut walk = vec![top];
    let mut tracks = Vec::new();
    let mut skipped = 0;
    let mut visited = 0;
    while let Some(dir) = walk.last_mut() {
        let Some(entry) = dir.next() else {
            walk.pop();
            continue;
        };
        visited += 1;
        if visited > MAX_SCAN_ENTRIES {
            return Err("Folder scan exceeded 250,000 entries. Import a smaller folder.".into());
        }
        let Ok(entry) = entry else {
            skipped += 1;
            continue;
        };
        let file = entry.path();
        let Ok(meta) = fs::symlink_metadata(&file) else {
            skipped += 1;
            continue;
        };
        if redirected(&meta) {
            skipped += 1;
            continue;
        }
        if meta.is_dir() {
            if walk.len() >= 64 {
                skipped += 1;
                continue;
            }
            match fs::read_dir(file) {
                Ok(child) => walk.push(child),
                Err(_) => skipped += 1,
            }
        } else if meta.is_file() && supported(&file) {
            match read_track(file) {
                Ok(track) => {
                    if tracks.len() >= remaining {
                        return Err("The music index supports up to 50,000 tracks. Import a smaller folder or remove another folder from the index.".into());
                    }
                    tracks.push(track);
                }
                Err(()) => skipped += 1,
            }
        }
    }
    tracks.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    Ok(Folder {
        id,
        path,
        tracks,
        skipped,
    })
}

fn supported(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "mp3" | "flac" | "wav" | "ogg" | "opus" | "m4a" | "aac" | "aiff" | "aif"
        )
    })
}

fn read_track(path: PathBuf) -> Result<Track, ()> {
    let mut options = ParseOptions::new();
    let file = Probe::open(&path)
        .map_err(|_| ())?
        .options(options.read_cover_art(false))
        .read()
        .map_err(|_| ())?;
    let tag = file.primary_tag().or_else(|| file.first_tag());
    let text = |value: std::borrow::Cow<'_, str>| {
        let text: String = value
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(512)
            .collect();
        (!text.trim().is_empty()).then_some(text)
    };
    let duration_ms = file.properties().duration().as_millis() as u64;
    Ok(Track {
        title: tag
            .and_then(|t| t.title())
            .and_then(text)
            .unwrap_or_else(|| {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            }),
        artist: tag.and_then(|t| t.artist()).and_then(text),
        album: tag.and_then(|t| t.album()).and_then(text),
        track_number: tag.and_then(|t| t.track()),
        duration_ms: (duration_ms > 0).then_some(duration_ms),
        path,
    })
}

async fn background(
    work: impl FnOnce() -> Result<Library, String> + Send + 'static,
) -> Result<Library, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| "Music indexing did not finish.".to_string())?
}

#[tauri::command]
pub async fn music_library(service: State<'_, MusicLibrary>) -> Result<Library, String> {
    let service = service.inner().clone();
    background(move || {
        let _lock = service
            .lock
            .lock()
            .map_err(|_| "Music library is unavailable.")?;
        service.load()
    })
    .await
}

#[tauri::command]
pub async fn import_music_folder(
    app: AppHandle,
    service: State<'_, MusicLibrary>,
) -> Result<Option<Library>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Choose a music folder")
        .pick_folder(move |path| {
            let _ = tx.send(path);
        });
    let Some(path) = rx
        .await
        .map_err(|_| "Could not open the music folder picker.")?
    else {
        return Ok(None);
    };
    let path = path
        .into_path()
        .map_err(|_| "Choose a filesystem folder.")?;
    let service = service.inner().clone();
    background(move || service.add(&path)).await.map(Some)
}

#[tauri::command]
pub async fn update_music_folder(
    service: State<'_, MusicLibrary>,
    id: Uuid,
    rescan: bool,
) -> Result<Library, String> {
    let service = service.inner().clone();
    background(move || service.update(id, rescan)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav() -> Vec<u8> {
        let mut bytes = b"RIFF".to_vec();
        bytes.extend(16036u32.to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes()); // PCM, mono
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(8000u32.to_le_bytes());
        bytes.extend(16000u32.to_le_bytes());
        bytes.extend(2u16.to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(16000u32.to_le_bytes());
        bytes.extend(vec![0; 16000]);
        bytes
    }

    #[test]
    fn scans_nested_audio_persists_rescans_and_removes_without_writing_audio() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Music");
        let sub = root.join("Album");
        fs::create_dir_all(&sub).unwrap();
        let file = sub.join("Song.WAV");
        let audio = wav();
        fs::write(&file, &audio).unwrap();
        fs::write(root.join("false.mp3"), b"not audio").unwrap();
        fs::write(root.join("note.txt"), b"not music").unwrap();
        let library = MusicLibrary::new(temp.path().to_owned());
        let imported = library.add(&root).unwrap();
        let folder = &imported.folders[0];
        assert_eq!(folder.tracks.len(), 1);
        assert_eq!(folder.skipped, 1);
        assert_eq!(folder.tracks[0].title, "Song");
        assert_eq!(folder.tracks[0].duration_ms, Some(1000));
        assert!(library.add(&sub).is_err());
        let id = folder.id;
        drop(library);
        let library = MusicLibrary::new(temp.path().to_owned());
        assert_eq!(library.load().unwrap().folders[0].id, id);
        let second = sub.join("Next.wav");
        fs::write(&second, &audio).unwrap();
        assert_eq!(library.update(id, true).unwrap().folders[0].tracks.len(), 2);
        fs::remove_file(second).unwrap();
        assert_eq!(library.update(id, true).unwrap().folders[0].tracks.len(), 1);
        assert!(library.update(id, false).unwrap().folders.is_empty());
        assert_eq!(fs::read(file).unwrap(), audio);
    }

    #[test]
    fn reads_embedded_wav_tags() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("fallback.wav");
        let mut audio = wav();
        let mut info = b"INFO".to_vec();
        for (id, value) in [
            (b"INAM", "Tagged Title"),
            (b"IART", "Tagged Artist"),
            (b"IPRD", "Tagged Album"),
        ] {
            let len = value.len() + 1;
            info.extend(id);
            info.extend((len as u32).to_le_bytes());
            info.extend(value.as_bytes());
            info.push(0);
            if len % 2 != 0 {
                info.push(0);
            }
        }
        audio.extend(b"LIST");
        audio.extend((info.len() as u32).to_le_bytes());
        audio.extend(info);
        let riff_len = (audio.len() - 8) as u32;
        audio[4..8].copy_from_slice(&riff_len.to_le_bytes());
        fs::write(&path, audio).unwrap();
        let track = read_track(path).unwrap();
        assert_eq!(track.title, "Tagged Title");
        assert_eq!(track.artist.as_deref(), Some("Tagged Artist"));
        assert_eq!(track.album.as_deref(), Some("Tagged Album"));
    }

    #[test]
    fn failed_rescan_preserves_the_previous_index() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("album");
        fs::create_dir(&root).unwrap();
        let library = MusicLibrary::new(temp.path().to_owned());
        let id = library.add(&root).unwrap().folders[0].id;
        fs::rename(&root, temp.path().join("moved")).unwrap();
        assert!(library.update(id, true).is_err());
        assert_eq!(library.load().unwrap().folders[0].id, id);
    }
}
