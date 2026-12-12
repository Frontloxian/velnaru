use crate::{direct, parallel};
use reqwest::{header, Response, StatusCode, Url};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_notification::NotificationExt;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Queued,
    Downloading,
    Pausing,
    Paused,
    Failed,
    Complete,
}

#[derive(Clone, Serialize, Deserialize)]
struct Validator {
    etag: String,
    resource: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Job {
    id: Uuid,
    url: String,
    destination: PathBuf,
    status: Status,
    bytes: u64,
    total: Option<u64>,
    validator: Option<Validator>,
    message: Option<String>,
    #[serde(skip)]
    speed: u64,
}

impl Job {
    fn part(&self) -> PathBuf {
        self.destination
            .with_file_name(format!(".velnaru-{}.part", self.id))
    }
}

#[derive(Serialize)]
pub struct Row {
    id: Uuid,
    name: String,
    destination: String,
    status: Status,
    bytes: u64,
    total: Option<u64>,
    speed: u64,
    message: Option<String>,
}

#[derive(Serialize)]
pub struct Snapshot {
    jobs: Vec<Row>,
    storage_error: Option<String>,
    preferences: Preferences,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    parallel: bool,
    limit_kib: u32,
    notifications: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            parallel: true,
            limit_kib: 0,
            notifications: true,
        }
    }
}

struct Queue {
    jobs: Vec<Job>,
    active: Option<(Uuid, CancellationToken)>,
    preferences: Preferences,
    storage_error: Option<String>,
}

struct Inner {
    queue: Mutex<Queue>,
    file: PathBuf,
    http: reqwest::Client,
    app: Option<AppHandle>,
}

#[derive(Clone)]
pub struct Downloads(Arc<Inner>);

impl Downloads {
    pub fn new(dir: PathBuf, app: Option<AppHandle>) -> Result<Self, Box<dyn std::error::Error>> {
        fs::create_dir_all(&dir)?;
        let file = dir.join("downloads-v1.json");
        let preferences = match fs::read(dir.join("download-preferences-v1.json")) {
            Ok(bytes) => serde_json::from_slice::<Preferences>(&bytes).unwrap_or_default(),
            Err(_) => Preferences::default(),
        };

        let mut jobs: Vec<Job> = match fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        for job in &mut jobs {
            if matches!(
                job.status,
                Status::Downloading | Status::Pausing | Status::Queued
            ) {
                job.status = Status::Paused;
                job.message = Some("Restored after restart. Resume when ready.".into());
            }
            if matches!(job.status, Status::Paused | Status::Failed) {
                job.bytes = part_length(&job.part()).unwrap_or(0);
            }
        }
        Ok(Self(Arc::new(Inner {
            queue: Mutex::new(Queue {
                jobs,
                active: None,
                preferences,
                storage_error: None,
            }),
            file,
            http: direct::client()?,
            app,
        })))
    }

    pub fn client(&self) -> &reqwest::Client {
        &self.0.http
    }

    fn enqueue(&self, files: Vec<(Url, PathBuf)>) -> Result<(), String> {
        {
            let mut queue = self.lock();
            let key = |path: &Path| path.to_string_lossy().to_lowercase();
            let mut reserved: std::collections::HashSet<_> = queue
                .jobs
                .iter()
                .filter(|j| j.status != Status::Complete)
                .map(|j| key(&j.destination))
                .collect();
            for (_, destination) in &files {
                reject_existing(destination).map_err(|e| {
                    format!(
                        "{}: {e}",
                        destination
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                    )
                })?;
                if !reserved.insert(key(destination)) {
                    return Err(format!("Two downloads would use the same destination: {}. Choose another folder or select fewer files.", destination.file_name().unwrap_or_default().to_string_lossy()));
                }
            }
            let old_len = queue.jobs.len();
            queue
                .jobs
                .extend(files.into_iter().map(|(url, destination)| Job {
                    id: Uuid::new_v4(),
                    url: url.into(),
                    destination,
                    status: Status::Queued,
                    bytes: 0,
                    total: None,
                    validator: None,
                    message: None,
                    speed: 0,
                }));
            if let Err(e) = self.persist(&mut queue) {
                queue.jobs.truncate(old_len);
                return Err(e);
            }
        }
        self.pump();
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.0.queue.lock().expect("download queue lock poisoned")
    }

    fn persist(&self, queue: &mut Queue) -> Result<(), String> {
        let result = save_json(&self.0.file, &queue.jobs)
            .map_err(|e| format!("Could not save the download queue: {e}"));
        queue.storage_error = result.as_ref().err().cloned();
        result
    }

    fn pump(&self) {
        let (job, token, preferences) = {
            let mut queue = self.lock();
            if queue.active.is_some() || queue.storage_error.is_some() {
                return;
            }
            let Some(index) = queue.jobs.iter().position(|j| j.status == Status::Queued) else {
                return;
            };
            queue.jobs[index].status = Status::Downloading;
            queue.jobs[index].message = None;
            if self.persist(&mut queue).is_err() {
                queue.jobs[index].status = Status::Paused;
                return;
            }
            let token = CancellationToken::new();
            let job = queue.jobs[index].clone();
            queue.active = Some((job.id, token.clone()));
            (job, token, queue.preferences)
        };
        let service = self.clone();
        tauri::async_runtime::spawn(async move {
            let result = service.transfer(&job, &token, preferences).await;
            let notify = matches!(&result, Ok(true));
            let notify = {
                let mut queue = service.lock();
                let item = find(&mut queue, job.id).expect("active row exists");
                item.speed = 0;
                (item.status, item.message) = match result {
                    Ok(true) => (Status::Complete, None),
                    Ok(false) => (Status::Paused, None),
                    Err(message) => (Status::Failed, Some(message)),
                };
                if item.status != Status::Complete {
                    item.bytes = part_length(&job.part()).unwrap_or(0);
                }
                queue.active = None;
                let saved = service.persist(&mut queue).is_ok();
                queue.preferences.notifications && saved && notify
            };
            if notify {
                if let Some(app) = &service.0.app {
                    let name = job
                        .destination
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy();
                    let _ = app
                        .notification()
                        .builder()
                        .title("Download complete")
                        .body(name.as_ref())
                        .show();
                }
            }
            service.pump();
        });
    }

    async fn transfer(
        &self,
        job: &Job,
        token: &CancellationToken,
        mut preferences: Preferences,
    ) -> Result<bool, String> {
        if let Some(done) = self.transfer_attempt(job, token, preferences).await? {
            return Ok(done);
        }
        let retry = {
            let mut queue = self.lock();
            find(&mut queue, job.id)?.clone()
        };
        preferences.parallel = false;
        self.transfer_attempt(&retry, token, preferences)
            .await?
            .ok_or_else(|| "Single-connection fallback did not complete.".into())
    }

    // None asks the caller to retry via a single stream from the verified prefix.
    async fn transfer_attempt(
        &self,
        job: &Job,
        token: &CancellationToken,
        preferences: Preferences,
    ) -> Result<Option<bool>, String> {
        reject_existing(&job.destination)?;
        let part = job.part();
        let offset = part_length(&part).map_err(fs_error)?;
        let mut resumed = None;
        let mut full_response = None;
        if let Some(validator) = job.validator.as_ref().filter(|_| offset > 0) {
            let request = self
                .0
                .http
                .get(&job.url)
                .header(header::ACCEPT_ENCODING, "identity")
                .header(header::RANGE, format!("bytes={offset}-"))
                .header(header::IF_RANGE, &validator.etag);
            let Some(response) = send(request, token).await? else {
                return Ok(Some(false));
            };
            if let Some(total) =
                direct::resume_total(&response, offset, &validator.etag, &validator.resource)
                    .filter(|total| job.total.is_none_or(|known| known == *total))
            {
                resumed = Some((response, total));
            } else if response.status() == StatusCode::OK {
                full_response = Some(response);
            } else if response.status() != StatusCode::RANGE_NOT_SATISFIABLE {
                ensure_success(&response)?;
            }
        }
        let (mut response, start, total) = if let Some((response, total)) = resumed {
            (response, offset, Some(total))
        } else {
            let response = if let Some(response) = full_response {
                response
            } else {
                let request = self
                    .0
                    .http
                    .get(&job.url)
                    .header(header::ACCEPT_ENCODING, "identity");
                let Some(response) = send(request, token).await? else {
                    return Ok(Some(false));
                };
                response
            };
            ensure_success(&response)?;
            if response.status() != StatusCode::OK || !direct::identity(&response) {
                return Err("The server did not return a complete, unencoded file.".into());
            }
            let total = response.content_length();
            (response, 0, total)
        };
        if token.is_cancelled() {
            return Ok(Some(false));
        }
        let mut file = open_part(&part, offset, start).map_err(fs_error)?;
        if start > 0 {
            file.seek(io::SeekFrom::Start(start))
                .await
                .map_err(fs_error)?;
        } else {
            // Sync truncation before persisting the new representation's validator.
            file.sync_all().await.map_err(fs_error)?;
        }
        {
            let mut queue = self.lock();
            let item = find(&mut queue, job.id)?;
            item.bytes = start;
            item.total = total;
            item.validator = direct::etag(&response).map(|etag| Validator {
                etag,
                resource: response.url().to_string(),
            });
            item.message = (start == 0 && offset > 0)
                .then(|| "The server could not safely resume; restarted from zero.".into());
            self.persist(&mut queue)?;
        }

        if preferences.parallel && preferences.limit_kib == 0 && start == 0 {
            if let (Some(total), Some(etag)) = (
                total.filter(|n| *n >= parallel::MIN_SIZE),
                direct::etag(&response),
            ) {
                if response
                    .headers()
                    .get(header::ACCEPT_RANGES)
                    .is_some_and(|value| value.as_bytes().eq_ignore_ascii_case(b"bytes"))
                {
                    let resource = response.url().to_string();
                    drop(response);
                    let source = parallel::Source {
                        client: &self.0.http,
                        resource: &resource,
                        etag: &etag,
                        total,
                    };
                    let mut bytes = 0;
                    let mut sample = (Instant::now(), 0);
                    while bytes < total {
                        let Some(batch) = source.batch(bytes, token).await else {
                            file.sync_all().await.map_err(fs_error)?;
                            return if token.is_cancelled() {
                                Ok(Some(false))
                            } else {
                                Ok(None)
                            };
                        };
                        for part in batch {
                            file.write_all(&part).await.map_err(fs_error)?;
                            bytes += part.len() as u64;
                        }
                        self.report(job.id, bytes, &mut sample)?;
                    }
                    file.sync_all().await.map_err(fs_error)?;
                    drop(file);
                    return self.finish(job, token, bytes).map(Some);
                }
            }
        }

        let pace_start = tokio::time::Instant::now();
        let mut bytes = start;
        let mut sample = (Instant::now(), start);
        let stream_result = loop {
            let chunk = tokio::select! {
                biased;
                _ = token.cancelled() => break Ok(false),
                chunk = response.chunk() => chunk,
            };
            let chunk = match chunk {
                Ok(Some(chunk)) => chunk,
                Ok(None) => break Ok(true),
                Err(_) => {
                    break Err("Transfer interrupted. Retry to continue where supported.".to_owned())
                }
            };
            let next = bytes + chunk.len() as u64;
            if total.is_some_and(|total| next > total) {
                break Err("The server sent more bytes than expected.".into());
            }
            if preferences.limit_kib > 0 {
                let delay = Duration::from_secs_f64(
                    (next - start) as f64 / (u64::from(preferences.limit_kib) * 1024) as f64,
                );
                tokio::select! {
                    biased;
                    _ = token.cancelled() => break Ok(false),
                    _ = tokio::time::sleep_until(pace_start + delay) => {},
                }
            }
            if let Err(error) = file.write_all(&chunk).await {
                break Err(fs_error(error));
            }
            bytes = next;
            self.report(job.id, bytes, &mut sample)?;
        };
        file.flush().await.map_err(fs_error)?;
        file.sync_all().await.map_err(fs_error)?;
        drop(file);
        if !stream_result? || token.is_cancelled() {
            return Ok(Some(false));
        }
        if total.is_some_and(|total| bytes != total) {
            return Err("The server sent fewer bytes than expected.".into());
        }
        self.finish(job, token, bytes).map(Some)
    }

    fn report(&self, id: Uuid, bytes: u64, sample: &mut (Instant, u64)) -> Result<(), String> {
        let elapsed = sample.0.elapsed();
        if elapsed >= Duration::from_millis(400) {
            let mut queue = self.lock();
            let item = find(&mut queue, id)?;
            item.speed = ((bytes - sample.1) as f64 / elapsed.as_secs_f64()) as u64;
            item.bytes = bytes;
            *sample = (Instant::now(), bytes);
        }
        Ok(())
    }

    fn finish(&self, job: &Job, token: &CancellationToken, bytes: u64) -> Result<bool, String> {
        if token.is_cancelled() {
            return Ok(false);
        }
        let part = job.part();
        mark_internet_zone(&part).map_err(fs_error)?;
        direct::finish(&part, &job.destination).map_err(fs_error)?;
        let mut queue = self.lock();
        let item = find(&mut queue, job.id)?;
        item.bytes = bytes;
        item.total = Some(bytes);
        Ok(true)
    }
}

pub(crate) fn save_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let dir = path.parent().expect("AppData file has a parent directory");
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(temp.as_file_mut(), value)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[tauri::command]
pub fn save_download_preferences(
    service: State<'_, Downloads>,
    preferences: Preferences,
) -> Result<(), String> {
    if preferences.limit_kib > 1_048_576 {
        return Err("Enter a speed limit from 0 to 1,048,576 KiB/s.".into());
    }
    let mut queue = service.lock();
    save_json(
        &service
            .0
            .file
            .with_file_name("download-preferences-v1.json"),
        &preferences,
    )
    .map_err(|e| format!("Could not save download settings: {e}"))?;
    queue.preferences = preferences;
    Ok(())
}

fn part_length(path: &Path) -> io::Result<u64> {
    match fs::symlink_metadata(path) {
        Ok(meta) if ordinary_file(&meta) => Ok(meta.len()),
        Ok(_) => Err(io::Error::other("Unexpected partial-file type")),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e),
    }
}

fn ordinary_file(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        } // Reparse point.
    }
    meta.is_file()
}

fn open_part(path: &Path, offset: u64, start: u64) -> io::Result<tokio::fs::File> {
    let mut options = OpenOptions::new();
    options.write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0).custom_flags(0x00200000); // Open reparse point itself, not its target.
    }
    let file = match options.open(path) {
        Err(e) if e.kind() == ErrorKind::NotFound && offset == 0 => {
            options.create_new(true).open(path)?
        }
        result => result?,
    };
    let meta = file.metadata()?;
    if !ordinary_file(&meta) || meta.len() != offset {
        return Err(io::Error::other("Partial file changed unexpectedly"));
    }
    if start == 0 {
        file.set_len(0)?;
    }
    Ok(tokio::fs::File::from_std(file))
}

pub(crate) fn mark_internet_zone(part: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        let mut stream = part.as_os_str().to_os_string();
        stream.push(":Zone.Identifier");
        match fs::write(PathBuf::from(stream), b"[ZoneTransfer]\r\nZoneId=3\r\n") {
            // Some filesystems (e.g. FAT/exFAT) do not support alternate data streams.
            Err(e) if matches!(e.raw_os_error(), Some(1 | 50 | 87 | 123)) => Ok(()),
            result => result,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = part;
        Ok(())
    }
}

fn fs_error(e: io::Error) -> String {
    format!("File operation failed: {e}")
}

fn reject_existing(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(_) => {
            Err("A file already exists at this destination. Velnaru will not overwrite it.".into())
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(fs_error(e)),
    }
}

async fn send(
    request: reqwest::RequestBuilder,
    token: &CancellationToken,
) -> Result<Option<Response>, String> {
    tokio::select! {
        biased;
        _ = token.cancelled() => Ok(None),
        result = request.send() => result.map(Some).map_err(|e| {
            if e.is_timeout() { "The server timed out." } else { "Could not connect or follow the server redirect." }.into()
        }),
    }
}

fn ensure_success(response: &Response) -> Result<(), String> {
    if response.status().is_success() {
        Ok(())
    } else {
        Err(format!(
            "Server returned HTTP {}.",
            response.status().as_u16()
        ))
    }
}

fn find(queue: &mut Queue, id: Uuid) -> Result<&mut Job, String> {
    queue
        .jobs
        .iter_mut()
        .find(|j| j.id == id)
        .ok_or_else(|| "Download not found.".into())
}

#[tauri::command]
pub fn download_snapshot(service: State<'_, Downloads>) -> Snapshot {
    let queue = service.lock();
    Snapshot {
        jobs: queue
            .jobs
            .iter()
            .map(|j| Row {
                id: j.id,
                name: j
                    .destination
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                destination: j
                    .destination
                    .display()
                    .to_string()
                    .trim_start_matches(r"\\?\")
                    .to_owned(),
                status: j.status,
                bytes: j.bytes,
                total: j.total,
                speed: j.speed,
                message: j.message.clone(),
            })
            .collect(),
        storage_error: queue.storage_error.clone(),
        preferences: queue.preferences,
    }
}

#[tauri::command]
pub async fn add_download(
    app: AppHandle,
    service: State<'_, Downloads>,
    url: String,
) -> Result<bool, String> {
    if url.len() > 8192 {
        return Err("The link is too long.".into());
    }
    let mut url = Url::parse(url.trim()).map_err(|_| "Enter a direct HTTP or HTTPS link.")?;
    if !direct::allowed(&url) {
        return Err("Use an HTTP or HTTPS link without embedded credentials.".into());
    }
    url.set_fragment(None);
    let name = direct::suggested_name(&url);
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Save download as")
        .set_file_name(name)
        .save_file(move |path| {
            let _ = tx.send(path);
        });
    let Some(selection) = rx.await.map_err(|_| "Could not open the save dialog.")? else {
        return Ok(false);
    };
    let path = selection
        .into_path()
        .map_err(|_| "Choose a filesystem path.")?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| direct::safe_name(s))
        .ok_or("Choose a valid Windows filename.")?;
    let parent = path
        .parent()
        .ok_or("Choose a destination folder.")?
        .canonicalize()
        .map_err(fs_error)?;
    let destination = parent.join(name);
    service.enqueue(vec![(url, destination)])?;
    Ok(true)
}

#[derive(Deserialize)]
pub struct BatchFile {
    url: String,
    name: String,
}

#[tauri::command]
pub async fn add_source_files(
    app: AppHandle,
    service: State<'_, Downloads>,
    files: Vec<BatchFile>,
) -> Result<usize, String> {
    if files.is_empty() || files.len() > crate::sources::MAX_FILES {
        return Err("Select between 1 and 5,000 files.".into());
    }
    let valid: Vec<_> = files
        .into_iter()
        .map(|file| {
            let url = Url::parse(&file.url).map_err(|_| "Invalid file link.")?;
            if file.url.len() > 8192
                || !direct::allowed(&url)
                || url.scheme() != "https"
                || url.port().is_some()
                || !matches!(
                    url.host_str(),
                    Some("github.com" | "api.github.com" | "archive.org")
                )
                || !direct::safe_name(&file.name)
            {
                return Err("One of the selected files cannot be queued.");
            }
            Ok((url, file.name))
        })
        .collect::<Result<_, _>>()?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Choose a download folder")
        .pick_folder(move |path| {
            let _ = tx.send(path);
        });
    let Some(selection) = rx.await.map_err(|_| "Could not open the folder dialog.")? else {
        return Ok(0);
    };
    let folder = selection
        .into_path()
        .map_err(|_| "Choose a filesystem folder.")?
        .canonicalize()
        .map_err(fs_error)?;
    let count = valid.len();
    service.enqueue(
        valid
            .into_iter()
            .map(|(url, name)| (url, folder.join(name)))
            .collect(),
    )?;
    Ok(count)
}

#[tauri::command]
pub fn change_download(
    service: State<'_, Downloads>,
    id: Uuid,
    action: &str,
) -> Result<(), String> {
    {
        let mut queue = service.lock();
        let item = find(&mut queue, id)?;
        let previous = item.clone();
        match (action, item.status) {
            ("pause", Status::Queued) => item.status = Status::Paused,
            ("pause", Status::Downloading) => item.status = Status::Pausing,
            ("resume", Status::Paused | Status::Failed) => {
                item.status = Status::Queued;
                item.message = None;
            }
            _ => return Err("That action is not available for this download.".into()),
        }
        if let Err(e) = service.persist(&mut queue) {
            *find(&mut queue, id)? = previous;
            return Err(e);
        }
        if action == "pause" {
            if let Some((_, token)) = queue.active.as_ref().filter(|(active, _)| *active == id) {
                token.cancel();
            }
        }
    }
    service.pump();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn parallel_and_fallback_preserve_the_file() {
        use std::io::{BufRead, BufReader, Read};
        use std::process::{Child, Command, Stdio};

        struct Fixture(Child);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/m3-fixture.mjs");
        let mut fixture = Fixture(
            Command::new("node")
                .arg(script)
                .arg("0")
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let mut logs = BufReader::new(fixture.0.stdout.take().unwrap());
        let mut address = String::new();
        logs.read_line(&mut address).unwrap();
        let base = address
            .trim()
            .strip_prefix("M3 fixture: ")
            .unwrap()
            .trim_end_matches("/parallel.bin");
        let sandbox = tempfile::tempdir().unwrap();
        let dir = sandbox.path();
        let service = Downloads::new(dir.join("appdata"), None).unwrap();
        for name in ["parallel.bin", "fallback.bin", "no-range.bin"] {
            let job = Job {
                id: Uuid::new_v4(),
                url: format!("{base}/{name}"),
                destination: dir.join(name),
                status: Status::Downloading,
                bytes: 0,
                total: None,
                validator: None,
                message: None,
                speed: 0,
            };
            service.lock().jobs.push(job.clone());
            let token = CancellationToken::new();
            let done = tokio::time::timeout(
                Duration::from_secs(25),
                service.transfer(&job, &token, Preferences::default()),
            )
            .await
            .unwrap()
            .unwrap();
            assert!(done);
            assert!(!job.part().exists());
            let bytes = fs::read(&job.destination).unwrap();
            assert_eq!(bytes.len(), 18 * 1024 * 1024);
            assert!(bytes
                .iter()
                .enumerate()
                .all(|(i, b)| *b == ((i ^ (i >> 8) ^ (i >> 17)) & 255) as u8));
        }
        fixture.0.kill().unwrap();
        fixture.0.wait().unwrap();
        let mut requests = String::new();
        logs.read_to_string(&mut requests).unwrap();
        assert!(
            requests
                .lines()
                .any(|line| line.contains("/parallel.bin bytes=")
                    && line.contains("3 open responses")),
            "{requests}"
        );
        assert!(
            requests.contains("/fallback.bin bytes=6291456- -> 206"),
            "{requests}"
        );
        assert!(requests.contains("/no-range.bin full -> 200"));
        assert!(!requests.contains("/no-range.bin bytes="));
    }

    #[test]
    fn batch_conflicts_leave_queue_and_files_unchanged() {
        let sandbox = tempfile::tempdir().unwrap();
        let dir = sandbox.path();
        let service = Downloads::new(dir.join("appdata"), None).unwrap();
        let fake_url = Url::parse("https://example.com/file").unwrap();
        let existing = dir.join("existing.bin");
        fs::write(&existing, b"original").unwrap();
        let result = service.enqueue(vec![
            (fake_url.clone(), dir.join("fresh.bin")),
            (fake_url.clone(), existing.clone()),
        ]);
        assert!(result.is_err());
        assert_eq!(fs::read(existing).unwrap(), b"original");
        assert!(!dir.join("fresh.bin").exists());
        assert!(service.lock().jobs.is_empty());
        assert!(!service.0.file.exists());
        let result = service.enqueue(vec![
            (fake_url.clone(), dir.join("same.bin")),
            (fake_url, dir.join("SAME.bin")),
        ]);
        assert!(result.is_err());
        assert!(service.lock().jobs.is_empty());
    }
}
