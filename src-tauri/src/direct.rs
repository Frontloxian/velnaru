use reqwest::{header, Response, StatusCode, Url};
use std::path::Path;

pub fn allowed(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
}

pub fn client() -> reqwest::Result<reqwest::Client> {
    use std::time::Duration;
    reqwest::Client::builder()
        .user_agent(concat!("Velnaru/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let downgrade = attempt.previous().last().is_some_and(|previous| {
                previous.scheme() == "https" && attempt.url().scheme() == "http"
            });
            if attempt.previous().len() >= 10 || !allowed(attempt.url()) || downgrade {
                attempt.error("unsupported redirect")
            } else {
                attempt.follow()
            }
        }))
        .build()
}

pub fn safe_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (stem.starts_with("COM") || stem.starts_with("LPT"))
        && matches!(
            &stem[3..],
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
        );
    !name.is_empty()
        && name.len() <= 240
        && !reserved
        && !name.ends_with([' ', '.'])
        && !name
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        && !name.to_ascii_lowercase().starts_with(".velnaru-")
}

pub fn suggested_name(url: &Url) -> String {
    url.path_segments()
        .and_then(|mut segments| segments.next_back())
        .and_then(|name| {
            percent_encoding::percent_decode_str(name)
                .decode_utf8()
                .ok()
        })
        .filter(|name| safe_name(name))
        .map(|name| name.into_owned())
        .unwrap_or_else(|| "download".into())
}

pub fn etag(response: &Response) -> Option<String> {
    let raw = response.headers().get(header::ETAG)?.to_str().ok()?;
    (raw.len() >= 2
        && raw.starts_with('"')
        && raw.ends_with('"')
        && !raw[1..raw.len() - 1].contains('"'))
    .then(|| raw.to_owned())
}

pub fn identity(response: &Response) -> bool {
    response
        .headers()
        .get_all(header::CONTENT_ENCODING)
        .iter()
        .all(|h| h.as_bytes().eq_ignore_ascii_case(b"identity"))
}

fn range_total(value: &str, offset: u64) -> Option<u64> {
    let (span, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    let (first, last) = span.split_once('-')?;
    let (first, last, total) = (
        first.parse::<u64>().ok()?,
        last.parse::<u64>().ok()?,
        total.parse::<u64>().ok()?,
    );
    (first == offset && last >= first && last.checked_add(1) == Some(total)).then_some(total)
}

pub fn resume_total(
    response: &Response,
    offset: u64,
    expected: &str,
    resource: &str,
) -> Option<u64> {
    if response.status() != StatusCode::PARTIAL_CONTENT
        || !identity(response)
        || response.url().as_str() != resource
        || etag(response).as_deref() != Some(expected)
    {
        return None;
    }
    let total = range_total(
        response
            .headers()
            .get(header::CONTENT_RANGE)?
            .to_str()
            .ok()?,
        offset,
    )?;
    if response
        .content_length()
        .is_some_and(|len| len != total - offset)
    {
        return None;
    }
    Some(total)
}

#[cfg(windows)]
pub fn finish(part: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let (source, target) = (wide(part), wide(destination));
    // Without REPLACE_EXISTING, the move fails rather than overwriting a file.
    let result = unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), 0) };
    if result == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn finish(part: &Path, destination: &Path) -> std::io::Result<()> {
    std::fs::hard_link(part, destination)?;
    std::fs::remove_file(part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_a_complete_suffix() {
        assert_eq!(range_total("bytes 10-19/20", 10), Some(20));
        for range in [
            "bytes 9-19/20",
            "bytes 10-18/20",
            "bytes 10-19/*",
            "bytes 10-9/10",
            "bytes 10-18446744073709551615/20",
        ] {
            assert_eq!(range_total(range, 10), None);
        }
    }

    #[test]
    fn rejects_bad_windows_names_and_credentials() {
        for name in [
            "..",
            "a\\b",
            "a/b",
            "NUL.txt",
            "con .jpg",
            "LPT².txt",
            "name:stream",
            "end.",
            ".velnaru-x.part",
        ] {
            assert!(!safe_name(name), "{name}");
        }
        assert_eq!(
            suggested_name(&Url::parse("https://example.com/A%20B.zip?key=hidden").unwrap()),
            "A B.zip"
        );
        assert_eq!(
            suggested_name(&Url::parse("https://example.com/a%2Fb").unwrap()),
            "download"
        );
        assert!(!allowed(
            &Url::parse("https://user:password@example.com/file").unwrap()
        ));
        assert!(!allowed(&Url::parse("file:///C:/file").unwrap()));
    }

    #[test]
    fn final_move_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("part");
        let final_path = dir.path().join("final");
        std::fs::write(&part, b"new").unwrap();
        std::fs::write(&final_path, b"old").unwrap();
        assert!(finish(&part, &final_path).is_err());
        assert_eq!(std::fs::read(&part).unwrap(), b"new");
        assert_eq!(std::fs::read(&final_path).unwrap(), b"old");
        std::fs::remove_file(&final_path).unwrap();
        finish(&part, &final_path).unwrap();
        assert_eq!(std::fs::read(&final_path).unwrap(), b"new");
        assert!(!part.exists());
    }
}
