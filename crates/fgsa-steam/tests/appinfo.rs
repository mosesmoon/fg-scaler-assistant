#![allow(clippy::unwrap_used)]
use fgsa_steam::appinfo::{Node, read_appinfo};
use std::path::Path;

enum T {
    S(&'static str),
    M(Vec<(&'static str, T)>),
}

fn key(strings: &mut Vec<String>, k: &str) -> Vec<u8> {
    let idx = strings.iter().position(|s| s == k).unwrap_or_else(|| {
        strings.push(k.to_owned());
        strings.len() - 1
    });
    (idx as u32).to_le_bytes().to_vec()
}

fn kv(strings: &mut Vec<String>, node: &[(&'static str, T)]) -> Vec<u8> {
    let mut out = vec![];
    for (k, v) in node {
        match v {
            T::M(m) => {
                out.push(0);
                out.extend(key(strings, k));
                out.extend(kv(strings, m));
            }
            T::S(s) => {
                out.push(1);
                out.extend(key(strings, k));
                out.extend(s.as_bytes());
                out.push(0);
            }
        }
    }
    out.push(8);
    out
}

fn build_v29(apps: &[(u32, Vec<(&'static str, T)>)]) -> Vec<u8> {
    let mut strings = vec![];
    let mut body = vec![];
    for (id, info) in apps {
        let mut payload = vec![0u8; 60];
        payload.push(0);
        payload.extend(key(&mut strings, "appinfo"));
        payload.extend(kv(&mut strings, info));
        payload.push(8);
        body.extend(id.to_le_bytes());
        body.extend((payload.len() as u32).to_le_bytes());
        body.extend(payload);
    }
    body.extend(0u32.to_le_bytes());
    let table_offset = (16 + body.len()) as i64;
    let mut out = vec![];
    out.extend(0x0756_4429u32.to_le_bytes());
    out.extend(1u32.to_le_bytes());
    out.extend(table_offset.to_le_bytes());
    out.extend(body);
    out.extend((strings.len() as u32).to_le_bytes());
    for s in &strings {
        out.extend(s.as_bytes());
        out.push(0);
    }
    out
}

fn fixture() -> Vec<u8> {
    build_v29(&[
        (
            1,
            vec![(
                "common",
                T::M(vec![("name", T::S("Proton 9")), ("type", T::S("Tool"))]),
            )],
        ),
        (
            292030,
            vec![
                (
                    "common",
                    T::M(vec![
                        ("name", T::S("The Witcher 3")),
                        ("type", T::S("Game")),
                        (
                            "name_localized",
                            T::M(vec![
                                ("tchinese", T::S("巫師3：狂獵")),
                                ("japanese", T::S("ウィッチャー３")),
                            ]),
                        ),
                    ]),
                ),
                (
                    "config",
                    T::M(vec![
                        ("installdir", T::S("Witcher")),
                        (
                            "launch",
                            T::M(vec![(
                                "0",
                                T::M(vec![
                                    ("executable", T::S("redprelauncher.exe")),
                                    ("config", T::M(vec![("oslist", T::S("windows"))])),
                                ]),
                            )]),
                        ),
                    ]),
                ),
            ],
        ),
    ])
}

fn write(dir: &Path, bytes: &[u8]) -> std::path::PathBuf {
    let p = dir.join("appinfo.vdf");
    std::fs::write(&p, bytes).unwrap();
    p
}

#[test]
fn reads_requested_app_v29() {
    let dir = tempfile::tempdir().unwrap();
    let p = write(dir.path(), &fixture());
    let info = read_appinfo(&p, &[292030]).unwrap();
    let app = &info[&292030];
    assert_eq!(
        app.get_path(&["appinfo", "common", "name"])
            .unwrap()
            .as_str(),
        Some("The Witcher 3")
    );
    assert_eq!(
        app.get_path(&["APPINFO", "Config", "InstallDir"])
            .unwrap()
            .as_str(),
        Some("Witcher")
    );
    assert_eq!(
        app.get_path(&["appinfo", "config", "launch", "0", "executable"])
            .unwrap()
            .as_str(),
        Some("redprelauncher.exe")
    );
    assert_eq!(
        app.get_path(&["appinfo", "common", "name_localized", "tchinese"])
            .unwrap()
            .as_str(),
        Some("巫師3：狂獵")
    );
}

#[test]
fn unrequested_app_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let p = write(dir.path(), &fixture());
    let info = read_appinfo(&p, &[1]).unwrap();
    assert_eq!(info.len(), 1);
    assert!(info.contains_key(&1));
    assert!(read_appinfo(&p, &[999]).unwrap().is_empty());
}

#[test]
fn truncated_file_errors() {
    let dir = tempfile::tempdir().unwrap();
    let full = fixture();
    for cut in [0, 4, 10, 30, 100, full.len() / 2] {
        let p = write(dir.path(), &full[..cut]);
        assert!(read_appinfo(&p, &[292030]).is_err(), "cut {cut}");
    }
}

#[test]
fn bad_magic_errors() {
    let dir = tempfile::tempdir().unwrap();
    let p = write(dir.path(), &[0u8; 32]);
    assert!(read_appinfo(&p, &[1]).is_err());
}

#[test]
fn v28_typed_values_and_inline_keys() {
    let mut payload = vec![0u8; 60];
    payload.extend(b"\x00appinfo\x00");
    payload.extend(b"\x02i\x00\xfe\xff\xff\xff");
    payload.extend(b"\x03f\x00\x00\x00\xc0\x3f");
    payload.extend(b"\x07u\x00\x01\x00\x00\x00\x00\x00\x00\x00");
    payload.extend(b"\x0Al\x00\xff\xff\xff\xff\xff\xff\xff\xff");
    payload.extend(b"\x05w\x00h\x00i\x00\x00\x00");
    payload.extend(b"\x08\x0B");
    let mut data = vec![];
    data.extend(0x0756_4428u32.to_le_bytes());
    data.extend(1u32.to_le_bytes());
    data.extend(7u32.to_le_bytes());
    data.extend((payload.len() as u32).to_le_bytes());
    data.extend(payload);
    data.extend(0u32.to_le_bytes());
    let dir = tempfile::tempdir().unwrap();
    let p = write(dir.path(), &data);
    let info = read_appinfo(&p, &[7]).unwrap();
    let a = &info[&7];
    assert_eq!(a.get_path(&["appinfo", "i"]), Some(&Node::Int32(-2)));
    assert_eq!(a.get_path(&["appinfo", "f"]), Some(&Node::Float(1.5)));
    assert_eq!(a.get_path(&["appinfo", "u"]), Some(&Node::UInt64(1)));
    assert_eq!(a.get_path(&["appinfo", "l"]), Some(&Node::Int64(-1)));
    assert_eq!(
        a.get_path(&["appinfo", "w"]),
        Some(&Node::WStr("hi".into()))
    );
}
