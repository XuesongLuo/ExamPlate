use axum::{
    body::{Body, Bytes},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    sync::{Mutex, OnceLock},
};

const SHA: &str = include_str!("../scripts/browser.sha256");
const SIZE: u64 = 190066779;
// Keep the verified file open. Never reopen a request-supplied path.
static ZIP: OnceLock<Option<Mutex<File>>> = OnceLock::new();
fn verified() -> Option<Mutex<File>> {
    let path = std::env::current_exe()
        .ok()?
        .with_file_name("ExamBrowser.zip");
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1);
    }
    let mut file = options.open(path).ok()?;
    if file.metadata().ok()?.len() != SIZE {
        return None;
    }
    let mut sha = Sha256::new();
    io::copy(&mut file, &mut sha).ok()?;
    (format!("{:x}", sha.finalize()) == SHA.trim()).then(|| Mutex::new(file))
}
pub fn available() -> bool {
    ZIP.get_or_init(verified).is_some()
}
fn range(s: &str) -> Option<(u64, u64)> {
    let (a, b) = s.strip_prefix("bytes=")?.split_once('-')?;
    if a.is_empty() {
        let bytes = b.parse::<u64>().ok()?;
        return (bytes > 0).then_some((SIZE.saturating_sub(bytes), SIZE - 1));
    }
    let start = a.parse::<u64>().ok()?;
    let end = if b.is_empty() {
        SIZE - 1
    } else {
        b.parse::<u64>().ok()?.min(SIZE - 1)
    };
    (start <= end).then_some((start, end))
}
pub async fn download(headers: HeaderMap) -> Response {
    let Some(file) = ZIP.get_or_init(verified) else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "免安装浏览器暂不可用，请通知监考老师检查 ExamBrowser.zip 并重启考试平台。",
        )
            .into_response();
    };
    let etag = format!("\"{}\"", SHA.trim());
    let mut response = Response::builder()
        .header(header::CONTENT_TYPE, "application/zip")
        .header(
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"ExamBrowser.zip\"",
        )
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ETAG, &etag);
    let (start, end) = if let Some(value) = headers.get(header::RANGE).filter(|_| {
        headers
            .get(header::IF_RANGE)
            .is_none_or(|v| v == etag.as_str())
    }) {
        let Some((start, end)) = value.to_str().ok().and_then(range) else {
            return (
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{SIZE}"))],
            )
                .into_response();
        };
        response = response
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{SIZE}"));
        (start, end)
    } else {
        (0, SIZE - 1)
    };
    // One bounded read per poll. Slow clients never hold the file lock while sending.
    let stream = futures_util::stream::try_unfold(start, move |pos| async move {
        if pos > end {
            return Ok::<_, io::Error>(None);
        }
        let len = (end - pos + 1).min(256 * 1024) as usize;
        let data = tokio::task::spawn_blocking(move || {
            let mut buf = vec![0; len];
            let mut reader = file.lock().map_err(|_| io::Error::other("browser ZIP"))?;
            reader.seek(SeekFrom::Start(pos))?;
            reader.read_exact(&mut buf)?;
            Ok::<_, io::Error>(Bytes::from(buf))
        })
        .await??;
        Ok(Some((data, pos + len as u64)))
    });
    response
        .header(header::CONTENT_LENGTH, end - start + 1)
        .body(Body::from_stream(stream))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn byte_ranges() {
        assert_eq!(range("bytes=4-9"), Some((4, 9)));
        assert_eq!(range("bytes=-2"), Some((SIZE - 2, SIZE - 1)));
        assert_eq!(range("bytes=8-"), Some((8, SIZE - 1)));
        for s in ["bytes=-0", "bytes=4-3", "bytes=999999999-", "bytes=2-3,5-7"] {
            assert_eq!(range(s), None)
        }
    }
}
