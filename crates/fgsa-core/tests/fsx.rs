#![allow(clippy::unwrap_used)]

use fgsa_core::fsx::*;
use fgsa_core::state::{Dirs, StateStore};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn atomic_write_keeps_permissions_and_creates_parents() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("a/b/f.conf");
    atomic_write(&p, b"one").unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o640)).unwrap();
    atomic_write(&p, b"two").unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"two");
    assert_eq!(
        fs::metadata(&p).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert_eq!(names(p.parent().unwrap()), vec!["f.conf"]);
}

#[test]
fn backup_keeps_only_latest() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("f");
    assert_eq!(backup(&p).unwrap(), None);
    fs::write(&p, "v1").unwrap();
    write_with_backup(&p, b"v2").unwrap();
    write_with_backup(&p, b"v3").unwrap();
    assert_eq!(fs::read(backup_path(&p)).unwrap(), b"v2");
    assert_eq!(fs::read(&p).unwrap(), b"v3");
    assert!(restore_backup(&p).unwrap());
    assert_eq!(fs::read(&p).unwrap(), b"v2");
    assert_eq!(names(d.path()), vec!["f", "f.fgsa.bak"]);
}

#[test]
fn validated_write_rolls_back_existing() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("f");
    fs::write(&p, "old").unwrap();
    let r = write_validated(&p, b"new", |_| Err::<(), _>("bad"));
    assert!(matches!(r, Err(ValidatedWriteError::Invalid("bad"))));
    assert_eq!(fs::read(&p).unwrap(), b"old");
    assert!(!names(d.path()).iter().any(|n| n.ends_with(".tmp")));
}

#[test]
fn validated_write_removes_new_file_on_failure() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("f");
    let r = write_validated(&p, b"new", |_| Err::<(), _>(7));
    assert!(matches!(r, Err(ValidatedWriteError::Invalid(7))));
    assert!(!p.exists());
    assert!(names(d.path()).is_empty());
    write_validated(&p, b"ok", |q| {
        assert_eq!(fs::read(q).unwrap(), b"ok");
        Ok::<(), ()>(())
    })
    .unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"ok");
}

#[test]
fn copy_verified_ok_and_mismatch() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("src");
    let dst = d.path().join("out/dst");
    fs::write(&src, "payload").unwrap();
    fs::set_permissions(&src, fs::Permissions::from_mode(0o755)).unwrap();
    copy_verified(&src, &dst).unwrap();
    assert_eq!(fs::read(&dst).unwrap(), b"payload");
    assert_eq!(
        fs::metadata(&dst).unwrap().permissions().mode() & 0o111,
        0o111
    );
    assert_eq!(sha256_file(&dst).unwrap(), sha256_file(&src).unwrap());
    assert!(files_identical(&src, &dst).unwrap());

    let dst2 = d.path().join("dst2");
    let err = copy_verified_with_hook(&src, &dst2, |tmp| fs::write(tmp, "paylaod").unwrap());
    assert!(matches!(err, Err(FsError::CopyMismatch { .. })));
    assert!(!dst2.exists());
    assert!(!names(d.path()).iter().any(|n| n.ends_with(".fgsa.tmp")));

    fs::write(&dst2, "payloaX").unwrap();
    assert!(!files_identical(&src, &dst2).unwrap());
}

#[test]
fn sha256_known_value() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("f");
    fs::write(&p, "abc").unwrap();
    assert_eq!(
        sha256_file(&p).unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn move_aside_never_overwrites() {
    let d = tempfile::tempdir().unwrap();
    let bk = d.path().join("bk");
    let p = d.path().join("f.dll");
    let mut moved = Vec::new();
    for i in 0..3 {
        fs::write(&p, format!("v{i}")).unwrap();
        moved.push(move_aside(&p, &bk).unwrap());
        assert!(!p.exists());
    }
    moved.sort();
    moved.dedup();
    assert_eq!(moved.len(), 3);
    let mut contents: Vec<_> = moved
        .iter()
        .map(|m| fs::read_to_string(m).unwrap())
        .collect();
    contents.sort();
    assert_eq!(contents, vec!["v0", "v1", "v2"]);
}

#[derive(Serialize, Deserialize, Default, PartialEq, Debug)]
struct St {
    count: u32,
    name: String,
}

#[test]
fn state_missing_corrupt_and_roundtrip() {
    let d = tempfile::tempdir().unwrap();
    let store = StateStore::<St>::new(d.path().join("s/state.json"));
    let l = store.load().unwrap();
    assert_eq!(l.value, St::default());
    assert!(!l.was_corrupt);

    let v = St {
        count: 3,
        name: "x".into(),
    };
    store.save(&v).unwrap();
    let text = fs::read_to_string(store.path()).unwrap();
    assert!(text.contains("\n  \"count\": 3"));
    assert_eq!(store.load().unwrap().value, v);

    fs::write(store.path(), "{not json").unwrap();
    let l = store.load().unwrap();
    assert!(l.was_corrupt);
    assert_eq!(l.value, St::default());
    assert!(!store.path().exists());
    let c = store.path().with_file_name("state.json.corrupt");
    assert_eq!(fs::read(&c).unwrap(), b"{not json");
}

fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[test]
fn dirs_precedence() {
    let home = Path::new("/home/u");
    let d = Dirs::from_map(&env(&[]), home);
    assert_eq!(d.config_home, Path::new("/home/u/.config"));
    assert_eq!(d.data_home, Path::new("/home/u/.local/share"));
    assert_eq!(d.runtime_dir, None);
    assert_eq!(
        d.app_config(),
        Path::new("/home/u/.config/fg-scaler-assistant")
    );

    let d = Dirs::from_map(
        &env(&[
            ("XDG_CONFIG_HOME", "/x/c"),
            ("XDG_DATA_HOME", "/x/d"),
            ("XDG_RUNTIME_DIR", "/run/user/1"),
        ]),
        home,
    );
    assert_eq!(d.app_config(), Path::new("/x/c/fg-scaler-assistant"));
    assert_eq!(d.app_data(), Path::new("/x/d/fg-scaler-assistant"));
    assert_eq!(d.runtime_dir.as_deref(), Some(Path::new("/run/user/1")));

    let d = Dirs::from_map(
        &env(&[
            ("XDG_CONFIG_HOME", "/x/c"),
            ("HOST_XDG_CONFIG_HOME", "/h/c"),
            ("HOST_XDG_DATA_HOME", "/h/d"),
            ("XDG_DATA_HOME", "relative"),
        ]),
        home,
    );
    assert_eq!(d.config_home, Path::new("/h/c"));
    assert_eq!(d.data_home, Path::new("/h/d"));
    let d = Dirs::from_map(&env(&[("XDG_DATA_HOME", "relative")]), home);
    assert_eq!(d.data_home, Path::new("/home/u/.local/share"));
}
