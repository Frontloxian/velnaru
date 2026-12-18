use crate::{direct, downloads, torrents};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::{fs, io::ErrorKind, path::PathBuf, sync::Mutex};
use tauri::{AppHandle, State};
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Source {
    Archive { url: String },
    TorrentLink { url: String },
    TorrentFile { name: String },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct Entry {
    id: Uuid,
    #[serde(flatten)]
    source: Source,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SavedSet {
    id: Uuid,
    name: String,
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Edit {
    Create { name: String },
    Rename { set: Uuid, name: String },
    Delete { set: Uuid },
    AddLink { set: Uuid, link: String },
    Remove { set: Uuid, entry: Uuid },
}

pub struct Sets {
    dir: PathBuf,
    lock: Mutex<()>,
}

impl Sets {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            lock: Mutex::new(()),
        }
    }

    fn load(&self) -> Result<Vec<SavedSet>, String> {
        match fs::read(self.dir.join("sets.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| {
                "Could not read the saved sets. Existing data was not changed.".into()
            }),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(format!("Could not read saved sets: {e}")),
        }
    }

    fn save(&self, sets: &[SavedSet]) -> Result<(), String> {
        fs::create_dir_all(&self.dir).map_err(storage_error)?;
        downloads::save_json(&self.dir.join("sets.json"), &sets).map_err(storage_error)
    }

    fn metadata_path(&self, id: Uuid) -> PathBuf {
        self.dir.join(format!("{id}.torrent"))
    }

    pub fn metadata(&self, id: Uuid) -> Result<Vec<u8>, String> {
        let _lock = self.lock.lock().expect("saved sets lock");
        if !self
            .load()?
            .iter()
            .flat_map(|set| &set.entries)
            .any(|entry| entry.id == id && matches!(entry.source, Source::TorrentFile { .. }))
        {
            return Err("This imported torrent is no longer in a saved set.".into());
        }
        torrents::read_metadata(&self.metadata_path(id))
    }

    fn edit(&self, edit: Edit) -> Result<Vec<SavedSet>, String> {
        let _lock = self.lock.lock().expect("saved sets lock");
        let mut sets = self.load()?;
        let mut removed = Vec::new();
        match edit {
            Edit::Create { name } => {
                if sets.len() >= 100 {
                    return Err("You can save up to 100 sets.".into());
                }
                sets.push(SavedSet {
                    id: Uuid::new_v4(),
                    name: set_name(&name)?,
                    entries: Vec::new(),
                });
            }
            Edit::Rename { set, name } => find(&mut sets, set)?.name = set_name(&name)?,
            Edit::Delete { set } => {
                let index = sets
                    .iter()
                    .position(|s| s.id == set)
                    .ok_or("Saved set not found.")?;
                removed.extend(sets.remove(index).entries);
            }
            Edit::AddLink { set, link } => {
                let source = parse_link(&link)?;
                let entries = &mut find(&mut sets, set)?.entries;
                if entries.iter().any(|e| e.source == source) {
                    return Err("That link is already in this set.".into());
                }
                append(
                    entries,
                    Entry {
                        id: Uuid::new_v4(),
                        source,
                    },
                )?;
            }
            Edit::Remove { set, entry } => {
                let entries = &mut find(&mut sets, set)?.entries;
                let index = entries
                    .iter()
                    .position(|e| e.id == entry)
                    .ok_or("Saved entry not found.")?;
                removed.push(entries.remove(index));
            }
        }
        self.save(&sets)?;
        for entry in removed {
            if matches!(entry.source, Source::TorrentFile { .. }) {
                let _ = fs::remove_file(self.metadata_path(entry.id));
            }
        }
        Ok(sets)
    }

    fn import(&self, set: Uuid, name: String, bytes: &[u8]) -> Result<Vec<SavedSet>, String> {
        let _lock = self.lock.lock().expect("saved sets lock");
        let mut sets = self.load()?;
        let entries = &mut find(&mut sets, set)?.entries;
        let meta = librqbit::torrent_from_bytes(bytes)
            .map_err(|_| "This is not a readable BitTorrent v1 file.")?;
        for entry in entries.iter() {
            if matches!(entry.source, Source::TorrentFile { .. })
                && torrents::read_metadata(&self.metadata_path(entry.id))
                    .ok()
                    .as_deref()
                    .and_then(|b| librqbit::torrent_from_bytes(b).ok().map(|t| t.info_hash))
                    == Some(meta.info_hash)
            {
                return Err("This torrent is already imported in the set.".into());
            }
        }
        let id = Uuid::new_v4();
        append(
            entries,
            Entry {
                id,
                source: Source::TorrentFile { name },
            },
        )?;
        let path = self.metadata_path(id);
        use std::io::Write;
        let mut temp = tempfile::NamedTempFile::new_in(&self.dir).map_err(storage_error)?;
        temp.write_all(bytes)
            .and_then(|_| temp.as_file().sync_all())
            .map_err(storage_error)?;
        temp.persist_noclobber(&path)
            .map_err(|e| storage_error(e.error))?;
        if let Err(e) = self.save(&sets) {
            let _ = fs::remove_file(path);
            return Err(e);
        }
        Ok(sets)
    }
}

fn find(sets: &mut [SavedSet], id: Uuid) -> Result<&mut SavedSet, String> {
    sets.iter_mut()
        .find(|s| s.id == id)
        .ok_or_else(|| "Saved set not found.".into())
}

fn append(entries: &mut Vec<Entry>, entry: Entry) -> Result<(), String> {
    if entries.len() >= 100 {
        return Err("A set can contain up to 100 entries.".into());
    }
    entries.push(entry);
    Ok(())
}

fn storage_error(e: std::io::Error) -> String {
    format!("Could not save download sets: {e}")
}

fn set_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err("Enter a set name between 1 and 80 characters.".into());
    }
    Ok(name.into())
}

fn parse_link(link: &str) -> Result<Source, String> {
    if link.len() > 8192 {
        return Err("The link is too long.".into());
    }
    let mut url = Url::parse(link.trim())
        .map_err(|_| "Enter a magnet, .torrent URL or Internet Archive item link.")?;
    if url.scheme() == "magnet" {
        if librqbit::Magnet::parse(url.as_str())
            .ok()
            .and_then(|magnet| magnet.as_id20())
            .is_none()
        {
            return Err("Enter a BitTorrent v1 magnet link.".into());
        }
        return Ok(Source::TorrentLink { url: url.into() });
    }
    if direct::allowed(&url) {
        url.set_fragment(None);
        let parts: Vec<_> = url.path().trim_end_matches('/').split('/').collect();
        if matches!(url.host_str(), Some("archive.org" | "www.archive.org")) && url.port().is_none()
        {
            if let ["", "details" | "download", item] = parts.as_slice() {
                if crate::sources::slug(item) {
                    return Ok(Source::Archive {
                        url: format!("https://archive.org/details/{item}"),
                    });
                }
            }
        }
        if url.path().to_ascii_lowercase().ends_with(".torrent") {
            return Ok(Source::TorrentLink { url: url.into() });
        }
    }
    Err("Use a magnet, an HTTP(S) link ending in .torrent, or an Internet Archive item URL.".into())
}

#[tauri::command]
pub fn saved_sets(service: State<'_, Sets>) -> Result<Vec<SavedSet>, String> {
    let _lock = service.lock.lock().expect("saved sets lock");
    service.load()
}

#[tauri::command]
pub fn edit_saved_set(service: State<'_, Sets>, edit: Edit) -> Result<Vec<SavedSet>, String> {
    service.edit(edit)
}

#[tauri::command]
pub async fn import_saved_torrent(
    app: AppHandle,
    service: State<'_, Sets>,
    set: Uuid,
) -> Result<Option<Vec<SavedSet>>, String> {
    let Some(path) = torrents::pick_metadata(&app).await? else {
        return Ok(None);
    };
    let bytes = torrents::read_metadata(&path)?;
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .take(150)
        .collect();
    service.import(set, name, &bytes).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_persists_links_and_an_independent_torrent_copy() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("sets");
        let service = Sets::new(dir.clone());
        let id = service
            .edit(Edit::Create {
                name: "  Weekend  ".into(),
            })
            .unwrap()[0]
            .id;
        let archive = "https://www.archive.org/download/xfetch/?ignore=1";
        service
            .edit(Edit::AddLink {
                set: id,
                link: archive.into(),
            })
            .unwrap();
        assert!(service
            .edit(Edit::AddLink {
                set: id,
                link: "https://archive.org/details/xfetch".into()
            })
            .is_err());
        let magnet = "magnet:?xt=urn:btih:0123456789012345678901234567890123456789";
        service
            .edit(Edit::AddLink {
                set: id,
                link: magnet.into(),
            })
            .unwrap();
        let mut torrent =
            b"d4:infod6:lengthi1e4:name5:a.bin12:piece lengthi16384e6:pieces20:".to_vec();
        torrent.extend([0; 20]);
        torrent.extend_from_slice(b"ee");
        assert!(service
            .import(id, "invalid.torrent".into(), b"invalid")
            .is_err());
        let before = service
            .import(id, "local.torrent".into(), &torrent)
            .unwrap();
        let file = before[0].entries[2].id;
        assert!(service
            .import(id, "renamed.torrent".into(), &torrent)
            .is_err());
        drop(service);
        let service = Sets::new(dir.clone());
        assert_eq!(service.load().unwrap(), before);
        assert_eq!(before[0].name, "Weekend");
        assert_eq!(service.metadata(file).unwrap(), torrent);
        assert!(!temp.path().join("torrents-v1").exists());
        service
            .edit(Edit::Remove {
                set: id,
                entry: file,
            })
            .unwrap();
        assert!(service.metadata(file).is_err());
        assert!(!service.metadata_path(file).exists());
        assert_eq!(service.load().unwrap()[0].entries.len(), 2);
    }

    #[test]
    fn saved_links_do_not_accept_other_hosts_as_archive_or_credentials() {
        for value in [
            "https://evil.test/details/xfetch",
            "https://user:pass@archive.org/details/xfetch",
            "https://archive.org/download/x/file.pdf",
            "magnet:?dn=missing",
        ] {
            assert!(parse_link(value).is_err(), "{value}");
        }
        assert!(
            matches!(parse_link("https://example.org/X.TORRENT?token=x#fragment").unwrap(), Source::TorrentLink { url } if url.ends_with("?token=x"))
        );
    }
}
