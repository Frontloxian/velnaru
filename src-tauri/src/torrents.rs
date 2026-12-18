use crate::{direct, downloads};
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig, ListOnlyResponse,
    ManagedTorrent, Session, SessionOptions,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::{Mutex, OnceCell};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const MAX_METADATA: usize = 4 * 1024 * 1024;
const MAX_FILES: usize = 2_000;

#[derive(Clone, Serialize)]
struct File {
    id: usize,
    path: PathBuf,
    bytes: u64,
}

#[derive(Serialize)]
pub struct Preview {
    token: Uuid,
    name: String,
    files: Vec<File>,
}

struct Pending {
    preview: Preview,
    hash: String,
    metadata: Vec<u8>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    id: Uuid,
    hash: String,
    name: String,
    folder: PathBuf,
    selected: Vec<usize>,
    total: u64,
    seed: bool,
    #[serde(default)]
    complete: bool,
}

#[derive(Serialize)]
pub struct Row {
    id: Uuid,
    name: String,
    folder: PathBuf,
    state: String,
    total: u64,
    bytes: Option<u64>,
    uploaded: u64,
    seeding_enabled: bool,
    download_speed: u64,
    upload_speed: u64,
    error: Option<String>,
}

struct Active {
    handle: Arc<ManagedTorrent>,
    observer: CancellationToken,
}

#[derive(Default)]
struct Queue {
    entries: Vec<Entry>,
    loaded: bool,
    active: HashMap<Uuid, Active>,
}

#[derive(Clone)]
pub struct Torrents(Arc<Inner>);

struct Inner {
    dir: PathBuf,
    session: OnceCell<Arc<Session>>,
    inspection: Mutex<Option<Pending>>,
    queue: Mutex<Queue>,
}

impl Torrents {
    pub fn new(dir: PathBuf) -> Self {
        Self(Arc::new(Inner {
            dir,
            session: OnceCell::new(),
            inspection: Mutex::new(None),
            queue: Mutex::new(Queue::default()),
        }))
    }

    async fn session(&self) -> Result<&Arc<Session>, String> {
        self.0
            .session
            .get_or_try_init(|| async {
                Session::new_with_opts(
                    self.0.dir.clone(),
                    SessionOptions {
                        dht: Some(DhtSessionConfig {
                            persistence: None,
                            ..Default::default()
                        }),
                        listen: Some(librqbit::ListenerOptions::default()),
                        disable_local_service_discovery: true,
                        peer_limit: Some(40),
                        ..Default::default()
                    },
                )
                .await
                .map_err(|_| "Could not start the torrent engine.".into())
            })
            .await
    }

    fn metadata_path(&self, id: Uuid) -> PathBuf {
        self.0.dir.join(format!("{id}.torrent"))
    }

    async fn open_queue(&self) -> Result<tokio::sync::MutexGuard<'_, Queue>, String> {
        let mut queue = self.0.queue.lock().await;
        if queue.loaded {
            return Ok(queue);
        }
        queue.entries = match fs::read(self.0.dir.join("queue.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|_| "The saved torrent queue could not be read.")?,
            Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(format!("Could not open the torrent queue: {e}")),
        };
        queue.loaded = true;
        Ok(queue)
    }

    fn save(&self, queue: &Queue) -> Result<(), String> {
        downloads::save_json(&self.0.dir.join("queue.json"), &queue.entries)
            .map_err(|e| format!("Could not save the torrent queue: {e}"))
    }

    // A finished, non-seeding job can be queued again into a fresh folder.
    // Leave the old row and files intact; only release its paused engine handle.
    async fn allow_requeue(&self, queue: &mut Queue, hash: &str) -> Result<(), String> {
        let mut detached = None;
        for entry in queue.entries.iter().filter(|entry| entry.hash == hash) {
            if !entry.complete || entry.seed {
                return Err(
                    "This torrent is already in the queue (unfinished or configured to seed)."
                        .into(),
                );
            }
            if let Some(active) = queue.active.get(&entry.id) {
                if !matches!(
                    active.handle.stats().state,
                    librqbit::TorrentStatsState::Paused
                ) {
                    return Err("The previous torrent has not stopped yet.".into());
                }
                detached = Some((entry.id, active.handle.id()));
            }
        }
        if let Some((id, handle)) = detached {
            self.session()
                .await?
                .delete(handle.into(), false)
                .await
                .map_err(|_| "Could not release the completed torrent from the engine.")?;
            if let Some(active) = queue.active.remove(&id) {
                active.observer.cancel();
            }
        }
        Ok(())
    }

    async fn start(&self, queue: &mut Queue, entry: &Entry) -> Result<(), String> {
        let session = self.session().await?;
        let handle = if let Some(active) = queue.active.get(&entry.id) {
            session
                .unpause(&active.handle)
                .await
                .map_err(|_| "Could not resume this torrent.")?;
            active.handle.clone()
        } else {
            let bytes = read_metadata(&self.metadata_path(entry.id))?;
            let info = inspect(session, AddTorrent::from_bytes(bytes)).await?;
            if info.info_hash.as_string() != entry.hash {
                return Err("Saved torrent metadata does not match this entry.".into());
            }
            let files = file_list(&info)?;
            verify_destination(&entry.folder, &files)?;
            let folder = entry
                .folder
                .to_str()
                .ok_or("This destination path is not supported.")?;
            match session
                .add_torrent(
                    AddTorrent::from_bytes(info.torrent_bytes),
                    Some(AddTorrentOptions {
                        only_files: Some(entry.selected.clone()),
                        output_folder: Some(folder.into()),
                        overwrite: true, // Only in a folder created for this job; checked above on every reopen.
                        ..Default::default()
                    }),
                )
                .await
                .map_err(|_| "Could not start this torrent.")?
            {
                AddTorrentResponse::Added(_, handle) => handle,
                _ => return Err("This torrent is already managed by the engine.".into()),
            }
        };
        let observer = CancellationToken::new();
        if let Some(old) = queue.active.insert(
            entry.id,
            Active {
                handle: handle.clone(),
                observer: observer.clone(),
            },
        ) {
            old.observer.cancel();
        }
        let service = self.clone();
        let entry = entry.clone();
        tokio::spawn(async move {
            let done = tokio::select! {
                biased;
                _ = observer.cancelled() => return,
                done = handle.wait_until_completed() => done,
            };
            if done.is_err() {
                return;
            }
            let Ok(mut queue) = service.open_queue().await else {
                return;
            };
            if observer.is_cancelled() {
                return;
            }
            if let Ok(paths) = handle.with_metadata(|metadata| {
                entry
                    .selected
                    .iter()
                    .filter_map(|id| metadata.file_infos.get(*id))
                    .map(|file| entry.folder.join(&file.relative_filename))
                    .collect::<Vec<_>>()
            }) {
                for path in paths {
                    if check_disk_path(&path, false, false).is_ok() {
                        let _ = downloads::mark_internet_zone(&path);
                    }
                }
            }
            if !entry.seed {
                if let Some(session) = service.0.session.get() {
                    let _ = session.pause(&handle).await;
                }
            }
            if let Some(saved) = queue.entries.iter_mut().find(|e| e.id == entry.id) {
                saved.complete = true;
                let _ = service.save(&queue);
            }
        });
        Ok(())
    }
}

async fn inspect(
    session: &Arc<Session>,
    source: AddTorrent<'_>,
) -> Result<ListOnlyResponse, String> {
    let work = session.add_torrent(
        source,
        Some(AddTorrentOptions {
            list_only: true,
            ..Default::default()
        }),
    );
    match tokio::time::timeout(Duration::from_secs(45), work).await {
        Ok(Ok(AddTorrentResponse::ListOnly(result))) => Ok(result),
        Ok(Ok(_)) => Err("This torrent is already in the queue.".into()),
        Ok(Err(_)) => Err("Could not read BitTorrent v1 metadata. Check the file or magnet link.".into()),
        Err(_) => Err("No peer supplied torrent metadata within 45 seconds. Try again or open a .torrent file.".into()),
    }
}

fn file_list(info: &ListOnlyResponse) -> Result<Vec<File>, String> {
    let mut files = Vec::new();
    let mut paths = HashSet::new();
    let mut directories = HashSet::new();
    for (id, file) in info.info.iter_file_details().enumerate() {
        if id >= MAX_FILES {
            return Err("This preview supports up to 2,000 entries in a torrent.".into());
        }
        if file.attrs().padding {
            continue;
        }
        let path = file.filename.to_pathbuf();
        if file.attrs().symlink
            || path.as_os_str().is_empty()
            || !file
                .filename
                .iter_components()
                .all(|part| direct::safe_name(&part))
        {
            return Err("This torrent contains a path that is not safe on Windows.".into());
        }
        let key = path.to_string_lossy().to_uppercase();
        if directories.contains(&key) || !paths.insert(key) {
            return Err("This torrent contains conflicting paths.".into());
        }
        for parent in path
            .ancestors()
            .skip(1)
            .take_while(|p| !p.as_os_str().is_empty())
        {
            let key = parent.to_string_lossy().to_uppercase();
            if paths.contains(&key) {
                return Err("This torrent contains conflicting paths.".into());
            }
            directories.insert(key);
        }
        files.push(File {
            id,
            path,
            bytes: file.len,
        });
    }
    if files.is_empty() {
        return Err("This torrent contains no selectable files.".into());
    }
    Ok(files)
}

fn check_disk_path(path: &Path, directory: bool, missing_ok: bool) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            #[cfg(windows)]
            let reparse = {
                use std::os::windows::fs::MetadataExt;
                meta.file_attributes() & 0x400 != 0
            };
            #[cfg(not(windows))]
            let reparse = meta.is_symlink();
            if reparse
                || !(if directory {
                    meta.is_dir()
                } else {
                    meta.is_file()
                })
            {
                return Err("The torrent destination contains a redirected path or an unexpected file type.".into());
            }
            Ok(())
        }
        Err(e) if missing_ok && e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Could not access the torrent destination: {e}")),
    }
}

fn verify_destination(root: &Path, files: &[File]) -> Result<(), String> {
    check_disk_path(root, true, false)?;
    if root.canonicalize().ok().as_deref() != Some(root) {
        return Err("The torrent destination has moved or is redirected.".into());
    }
    for file in files {
        let full = root.join(&file.path);
        for parent in full.ancestors().skip(1).take_while(|p| *p != root) {
            check_disk_path(parent, true, true)?;
        }
        check_disk_path(&full, false, true)?;
    }
    Ok(())
}

pub(crate) fn read_metadata(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take((MAX_METADATA + 1) as u64).read_to_end(&mut bytes))
        .map_err(|e| format!("Could not read the .torrent file: {e}"))?;
    if bytes.len() > MAX_METADATA {
        return Err("The .torrent file exceeds 4 MiB.".into());
    }
    Ok(bytes)
}

pub(crate) async fn pick_metadata(app: &AppHandle) -> Result<Option<PathBuf>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter("Torrent", &["torrent"])
        .pick_file(move |path| {
            let _ = tx.send(path);
        });
    rx.await
        .map_err(|_| "Could not open the torrent file picker.")?
        .map(|path| {
            path.into_path()
                .map_err(|_| "Choose a local .torrent file.".into())
        })
        .transpose()
}

#[tauri::command]
pub async fn inspect_torrent(
    app: AppHandle,
    service: State<'_, Torrents>,
    downloads: State<'_, downloads::Downloads>,
    link: Option<String>,
    sets: State<'_, crate::sets::Sets>,
    saved_file: Option<Uuid>,
) -> Result<Option<Preview>, String> {
    let mut pending = service
        .0
        .inspection
        .try_lock()
        .map_err(|_| "Another torrent is being opened.")?;
    let source = if let Some(id) = saved_file {
        AddTorrent::from_bytes(sets.metadata(id)?)
    } else if let Some(link) = link {
        if link.len() > 8192 {
            return Err("The torrent link is too long.".into());
        }
        let url = reqwest::Url::parse(link.trim())
            .map_err(|_| "Enter a magnet or HTTP(S) .torrent link.")?;
        match url.scheme() {
            "magnet" => AddTorrent::from_url(url.as_str().to_owned()),
            _ if direct::allowed(&url) => {
                let mut response = downloads
                    .client()
                    .get(url)
                    .timeout(Duration::from_secs(30))
                    .send()
                    .await
                    .map_err(|_| "Could not fetch the .torrent file.")?
                    .error_for_status()
                    .map_err(|_| "The .torrent server refused the download.")?;
                let mut bytes = Vec::new();
                while let Some(chunk) = response
                    .chunk()
                    .await
                    .map_err(|_| "The .torrent download was interrupted.")?
                {
                    if bytes.len() + chunk.len() > MAX_METADATA {
                        return Err("The .torrent file exceeds 4 MiB.".into());
                    }
                    bytes.extend_from_slice(&chunk);
                }
                AddTorrent::from_bytes(bytes)
            }
            _ => return Err("Enter a magnet or HTTP(S) .torrent link.".into()),
        }
    } else {
        let Some(path) = pick_metadata(&app).await? else {
            return Ok(None);
        };
        AddTorrent::from_bytes(read_metadata(&path)?)
    };
    let info = inspect(service.session().await?, source).await?;
    if info.torrent_bytes.len() > MAX_METADATA {
        return Err("Torrent metadata exceeds 4 MiB.".into());
    }
    let files = file_list(&info)?;
    let name: String = info
        .info
        .name()
        .map(|s| s.chars().take(150).collect())
        .unwrap_or_else(|| "Torrent".into());
    let token = Uuid::new_v4();
    *pending = Some(Pending {
        preview: Preview {
            token,
            name: name.clone(),
            files: files.clone(),
        },
        hash: info.info_hash.as_string(),
        metadata: info.torrent_bytes.to_vec(),
    });
    Ok(Some(Preview { token, name, files }))
}

#[tauri::command]
pub async fn queue_torrent(
    app: AppHandle,
    service: State<'_, Torrents>,
    token: Uuid,
    mut selected: Vec<usize>,
    seed: bool,
) -> Result<bool, String> {
    let mut pending = service
        .0
        .inspection
        .try_lock()
        .map_err(|_| "Another torrent is being opened.")?;
    let ready = pending
        .as_ref()
        .filter(|p| p.preview.token == token)
        .ok_or("Open this torrent again before queueing it.")?;
    if selected.is_empty() || selected.len() > MAX_FILES {
        return Err("Choose at least one file.".into());
    }
    selected.sort_unstable();
    selected.dedup();
    let mut total = 0u64;
    for id in &selected {
        let file = ready
            .preview
            .files
            .iter()
            .find(|f| f.id == *id)
            .ok_or("Invalid file selection.")?;
        total = total.saturating_add(file.bytes);
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Choose torrent download folder")
        .pick_folder(move |path| {
            let _ = tx.send(path);
        });
    let Some(parent) = rx.await.map_err(|_| "Could not open the folder picker.")? else {
        return Ok(false);
    };
    let mut queue = service.open_queue().await?;
    service.allow_requeue(&mut queue, &ready.hash).await?;
    let id = Uuid::new_v4();
    let parent = parent
        .into_path()
        .map_err(|_| "Choose a local folder.")?
        .canonicalize()
        .map_err(|_| "Could not open the selected folder.")?;
    let safe_name: String = ready
        .preview
        .name
        .chars()
        .take(45)
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let folder = parent.join(format!("{safe_name}-{}", &id.to_string()[..8]));
    fs::create_dir_all(&service.0.dir)
        .map_err(|e| format!("Could not create torrent storage: {e}"))?;
    let metadata = service.metadata_path(id);
    fs::write(&metadata, &ready.metadata)
        .map_err(|e| format!("Could not store torrent metadata: {e}"))?;
    if let Err(e) = fs::create_dir(&folder) {
        let _ = fs::remove_file(&metadata);
        return Err(format!("Could not create a separate torrent folder: {e}"));
    }
    let entry = Entry {
        id,
        hash: ready.hash.clone(),
        name: ready.preview.name.clone(),
        folder,
        selected,
        total,
        seed,
        complete: false,
    };
    queue.entries.push(entry.clone());
    if let Err(e) = service.save(&queue) {
        queue.entries.pop();
        let _ = fs::remove_file(metadata);
        let _ = fs::remove_dir(&entry.folder);
        return Err(e);
    }
    *pending = None;
    // Start errors leave a recoverable entry and its metadata in the queue.
    service.start(&mut queue, &entry).await.map_err(|e| {
        format!("Added to the queue, but could not start: {e} Use Resume to try again.")
    })?;
    Ok(true)
}

#[tauri::command]
pub async fn torrent_snapshot(service: State<'_, Torrents>) -> Result<Vec<Row>, String> {
    let queue = service.open_queue().await?;
    Ok(queue
        .entries
        .iter()
        .map(|entry| {
            let stats = queue.active.get(&entry.id).map(|a| a.handle.stats());
            let state = match &stats {
                Some(s) if s.error.is_some() => "error",
                Some(s)
                    if entry.seed
                        && s.finished
                        && matches!(s.state, librqbit::TorrentStatsState::Live) =>
                {
                    "seeding"
                }
                Some(s) if s.finished => "complete",
                Some(s)
                    if matches!(
                        s.state,
                        librqbit::TorrentStatsState::Initializing { paused: true }
                    ) =>
                {
                    "paused"
                }
                Some(s) => return make_row(entry, Some(s), &s.state.to_string()),
                None if entry.complete => "complete",
                None => "paused",
            };
            make_row(entry, stats.as_ref(), state)
        })
        .collect())
}

fn make_row(entry: &Entry, stats: Option<&librqbit::TorrentStats>, state: &str) -> Row {
    let live = stats.and_then(|s| s.live.as_ref());
    Row {
        id: entry.id,
        name: entry.name.clone(),
        folder: entry.folder.clone(),
        state: state.into(),
        total: entry.total,
        bytes: stats
            .map(|s| s.progress_bytes)
            .or_else(|| entry.complete.then_some(entry.total)),
        uploaded: stats.map_or(0, |s| s.uploaded_bytes),
        seeding_enabled: entry.seed,
        download_speed: live.map_or(0, |s| s.download_speed.as_bytes()),
        upload_speed: live.map_or(0, |s| s.upload_speed.as_bytes()),
        error: stats.and_then(|s| s.error.as_ref()).map(|_| {
            "The torrent engine could not continue. Check the destination and resume to retry."
                .into()
        }),
    }
}

#[tauri::command]
pub async fn torrent_control(
    service: State<'_, Torrents>,
    id: Uuid,
    action: String,
) -> Result<(), String> {
    let mut queue = service.open_queue().await?;
    let entry = queue
        .entries
        .iter()
        .find(|e| e.id == id)
        .cloned()
        .ok_or("Torrent not found.")?;
    match action.as_str() {
        "pause" => {
            let active = queue
                .active
                .get_mut(&id)
                .ok_or("This torrent is already paused.")?;
            let session = service.session().await?;
            session
                .pause(&active.handle)
                .await
                .map_err(|_| "Could not pause this torrent.")?;
            active.observer.cancel();
            Ok(())
        }
        "resume" if !entry.complete || entry.seed => service.start(&mut queue, &entry).await,
        _ => Err("This action is not available for the torrent.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn fixture(tracker: &str, first: &str) -> Vec<u8> {
        let mut bytes = format!("d8:announce{}:{}4:infod5:filesld6:lengthi16384e4:pathl{}:{}eed6:lengthi16384e4:pathl5:b.bineee4:name7:fixture12:piece lengthi16384e6:pieces40:", tracker.len(), tracker, first.len(), first).into_bytes();
        bytes.extend_from_slice(&[
            125, 182, 123, 172, 238, 236, 179, 164, 32, 191, 55, 167, 190, 202, 74, 69, 24, 95,
            143, 60,
        ]);
        bytes.extend_from_slice(&[
            121, 153, 111, 191, 89, 10, 173, 157, 167, 206, 47, 224, 72, 8, 35, 51, 25, 19, 182,
            240,
        ]);
        bytes.extend_from_slice(b"ee");
        bytes
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn magnet_selection_and_reopen_paused_against_loopback_peer() {
        let root = tempfile::tempdir().unwrap();
        let seed_dir = root.path().join("seed");
        let target = root.path().join("target");
        let state_dir = root.path().join("state");
        for path in [&seed_dir, &target, &state_dir] {
            fs::create_dir(path).unwrap();
        }
        let target = target.canonicalize().unwrap();
        fs::write(seed_dir.join("a.bin"), vec![b'A'; 16384]).unwrap();
        fs::write(seed_dir.join("b.bin"), vec![b'B'; 16384]).unwrap();
        let seeder = Session::new_with_opts(
            seed_dir.clone(),
            SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                listen: Some(librqbit::ListenerOptions {
                    listen_addr: ([127, 0, 0, 1], 0).into(),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let tracker = format!("http://{}/announce", listener.local_addr().unwrap());
        let port = seeder.listen_addr().unwrap().port().to_be_bytes();
        let serve = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = [0; 4096];
                if stream.read(&mut request).await.is_err() {
                    continue;
                }
                let mut body = b"d8:intervali60e5:peers6:".to_vec();
                body.extend([127, 0, 0, 1, port[0], port[1], b'e']);
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes()).await;
                let _ = stream.write_all(&body).await;
            }
        });
        let bytes = fixture(&tracker, "a.bin");
        let seed = seeder
            .add_torrent(
                AddTorrent::from_bytes(bytes.clone()),
                Some(AddTorrentOptions {
                    overwrite: true,
                    output_folder: Some(seed_dir.to_str().unwrap().into()),
                    ..Default::default()
                }),
            )
            .await
            .unwrap()
            .into_handle()
            .unwrap();
        tokio::time::timeout(Duration::from_secs(10), seed.wait_until_completed())
            .await
            .unwrap()
            .unwrap();
        let service = Torrents::new(state_dir.clone());
        let client = Session::new_with_opts(
            state_dir.clone(),
            SessionOptions {
                dht: None,
                disable_local_service_discovery: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert!(service.0.session.set(client.clone()).is_ok());
        let info = inspect(&client, AddTorrent::from_bytes(bytes))
            .await
            .unwrap();
        let files = file_list(&info).unwrap();
        assert_eq!(
            files
                .iter()
                .map(|f| f.path.to_str().unwrap())
                .collect::<Vec<_>>(),
            ["a.bin", "b.bin"]
        );
        let mut magnet = reqwest::Url::parse(&format!(
            "magnet:?xt=urn:btih:{}",
            seed.info_hash().as_string()
        ))
        .unwrap();
        magnet.query_pairs_mut().append_pair("tr", &tracker);
        let info = inspect(&client, AddTorrent::from_url(magnet.as_str()))
            .await
            .unwrap();
        assert_eq!(info.info_hash, seed.info_hash());
        assert!(!target.join("a.bin").exists());
        assert_eq!(client.with_torrents(|t| t.count()), 0);
        let unsafe_info = inspect(&client, AddTorrent::from_bytes(fixture(&tracker, "CON")))
            .await
            .unwrap();
        assert!(file_list(&unsafe_info).is_err());

        let entry = Entry {
            id: Uuid::new_v4(),
            hash: info.info_hash.as_string(),
            name: "fixture".into(),
            folder: target.clone(),
            selected: vec![1],
            total: 16384,
            seed: false,
            complete: false,
        };
        fs::write(service.metadata_path(entry.id), &info.torrent_bytes).unwrap();
        let mut queue = service.open_queue().await.unwrap();
        queue.entries.push(entry.clone());
        service.save(&queue).unwrap();
        drop(queue);
        drop(service);
        let reopened = Torrents::new(state_dir);
        let mut queue = reopened.open_queue().await.unwrap();
        assert_eq!(queue.entries[0].selected, [1]);
        assert!(queue.active.is_empty());
        assert!(reopened.0.session.get().is_none());
        assert!(reopened.0.session.set(client.clone()).is_ok());
        reopened.start(&mut queue, &entry).await.unwrap();
        drop(queue);
        tokio::time::timeout(Duration::from_secs(25), async {
            loop {
                if reopened.open_queue().await.unwrap().entries[0].complete {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(fs::read(target.join("b.bin")).unwrap(), vec![b'B'; 16384]);
        assert!(
            !target.join("a.bin").exists()
                || fs::metadata(target.join("a.bin")).unwrap().len() == 0
        );
        let queue = reopened.open_queue().await.unwrap();
        assert!(matches!(
            queue.active[&entry.id].handle.stats().state,
            librqbit::TorrentStatsState::Paused
        ));
        drop(queue);
        assert!(
            Torrents::new(reopened.0.dir.clone())
                .open_queue()
                .await
                .unwrap()
                .entries[0]
                .complete
        );
        let mut queue = reopened.open_queue().await.unwrap();
        reopened
            .allow_requeue(&mut queue, &entry.hash)
            .await
            .unwrap();
        assert!(!queue.active.contains_key(&entry.id));
        assert!(queue.entries[0].complete);
        assert_eq!(fs::read(target.join("b.bin")).unwrap(), vec![b'B'; 16384]);
        assert_eq!(client.with_torrents(|t| t.count()), 0);
        drop(queue);
        client.stop().await;
        seeder.stop().await;
        serve.abort();
    }
}
