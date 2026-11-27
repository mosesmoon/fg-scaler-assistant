#![allow(clippy::unwrap_used)]

mod common;

use std::ffi::OsStr;
use std::os::unix::fs::PermissionsExt;

use common::{gzip, make_tar, make_zip};
use fgsa_updater::extract::{ExtractError, extract, extract_7z, find_seven_zip};
use fgsa_updater::manifest::ArchiveKind;

fn write(dir: &std::path::Path, name: &str, data: &[u8]) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, data).unwrap();
    path
}

fn s(items: &[&str]) -> Vec<String> {
    items.iter().map(|i| i.to_string()).collect()
}

#[test]
fn zip_member_only_and_exec_bit() {
    let tmp = tempfile::tempdir().unwrap();
    let bytes = make_zip(&[
        ("a/run.sh", b"#!/bin/sh", 0o755),
        ("a/data", b"d", 0o644),
        ("skip", b"x", 0o644),
    ]);
    let archive = write(tmp.path(), "x.zip", &bytes);
    let out = tmp.path().join("out");
    extract(ArchiveKind::Zip, &archive, &out, &s(&["a/run.sh"]), "x.zip").unwrap();
    assert!(out.join("a/run.sh").is_file());
    assert!(!out.join("a/data").exists());
    assert!(!out.join("skip").exists());
    let mode = std::fs::metadata(out.join("a/run.sh"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0o111);

    let all = tmp.path().join("all");
    extract(ArchiveKind::Zip, &archive, &all, &[], "x.zip").unwrap();
    assert!(all.join("a/data").is_file() && all.join("skip").is_file());
}

#[test]
fn zip_missing_member_is_error() {
    let tmp = tempfile::tempdir().unwrap();
    let archive = write(tmp.path(), "x.zip", &make_zip(&[("a", b"1", 0o644)]));
    let err = extract(
        ArchiveKind::Zip,
        &archive,
        &tmp.path().join("o"),
        &s(&["b"]),
        "x.zip",
    )
    .unwrap_err();
    assert!(matches!(err, ExtractError::MissingMember(_)));
}

#[test]
fn zip_rejects_traversal() {
    let tmp = tempfile::tempdir().unwrap();
    for name in ["../evil", "a/../../evil", "/abs/evil"] {
        let archive = write(
            tmp.path(),
            "x.zip",
            &make_zip(&[("ok", b"1", 0o644), (name, b"x", 0o644)]),
        );
        let out = tmp.path().join("out");
        let err = extract(ArchiveKind::Zip, &archive, &out, &[], "x.zip").unwrap_err();
        assert!(matches!(err, ExtractError::UnsafePath(_)), "{name}: {err}");
        assert!(!tmp.path().join("evil").exists());
    }
}

#[test]
fn tar_gz_extracts_members_and_modes() {
    let tmp = tempfile::tempdir().unwrap();
    let tar = make_tar(&[("bin/tool", b"x", 0o755), ("doc", b"y", 0o644)]);
    let archive = write(tmp.path(), "x.tar.gz", &gzip(&tar));
    let out = tmp.path().join("out");
    extract(ArchiveKind::TarGz, &archive, &out, &s(&["bin/tool"]), "x").unwrap();
    assert!(out.join("bin/tool").is_file());
    assert!(!out.join("doc").exists());
    assert_eq!(
        std::fs::metadata(out.join("bin/tool"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o755
    );
}

#[test]
fn tar_rejects_traversal_and_absolute() {
    let tmp = tempfile::tempdir().unwrap();
    for name in ["../evil", "x/../../evil", "/etc/evil"] {
        let archive = write(
            tmp.path(),
            "x.tar.gz",
            &gzip(&make_tar(&[(name, b"x", 0o644)])),
        );
        let err = extract(
            ArchiveKind::TarGz,
            &archive,
            &tmp.path().join("out"),
            &[],
            "x",
        )
        .unwrap_err();
        assert!(matches!(err, ExtractError::UnsafePath(_)), "{name}: {err}");
        assert!(!tmp.path().join("evil").exists());
    }
}

#[test]
fn tar_xz_roundtrip() {
    use std::io::Write;
    let tmp = tempfile::tempdir().unwrap();
    let mut enc = xz2::write::XzEncoder::new(Vec::new(), 1);
    enc.write_all(&make_tar(&[("f", b"hello", 0o644)])).unwrap();
    let archive = write(tmp.path(), "x.tar.xz", &enc.finish().unwrap());
    let out = tmp.path().join("out");
    extract(ArchiveKind::TarXz, &archive, &out, &[], "x").unwrap();
    assert_eq!(std::fs::read(out.join("f")).unwrap(), b"hello");
}

#[test]
fn tar_rejects_escaping_symlink() {
    let tmp = tempfile::tempdir().unwrap();
    let mut buf = Vec::new();
    {
        let mut builder = tar::Builder::new(&mut buf);
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::Symlink);
        header.set_size(0);
        header.set_mode(0o777);
        builder
            .append_link(&mut header, "link", "../../outside")
            .unwrap();
        builder.finish().unwrap();
    }
    let archive = write(tmp.path(), "x.tar.gz", &gzip(&buf));
    let err = extract(
        ArchiveKind::TarGz,
        &archive,
        &tmp.path().join("out"),
        &[],
        "x",
    )
    .unwrap_err();
    assert!(matches!(err, ExtractError::UnsafePath(_)), "{err}");
}

#[test]
fn tar_rejects_write_through_symlink() {
    let tmp = tempfile::tempdir().unwrap();
    let mut buf = Vec::new();
    {
        let mut builder = tar::Builder::new(&mut buf);
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::Symlink);
        header.set_size(0);
        header.set_mode(0o777);
        builder.append_link(&mut header, "d", ".").unwrap();
        let mut file = tar::Header::new_gnu();
        file.set_size(1);
        file.set_mode(0o644);
        builder.append_data(&mut file, "d/f", &b"x"[..]).unwrap();
        builder.finish().unwrap();
    }
    let archive = write(tmp.path(), "x.tar.gz", &gzip(&buf));
    let err = extract(
        ArchiveKind::TarGz,
        &archive,
        &tmp.path().join("out"),
        &[],
        "x",
    )
    .unwrap_err();
    assert!(matches!(err, ExtractError::UnsafePath(_)), "{err}");
}

#[test]
fn none_copies_file() {
    let tmp = tempfile::tempdir().unwrap();
    let archive = write(tmp.path(), "dl", b"payload");
    let out = tmp.path().join("out");
    extract(ArchiveKind::None, &archive, &out, &[], "tool.dll").unwrap();
    assert_eq!(std::fs::read(out.join("tool.dll")).unwrap(), b"payload");
}

fn script(dir: &std::path::Path, name: &str, body: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn seven_zip_tool_order() {
    let bin = tempfile::tempdir().unwrap();
    assert!(find_seven_zip(None, Some(bin.path().as_os_str())).is_none());
    script(bin.path(), "bsdtar", "");
    let tool = find_seven_zip(None, Some(bin.path().as_os_str())).unwrap();
    assert!(tool.bsdtar);
    script(bin.path(), "7za", "");
    assert!(
        find_seven_zip(None, Some(bin.path().as_os_str()))
            .unwrap()
            .program
            .ends_with("7za")
    );
    script(bin.path(), "7z", "");
    assert!(
        find_seven_zip(None, Some(bin.path().as_os_str()))
            .unwrap()
            .program
            .ends_with("7z")
    );
    script(bin.path(), "7zz", "");
    assert!(
        find_seven_zip(None, Some(bin.path().as_os_str()))
            .unwrap()
            .program
            .ends_with("7zz")
    );
    let env = script(bin.path(), "custom", "");
    let found = find_seven_zip(Some(env.as_os_str()), Some(bin.path().as_os_str())).unwrap();
    assert_eq!(found.program, env);
    // A missing override falls through to PATH.
    let found = find_seven_zip(
        Some(OsStr::new("/nonexistent/7z")),
        Some(bin.path().as_os_str()),
    )
    .unwrap();
    assert!(found.program.ends_with("7zz"));
}

#[test]
fn seven_zip_invocation_and_failure() {
    let tmp = tempfile::tempdir().unwrap();
    let archive = write(tmp.path(), "a.7z", b"x");
    let log = tmp.path().join("args");
    let ok = script(
        tmp.path(),
        "fake7z",
        &format!("echo \"$@\" > '{}'", log.display()),
    );
    let tool = find_seven_zip(Some(ok.as_os_str()), None).unwrap();
    let out = tmp.path().join("out");
    extract_7z(&tool, &archive, &out, &s(&["m1", "m2"])).unwrap();
    let args = std::fs::read_to_string(&log).unwrap();
    assert_eq!(
        args.trim(),
        format!(
            "x -y -bso0 -bsp0 -o{} {} m1 m2",
            out.display(),
            archive.display()
        )
    );

    let bad = script(tmp.path(), "bad7z", "echo broken >&2; exit 2");
    let tool = find_seven_zip(Some(bad.as_os_str()), None).unwrap();
    let err = extract_7z(&tool, &archive, &out, &[]).unwrap_err();
    assert!(
        matches!(&err, ExtractError::Tool(t) if t.contains("broken")),
        "{err}"
    );
}
