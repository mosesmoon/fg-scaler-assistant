#![allow(clippy::unwrap_used)]

mod common;

use common::{leftovers, serve, sha256};
use fgsa_updater::fetch::{FetchError, download, download_with, get_text, get_text_with};

#[test]
fn downloads_and_verifies() {
    let body = vec![7u8; 200_000];
    let url = serve(body.clone(), 1);
    let dir = tempfile::tempdir().unwrap();
    let mut last = (0, 0);
    let path = download(
        &url,
        dir.path(),
        body.len() as u64,
        &sha256(&body),
        &mut |d, t| {
            last = (d, t);
        },
    )
    .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), body);
    assert!(
        path.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(".download-")
    );
    assert_eq!(last, (200_000, 200_000));
}

#[test]
fn size_mismatch_removes_temp_file() {
    let body = vec![1u8; 1000];
    for expected in [999u64, 1001] {
        let url = serve(body.clone(), 1);
        let dir = tempfile::tempdir().unwrap();
        let err = download(&url, dir.path(), expected, &sha256(&body), &mut |_, _| {}).unwrap_err();
        assert!(matches!(err, FetchError::SizeMismatch { .. }), "{err}");
        assert!(leftovers(dir.path()).is_empty());
    }
}

#[test]
fn hash_mismatch_removes_temp_file() {
    let body = vec![1u8; 1000];
    let url = serve(body.clone(), 1);
    let dir = tempfile::tempdir().unwrap();
    let err = download(&url, dir.path(), 1000, &sha256(b"other"), &mut |_, _| {}).unwrap_err();
    assert!(matches!(err, FetchError::HashMismatch { .. }), "{err}");
    assert!(leftovers(dir.path()).is_empty());
}

#[test]
fn http_error_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let err = download(
        "http://127.0.0.1:1/x",
        dir.path(),
        1,
        &sha256(b"x"),
        &mut |_, _| {},
    )
    .unwrap_err();
    assert!(matches!(err, FetchError::Http(_)), "{err}");
    assert!(leftovers(dir.path()).is_empty());
}

#[test]
fn injected_opener_failure_midway_cleans_up() {
    struct Failing(usize);
    impl std::io::Read for Failing {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.0 == 0 {
                return Err(std::io::Error::other("boom"));
            }
            self.0 -= 1;
            buf[0] = 1;
            Ok(1)
        }
    }
    let opener =
        |_: &str| -> Result<Box<dyn std::io::Read>, FetchError> { Ok(Box::new(Failing(5))) };
    let dir = tempfile::tempdir().unwrap();
    let err =
        download_with(&opener, "u", dir.path(), 10, &sha256(b"x"), &mut |_, _| {}).unwrap_err();
    assert!(matches!(err, FetchError::Io(_)));
    assert!(leftovers(dir.path()).is_empty());
}

#[test]
fn get_text_respects_cap() {
    let url = serve(b"{\"a\":1}".to_vec(), 2);
    assert_eq!(get_text(&url, 100).unwrap(), "{\"a\":1}");
    assert!(matches!(get_text(&url, 3), Err(FetchError::TooLarge(3))));
    let opener = |_: &str| -> Result<Box<dyn std::io::Read>, FetchError> {
        Ok(Box::new(std::io::Cursor::new(vec![0xff, 0xfe])))
    };
    assert!(matches!(
        get_text_with(&opener, "u", 10),
        Err(FetchError::NotUtf8)
    ));
}
