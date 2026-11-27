//! HTTP downloads with size and SHA-256 verification.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

const USER_AGENT: &str = "fg-scaler-assistant";

/// Errors from downloading.
#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    /// Transport or HTTP status failure.
    #[error("http error: {0}")]
    Http(String),
    /// Local I/O failure.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// The body size differs from the expected size.
    #[error("size mismatch: expected {expected}, got {actual}")]
    SizeMismatch {
        /// Expected size.
        expected: u64,
        /// Observed size (at least this many bytes).
        actual: u64,
    },
    /// The SHA-256 differs from the expected one.
    #[error("sha256 mismatch: expected {expected}, got {actual}")]
    HashMismatch {
        /// Expected hex digest.
        expected: String,
        /// Computed hex digest.
        actual: String,
    },
    /// The body exceeded the size cap.
    #[error("response larger than {0} bytes")]
    TooLarge(u64),
    /// The body is not UTF-8.
    #[error("response is not valid UTF-8")]
    NotUtf8,
}

/// Opens a URL and yields the response body. Injectable for tests.
pub trait Opener {
    /// Open `url` and return a reader over the body.
    fn open(&self, url: &str) -> Result<Box<dyn Read>, FetchError>;
}

impl<F> Opener for F
where
    F: Fn(&str) -> Result<Box<dyn Read>, FetchError>,
{
    fn open(&self, url: &str) -> Result<Box<dyn Read>, FetchError> {
        self(url)
    }
}

/// The real HTTP opener backed by `ureq`.
#[derive(Debug, Default, Clone, Copy)]
pub struct UreqOpener;

impl Opener for UreqOpener {
    fn open(&self, url: &str) -> Result<Box<dyn Read>, FetchError> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(30)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .timeout_recv_body(Some(Duration::from_secs(120)))
            .user_agent(USER_AGENT)
            .build()
            .into();
        let response = agent
            .get(url)
            .header("Accept", "application/vnd.github+json, */*")
            .call()
            .map_err(|e| FetchError::Http(e.to_string()))?;
        Ok(Box::new(response.into_body().into_reader()))
    }
}

/// Hex SHA-256 of a file.
pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Removes the file on drop unless `keep` is set.
struct TempFile {
    path: PathBuf,
    keep: bool,
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Download `url` into a `.download-*` file in `dest_dir` using the real HTTP stack.
pub fn download(
    url: &str,
    dest_dir: &Path,
    expected_size: u64,
    expected_sha256: &str,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<PathBuf, FetchError> {
    download_with(
        &UreqOpener,
        url,
        dest_dir,
        expected_size,
        expected_sha256,
        progress,
    )
}

/// Like [`download`] with an injectable opener. On success returns the verified
/// temp file (the caller owns it); on any failure the temp file is deleted.
pub fn download_with(
    opener: &dyn Opener,
    url: &str,
    dest_dir: &Path,
    expected_size: u64,
    expected_sha256: &str,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<PathBuf, FetchError> {
    let mut reader = opener.open(url)?;
    fs::create_dir_all(dest_dir)?;
    let path = dest_dir.join(format!(
        ".download-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let mut out = fs::File::create(&path)?;
    let mut temp = TempFile { path, keep: false };
    let mut hasher = Sha256::new();
    let mut done = 0u64;
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > expected_size {
            return Err(FetchError::SizeMismatch {
                expected: expected_size,
                actual: done,
            });
        }
        out.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
        progress(done, expected_size);
    }
    out.flush()?;
    drop(out);
    if done != expected_size {
        return Err(FetchError::SizeMismatch {
            expected: expected_size,
            actual: done,
        });
    }
    let actual = hex::encode(hasher.finalize());
    if !actual.eq_ignore_ascii_case(expected_sha256) {
        return Err(FetchError::HashMismatch {
            expected: expected_sha256.to_string(),
            actual,
        });
    }
    temp.keep = true;
    Ok(temp.path.clone())
}

/// Fetch a small text document (at most `max_bytes`) using the real HTTP stack.
pub fn get_text(url: &str, max_bytes: u64) -> Result<String, FetchError> {
    get_text_with(&UreqOpener, url, max_bytes)
}

/// Like [`get_text`] with an injectable opener.
pub fn get_text_with(opener: &dyn Opener, url: &str, max_bytes: u64) -> Result<String, FetchError> {
    let reader = opener.open(url)?;
    let mut bytes = Vec::new();
    reader.take(max_bytes + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_bytes {
        return Err(FetchError::TooLarge(max_bytes));
    }
    String::from_utf8(bytes).map_err(|_| FetchError::NotUtf8)
}
