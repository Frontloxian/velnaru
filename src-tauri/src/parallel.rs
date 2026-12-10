use crate::direct;
use reqwest::{header, Client, StatusCode};
use tokio_util::sync::CancellationToken;

pub const MIN_SIZE: u64 = 16 * 1024 * 1024;
const BLOCK: u64 = 2 * 1024 * 1024;

fn ranges(start: u64, end: u64) -> [(u64, u64); 3] {
    let next = |base: u64| base.saturating_add(BLOCK).min(end);
    let a = next(start);
    let b = next(a);
    [(start, a), (a, b), (b, next(b))]
}

pub struct Source<'a> {
    pub client: &'a Client,
    pub resource: &'a str,
    pub etag: &'a str,
    pub total: u64,
}

impl Source<'_> {
    pub async fn batch(&self, start: u64, token: &CancellationToken) -> Option<[Vec<u8>; 3]> {
        let [a, b, c] = ranges(start, self.total);
        tokio::select! {
            biased;
            _ = token.cancelled() => None,
            result = async { tokio::try_join!(self.fetch(a), self.fetch(b), self.fetch(c)) } =>
                result.ok().map(|(a, b, c)| [a, b, c]),
        }
    }

    async fn fetch(&self, (start, end): (u64, u64)) -> Result<Vec<u8>, ()> {
        if start == end {
            return Ok(Vec::new());
        }
        let mut response = self
            .client
            .get(self.resource)
            .header(header::ACCEPT_ENCODING, "identity")
            .header(header::IF_RANGE, self.etag)
            .header(header::RANGE, format!("bytes={start}-{}", end - 1))
            .send()
            .await
            .map_err(|_| ())?;
        let expected = format!("bytes {start}-{}/{total}", end - 1, total = self.total);
        let length = end - start;
        if response.status() != StatusCode::PARTIAL_CONTENT
            || response.url().as_str() != self.resource
            || !direct::identity(&response)
            || direct::etag(&response).as_deref() != Some(self.etag)
            || response
                .headers()
                .get(header::CONTENT_RANGE)
                .and_then(|h| h.to_str().ok())
                != Some(expected.as_str())
            || response.content_length().is_some_and(|size| size != length)
        {
            return Err(());
        }
        let mut data = Vec::with_capacity(length as usize);
        while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
            if chunk.len() > length as usize - data.len() {
                return Err(());
            }
            data.extend_from_slice(&chunk);
        }
        (data.len() == length as usize).then_some(data).ok_or(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batches_are_contiguous_and_bounded() {
        assert_eq!(
            ranges(0, BLOCK * 10),
            [(0, BLOCK), (BLOCK, BLOCK * 2), (BLOCK * 2, BLOCK * 3)]
        );
        assert_eq!(ranges(5, 8), [(5, 8), (8, 8), (8, 8)]);
    }
}
