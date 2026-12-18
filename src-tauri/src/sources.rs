use crate::direct;
use reqwest::{Client, Url};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, time::Duration};

const PAGE: usize = 50;
pub const MAX_FILES: usize = 5_000;

#[derive(Serialize)]
pub struct Entry {
    name: String,
    save_as: String,
    url: String,
    size: Option<u64>,
}

#[derive(Serialize)]
pub struct Version {
    label: String,
    id: Option<u64>,
    source: Entry,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Catalog {
    Direct,
    Versions {
        versions: Vec<Version>,
        more: bool,
    },
    Files {
        files: Vec<Entry>,
        more: bool,
        skipped: usize,
    },
}

#[derive(Deserialize)]
struct Release {
    id: u64,
    tag_name: String,
    name: Option<String>,
    prerelease: bool,
    draft: bool,
}

#[derive(Deserialize)]
struct Tag {
    name: String,
    commit: Commit,
}

#[derive(Deserialize)]
struct Commit {
    sha: String,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    state: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct Archive {
    #[serde(default)]
    files: Vec<ArchiveFile>,
    is_dark: Option<Value>,
    metadata: Option<ArchiveMetadata>,
}

#[derive(Deserialize)]
struct ArchiveMetadata {
    #[serde(alias = "access-restricted-item")]
    access_restricted_item: Option<Value>,
}

#[derive(Deserialize)]
struct ArchiveFile {
    name: String,
    size: Option<Value>,
    private: Option<Value>,
    format: Option<String>,
}

fn flag(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null | Value::Bool(false)) => false,
        Some(Value::String(s)) => !matches!(s.to_ascii_lowercase().as_str(), "false" | "0" | ""),
        Some(Value::Number(n)) => n.as_u64() != Some(0),
        _ => true,
    }
}

fn endpoint(base: &str, parts: &[&str]) -> Url {
    let mut url = Url::parse(base).expect("fixed service URL");
    url.path_segments_mut()
        .expect("HTTP path")
        .pop_if_empty()
        .extend(parts);
    url
}

pub(crate) fn slug(s: &str) -> bool {
    !matches!(s, "" | "." | "..")
        && s.len() <= 200
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
}

fn parts(url: &Url) -> Vec<&str> {
    url.path()
        .trim_end_matches('/')
        .trim_start_matches('/')
        .split('/')
        .collect()
}

fn entry(name: String, save_as: String, url: Url, size: Option<u64>) -> Entry {
    Entry {
        name,
        save_as,
        url: url.into(),
        size,
    }
}

fn source_zip(owner: &str, repo: &str, tag: &str, reference: &str) -> Entry {
    let url = endpoint(
        "https://api.github.com",
        &["repos", owner, repo, "zipball", reference],
    );
    let tag: String = tag
        .chars()
        .take(80)
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    let name = format!(
        "{}.zip",
        format!("{repo}-{tag}")
            .chars()
            .take(180)
            .collect::<String>()
    );
    let safe = if direct::safe_name(&name) {
        name
    } else {
        "source.zip".into()
    };
    entry("Source ZIP".into(), safe, url, None)
}

fn archive_entry(item: &str, f: ArchiveFile) -> Option<Entry> {
    if flag(f.private.as_ref()) || f.format.as_deref() == Some("Metadata") {
        return None;
    }
    let path: Vec<_> = f.name.split('/').collect();
    if path.iter().any(|p| !direct::safe_name(p)) {
        return None;
    }
    let file = path.last()?.to_string();
    let mut segments = vec!["download", item];
    segments.extend(path);
    let url = endpoint("https://archive.org", &segments);
    let size = match f.size {
        Some(Value::Number(n)) => n.as_u64(),
        Some(Value::String(x)) => x.parse().ok(),
        _ => None,
    };
    Some(entry(f.name, file, url, size))
}

async fn get<T: DeserializeOwned>(client: &Client, url: Url, limit: usize) -> Result<T, String> {
    let github = url.host_str() == Some("api.github.com");
    let mut request = client.get(url).timeout(Duration::from_secs(35));
    if github {
        request = request
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");
    }
    let mut response = request
        .send()
        .await
        .map_err(|_| "Could not reach the source. Check your connection and try again.")?;
    let status = response.status().as_u16();
    if github
        && (status == 429
            || (status == 403
                && (response
                    .headers()
                    .get("x-ratelimit-remaining")
                    .is_some_and(|v| v.as_bytes() == b"0")
                    || response.headers().contains_key("retry-after"))))
    {
        return Err("GitHub’s public API is rate-limiting requests. Wait and try again.".into());
    }
    match status {
        200 => {}
        404 => return Err("The source was not found or is not public.".into()),
        401 | 403 => {
            return Err("This source is restricted or unavailable without an account.".into())
        }
        _ => return Err(format!("The source returned HTTP {status}.")),
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "The file list connection was interrupted.")?
    {
        if body.len() + chunk.len() > limit {
            return Err("The source’s file list is too large for this preview.".into());
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| "The source returned an unreadable file list.".into())
}

fn page_url(owner: &str, repo: &str, tail: &[&str], page: u16) -> Url {
    let mut parts = vec!["repos", owner, repo];
    parts.extend(tail);
    let mut url = endpoint("https://api.github.com", &parts);
    url.query_pairs_mut()
        .append_pair("per_page", &PAGE.to_string())
        .append_pair("page", &page.to_string());
    url
}

#[tauri::command]
pub async fn browse_source(
    service: tauri::State<'_, crate::downloads::Downloads>,
    url: String,
    mode: String,
    page: u16,
    release: Option<u64>,
) -> Result<Catalog, String> {
    if url.len() > 8192 || page == 0 {
        return Err("Invalid source request.".into());
    }
    let url = Url::parse(url.trim()).map_err(|_| "Enter an HTTP or HTTPS link.")?;
    if !direct::allowed(&url) {
        return Err("Use an HTTP or HTTPS link without embedded credentials.".into());
    }
    let parts = parts(&url);
    let client = service.client();
    match (url.host_str(), parts.as_slice(), url.port()) {
        (Some("github.com" | "www.github.com"), [owner, repo], None)
            if slug(owner) && slug(repo) =>
        {
            let repo = repo.strip_suffix(".git").unwrap_or(repo);
            if !slug(repo) {
                return Err(
                    "Enter a GitHub repository link with an owner and repository name.".into(),
                );
            }
            let limit = 12 * 1024 * 1024;
            match mode.as_str() {
                "releases" => {
                    let rows: Vec<Release> =
                        get(client, page_url(owner, repo, &["releases"], page), limit).await?;
                    let more = rows.len() == PAGE;
                    let versions = rows
                        .into_iter()
                        .filter(|r| !r.draft && !matches!(r.tag_name.as_str(), "" | "." | ".."))
                        .map(|r| {
                            let title = r.name.filter(|n| !n.trim().is_empty() && *n != r.tag_name);
                            let label = title.map_or_else(
                                || r.tag_name.clone(),
                                |n| format!("{} — {n}", r.tag_name),
                            );
                            Version {
                                label: if r.prerelease {
                                    format!("{label} (pre-release)")
                                } else {
                                    label
                                },
                                id: Some(r.id),
                                source: source_zip(
                                    owner,
                                    repo,
                                    &r.tag_name,
                                    &format!("refs/tags/{}", r.tag_name),
                                ),
                            }
                        })
                        .collect();
                    Ok(Catalog::Versions { versions, more })
                }
                "tags" => {
                    let rows: Vec<Tag> =
                        get(client, page_url(owner, repo, &["tags"], page), limit).await?;
                    let more = rows.len() == PAGE;
                    let versions = rows
                        .into_iter()
                        .filter(|r| {
                            r.commit.sha.len() == 40
                                && r.commit.sha.bytes().all(|c| c.is_ascii_hexdigit())
                        })
                        .map(|r| Version {
                            source: source_zip(owner, repo, &r.name, &r.commit.sha),
                            label: r.name,
                            id: None,
                        })
                        .collect();
                    Ok(Catalog::Versions { versions, more })
                }
                "assets" => {
                    let id = release
                        .filter(|&id| id != 0)
                        .ok_or("Pick a release first.")?
                        .to_string();
                    let rows: Vec<Asset> = get(
                        client,
                        page_url(owner, repo, &["releases", &id, "assets"], page),
                        limit,
                    )
                    .await?;
                    let count = rows.len();
                    let files: Vec<_> = rows
                        .into_iter()
                        .filter_map(|a| {
                            let url = Url::parse(&a.browser_download_url).ok()?;
                            if a.state != "uploaded"
                                || !direct::safe_name(&a.name)
                                || !direct::allowed(&url)
                                || url.scheme() != "https"
                                || url.host_str() != Some("github.com")
                                || url.port().is_some()
                            {
                                return None;
                            }
                            Some(entry(a.name.clone(), a.name, url, Some(a.size)))
                        })
                        .collect();
                    Ok(Catalog::Files {
                        skipped: count - files.len(),
                        files,
                        more: count == PAGE,
                    })
                }
                _ => Err("Unsupported GitHub view.".into()),
            }
        }
        (Some("archive.org" | "www.archive.org"), ["details" | "download", item], None)
            if slug(item) =>
        {
            let response: Archive = get(
                client,
                endpoint("https://archive.org", &["metadata", item]),
                24 * 1024 * 1024,
            )
            .await?;
            let metadata = response
                .metadata
                .ok_or("The Internet Archive item was not found or is not public.")?;
            if flag(response.is_dark.as_ref()) || flag(metadata.access_restricted_item.as_ref()) {
                return Err("This Internet Archive item is access-restricted.".into());
            }
            let count = response.files.len();
            let mut seen = HashSet::new();
            let mut files = Vec::new();
            for file in response
                .files
                .into_iter()
                .filter_map(|f| archive_entry(item, f))
            {
                if seen.insert(file.url.clone()) {
                    files.push(file);
                }
                if files.len() > MAX_FILES {
                    return Err("This item has more than 5,000 selectable files. Use a direct file link instead.".into());
                }
            }
            Ok(Catalog::Files {
                skipped: count - files.len(),
                files,
                more: false,
            })
        }
        _ => Ok(Catalog::Direct),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archive(name: &str, private: Option<Value>) -> ArchiveFile {
        ArchiveFile {
            name: name.into(),
            size: Some(Value::String("42".into())),
            private,
            format: None,
        }
    }

    #[test]
    fn archive_encodes_nested_paths_and_skips_restricted_and_unsafe_files() {
        let file = archive_entry("item", archive("music/A #1?.flac", None));
        assert!(file.is_none());
        let file = archive_entry("item", archive("music/A #1%.flac", None)).unwrap();
        assert_eq!(
            file.url,
            "https://archive.org/download/item/music/A%20%231%25.flac"
        );
        assert_eq!(file.save_as, "A #1%.flac");
        assert_eq!(file.size, Some(42));
        assert!(archive_entry("item", archive("nested/../bad", None)).is_none());
        assert!(archive_entry(
            "item",
            archive("nested/x", Some(Value::String("true".into())))
        )
        .is_none());
    }

    #[test]
    fn source_zip_escapes_slash_and_keeps_filename_flat() {
        let zip = source_zip("abc", "repo", "release/one", "release/one");
        assert_eq!(
            zip.url,
            "https://api.github.com/repos/abc/repo/zipball/release%2Fone"
        );
        assert_eq!(zip.save_as, "repo-release-one.zip");
    }
}
