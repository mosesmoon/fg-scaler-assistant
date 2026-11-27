#![allow(clippy::unwrap_used)]

mod common;

use common::{leftovers, make_zip, serve, sha256};
use fgsa_updater::fetch::UreqOpener;
use fgsa_updater::manifest::{ArchiveKind, Asset, ComponentEntry};
use fgsa_updater::store::{RECORD_FILE, Store, StoreError};

fn entry(version: &str, asset: Asset) -> ComponentEntry {
    ComponentEntry {
        version: version.into(),
        supported: None,
        notes: None,
        experimental: false,
        assets: vec![asset],
    }
}

fn asset(url: String, body: &[u8], members: &[&str]) -> Asset {
    Asset {
        name: "pack.zip".into(),
        url,
        sha256: sha256(body),
        size: body.len() as u64,
        archive: ArchiveKind::Zip,
        members: members.iter().map(|m| m.to_string()).collect(),
        when: None,
    }
}

fn s(items: &[&str]) -> Vec<String> {
    items.iter().map(|i| i.to_string()).collect()
}

#[test]
fn install_ready_remove() {
    let body = make_zip(&[
        ("bin/a.dll", b"AAA", 0o644),
        ("b.txt", b"B", 0o644),
        ("junk", b"J", 0o644),
    ]);
    let url = serve(body.clone(), 1);
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::new(tmp.path().join("components"));
    let a = asset(url, &body, &["bin/a.dll", "b.txt"]);
    let comp = entry("1.2", a.clone());
    let dir = store
        .install("opti", &comp, &a, &UreqOpener, &mut |_, _| {})
        .unwrap();
    assert_eq!(dir, store.folder("opti", "1.2"));
    assert!(store.path("opti", "1.2", "bin/a.dll").is_file());
    assert!(!store.path("opti", "1.2", "junk").exists());
    assert!(store.ready("opti", "1.2", &a.members));
    assert!(!store.ready("opti", "1.2", &s(&["bin/a.dll"])));
    assert!(!store.ready("opti", "1.3", &a.members));
    assert_eq!(store.installed_versions("opti"), vec!["1.2"]);

    let record: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join(RECORD_FILE)).unwrap()).unwrap();
    assert_eq!(record["key"], "opti");
    assert_eq!(record["files"]["b.txt"], sha256(b"B"));
    // No staging leftovers.
    let names: Vec<_> = std::fs::read_dir(store.root()).unwrap().flatten().collect();
    assert_eq!(names.len(), 1);

    // Already installed: no network needed (server accepted only one request).
    store
        .install("opti", &comp, &a, &UreqOpener, &mut |_, _| {})
        .unwrap();

    std::fs::remove_file(store.path("opti", "1.2", "b.txt")).unwrap();
    assert!(!store.ready("opti", "1.2", &a.members));
    store.remove("opti", "1.2").unwrap();
    assert!(!dir.exists());
    store.remove("opti", "1.2").unwrap();
}

#[test]
fn empty_members_keeps_everything() {
    let body = make_zip(&[("x/1", b"1", 0o644), ("2", b"2", 0o644)]);
    let url = serve(body.clone(), 1);
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::new(tmp.path());
    let a = asset(url, &body, &[]);
    store
        .install("k", &entry("v", a.clone()), &a, &UreqOpener, &mut |_, _| {})
        .unwrap();
    assert!(store.ready("k", "v", &[]));
    assert!(store.path("k", "v", "x/1").is_file());
}

#[test]
fn failed_install_leaves_nothing() {
    let body = make_zip(&[("a", b"1", 0o644)]);
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::new(tmp.path());

    // Hash mismatch.
    let url = serve(body.clone(), 1);
    let mut bad = asset(url, &body, &["a"]);
    bad.sha256 = sha256(b"nope");
    let err = store
        .install(
            "k",
            &entry("1", bad.clone()),
            &bad,
            &UreqOpener,
            &mut |_, _| {},
        )
        .unwrap_err();
    assert!(matches!(err, StoreError::Fetch(_)), "{err}");

    // Missing member.
    let url = serve(body.clone(), 1);
    let missing = asset(url, &body, &["zzz"]);
    let err = store
        .install(
            "k",
            &entry("1", missing.clone()),
            &missing,
            &UreqOpener,
            &mut |_, _| {},
        )
        .unwrap_err();
    assert!(matches!(err, StoreError::Extract(_)), "{err}");

    assert!(std::fs::read_dir(tmp.path()).unwrap().next().is_none());
    assert!(leftovers(tmp.path()).is_empty());
    assert!(!store.ready("k", "1", &s(&["a"])));
}

#[test]
fn invalid_names_rejected() {
    let body = make_zip(&[("a", b"1", 0o644)]);
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::new(tmp.path());
    let a = asset("https://x/y".into(), &body, &["a"]);
    for (key, version) in [("../k", "1"), ("k", ".."), ("k", "a/b"), ("", "1")] {
        let err = store
            .install(
                key,
                &entry(version, a.clone()),
                &a,
                &UreqOpener,
                &mut |_, _| {},
            )
            .unwrap_err();
        assert!(matches!(err, StoreError::InvalidName(_)));
    }
}

#[test]
fn stale_and_installed_versions() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::new(tmp.path());
    let record = |dir: &str, key: &str, version: &str| {
        let path = tmp.path().join(dir);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(
            path.join(RECORD_FILE),
            format!(r#"{{"key":"{key}","version":"{version}","url":"u","files":{{}}}}"#),
        )
        .unwrap();
    };
    record("fsr4-rx7000-4.0", "fsr4-rx7000", "4.0");
    record("fsr4-4.0", "fsr4", "4.0");
    record("fsr4-3.9", "fsr4", "3.9");
    record("opti-1", "opti", "1");
    std::fs::create_dir_all(tmp.path().join(".staging-1")).unwrap();
    std::fs::write(tmp.path().join("stray-file"), "x").unwrap();

    assert_eq!(store.installed_versions("fsr4"), vec!["3.9", "4.0"]);
    assert_eq!(store.installed_versions("fsr4-rx7000"), vec!["4.0"]);
    assert!(store.installed_versions("none").is_empty());

    let stale = store.stale_folders(&[("fsr4", "4.0"), ("opti", "1")]);
    let names: Vec<_> = stale
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["fsr4-3.9", "fsr4-rx7000-4.0"]);
    assert!(
        Store::new(tmp.path().join("missing"))
            .stale_folders(&[])
            .is_empty()
    );
}

fn plain(name: &str, body: &[u8]) -> Asset {
    Asset {
        name: name.into(),
        url: serve(body.to_vec(), 1),
        sha256: sha256(body),
        size: body.len() as u64,
        archive: ArchiveKind::None,
        members: Vec::new(),
        when: None,
    }
}

fn comp(assets: &[&Asset]) -> ComponentEntry {
    ComponentEntry {
        version: "1".into(),
        supported: None,
        notes: None,
        experimental: false,
        assets: assets.iter().map(|a| (*a).clone()).collect(),
    }
}

fn dir_entries(path: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(path)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn three_plain_assets_share_one_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::new(tmp.path());
    let (a, b, c) = (
        plain("a.dll", b"AA"),
        plain("b.dll", b"BB"),
        plain("c.ini", b"CC"),
    );
    let all = [&a, &b, &c];
    let mut last = (0, 0);
    let dir = store
        .install_all("k", &comp(&all), &all, &UreqOpener, &mut |d, t| {
            last = (d, t)
        })
        .unwrap();
    assert_eq!(dir, store.folder("k", "1"));
    assert_eq!(last, (6, 6));
    for (n, body) in [("a.dll", "AA"), ("b.dll", "BB"), ("c.ini", "CC")] {
        assert_eq!(
            std::fs::read_to_string(store.path("k", "1", n)).unwrap(),
            body
        );
    }
    assert!(store.ready_assets("k", "1", &all));
    assert!(store.ready_assets("k", "1", &[&a]));
    assert_eq!(dir_entries(tmp.path()), vec!["k-1"]);
    let record: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join(RECORD_FILE)).unwrap()).unwrap();
    assert_eq!(record["files"]["b.dll"], sha256(b"BB"));
}

#[test]
fn zip_and_plain_mixed() {
    let body = make_zip(&[("x/1", b"1", 0o644), ("2", b"2", 0o644)]);
    let z = asset(serve(body.clone(), 1), &body, &[]);
    let p = plain("extra.txt", b"E");
    let all = [&z, &p];
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::new(tmp.path());
    assert!(!store.ready_assets("k", "1", &all));
    store
        .install_all("k", &comp(&all), &all, &UreqOpener, &mut |_, _| {})
        .unwrap();
    assert!(store.path("k", "1", "x/1").is_file());
    assert!(store.path("k", "1", "2").is_file());
    assert!(store.path("k", "1", "extra.txt").is_file());
    assert!(store.ready_assets("k", "1", &all));
}

#[test]
fn complete_folder_returns_early() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::new(tmp.path());
    let (a, b) = (plain("a", b"A"), plain("b", b"B"));
    let all = [&a, &b];
    store
        .install_all("k", &comp(&all), &all, &UreqOpener, &mut |_, _| {})
        .unwrap();
    // The servers accepted one request each: a second run must not download.
    let mut calls = 0;
    store
        .install_all("k", &comp(&all), &all, &UreqOpener, &mut |_, _| calls += 1)
        .unwrap();
    assert_eq!(calls, 0);
}

#[test]
fn incomplete_folder_is_completed() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::new(tmp.path());
    let (a, b, c) = (plain("a", b"A"), plain("b", b"B"), plain("c", b"C"));
    store
        .install("k", &comp(&[&a]), &a, &UreqOpener, &mut |_, _| {})
        .unwrap();
    assert!(store.ready_assets("k", "1", &[&a]));
    let all = [&a, &b, &c];
    assert!(!store.ready_assets("k", "1", &all));
    let mut last = (0, 0);
    store
        .install_all("k", &comp(&all), &all, &UreqOpener, &mut |d, t| {
            last = (d, t)
        })
        .unwrap();
    // Only the two missing assets were fetched (a's server is spent).
    assert_eq!(last, (2, 2));
    assert!(store.ready_assets("k", "1", &all));
    assert_eq!(
        std::fs::read_to_string(store.path("k", "1", "a")).unwrap(),
        "A"
    );
    assert_eq!(dir_entries(tmp.path()), vec!["k-1"]);
}

#[test]
fn colliding_paths_are_rejected_before_download() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::new(tmp.path());
    let a = plain("same.bin", b"A");
    let body = make_zip(&[("same.bin", b"Z", 0o644)]);
    let z = asset("http://127.0.0.1:1/never".into(), &body, &["same.bin"]);
    for pair in [[&a, &a], [&a, &z]] {
        let err = store
            .install_all("k", &comp(&pair), &pair, &UreqOpener, &mut |_, _| {})
            .unwrap_err();
        assert!(
            matches!(err, StoreError::PathCollision(ref p) if p == "same.bin"),
            "{err}"
        );
    }
    assert!(dir_entries(tmp.path()).is_empty());
}

#[test]
fn failed_second_download_leaves_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::new(tmp.path());
    let a = plain("a", b"A");
    let mut b = plain("b", b"B");
    b.sha256 = sha256(b"wrong");
    let all = [&a, &b];
    let err = store
        .install_all("k", &comp(&all), &all, &UreqOpener, &mut |_, _| {})
        .unwrap_err();
    assert!(matches!(err, StoreError::Fetch(_)), "{err}");
    assert!(dir_entries(tmp.path()).is_empty());
    assert!(!store.ready_assets("k", "1", &all));
}

#[test]
fn old_record_without_assets_field_reads() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::new(tmp.path());
    let dir = tmp.path().join("k-1");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a"), "A").unwrap();
    std::fs::write(
        dir.join(RECORD_FILE),
        format!(
            r#"{{"key":"k","version":"1","url":"u","files":{{"a":"{}"}}}}"#,
            sha256(b"A")
        ),
    )
    .unwrap();
    let a = plain("a", b"A");
    assert!(store.ready_assets("k", "1", &[&a]));
    assert!(store.ready("k", "1", &[]));
    assert_eq!(store.installed_versions("k"), vec!["1"]);
    // An archive without members needs the marker an old record lacks.
    let body = make_zip(&[("a", b"A", 0o644)]);
    let z = asset("u".into(), &body, &[]);
    assert!(!store.ready_assets("k", "1", &[&z]));
}
