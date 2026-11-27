#![allow(clippy::unwrap_used)]

use fgsa_updater::manifest::{
    ArchiveKind, CompatDb, Manifest, ManifestError, Source, load_with_fallback, normalize_title,
};

const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn manifest_json(version: &str) -> String {
    format!(
        r#"{{"schema":1,"generated":"2026-11-01","future":true,"components":{{"opti":{{"version":"{version}","assets":[
        {{"name":"a.7z","url":"https://x/a.7z","sha256":"{HASH}","size":10,"archive":"7z","members":["a.dll"],"when":{{"gpu_pack":"rx7000"}}}},
        {{"name":"b.bin","url":"https://x/b","sha256":"{HASH}","size":1,"archive":"none"}}]}}}}}}"#
    )
}

#[test]
fn parses_manifest_with_optionals() {
    let m = Manifest::parse(&manifest_json("1.0")).unwrap();
    assert_eq!(m.generated, "2026-11-01");
    let c = &m.components["opti"];
    assert_eq!(c.version, "1.0");
    assert!(!c.experimental && c.notes.is_none() && c.supported.is_none());
    assert_eq!(c.assets[0].archive, ArchiveKind::SevenZ);
    assert_eq!(c.assets[0].when.as_ref().unwrap()["gpu_pack"], "rx7000");
    assert!(c.assets[1].members.is_empty() && c.assets[1].when.is_none());
}

fn with(from: &str, to: &str) -> String {
    manifest_json("1").replace(from, to)
}

#[test]
fn validation_errors() {
    let bad_sha = with(HASH, "abc");
    assert!(matches!(
        Manifest::parse(&bad_sha),
        Err(ManifestError::InvalidSha256 { .. })
    ));
    let non_hex = with(HASH, &"g".repeat(64));
    assert!(matches!(
        Manifest::parse(&non_hex),
        Err(ManifestError::InvalidSha256 { .. })
    ));
    assert!(matches!(
        Manifest::parse(&with(r#""size":10"#, r#""size":0"#)),
        Err(ManifestError::InvalidSize { .. })
    ));
    assert!(matches!(
        Manifest::parse(&with("https://x/a.7z", "http://x/a.7z")),
        Err(ManifestError::InsecureUrl { .. })
    ));
    assert!(matches!(
        Manifest::parse(&with(r#""name":"b.bin""#, r#""name":"a.7z""#)),
        Err(ManifestError::DuplicateAsset { .. })
    ));
    assert!(matches!(
        Manifest::parse(&with(r#""schema":1"#, r#""schema":2"#)),
        Err(ManifestError::UnsupportedSchema(2))
    ));
    assert!(matches!(Manifest::parse("{"), Err(ManifestError::Parse(_))));
}

#[test]
fn compat_parse_and_lookup() {
    let db = CompatDb::parse(
        r#"{"schema":1,"games":{"1245620":{"optiscaler_name":"dbghelp.dll","hide":["x"]},
        "eldenring":{"notes_key":"n"},"empty":{}}}"#,
    )
    .unwrap();
    assert_eq!(
        db.lookup(Some("1245620"), "whatever")
            .unwrap()
            .optiscaler_name
            .as_deref(),
        Some("dbghelp.dll")
    );
    assert_eq!(
        db.lookup(None, "ELDEN RING™").unwrap().notes_key.as_deref(),
        Some("n")
    );
    assert!(db.lookup(Some("9"), "Other").is_none());
    assert!(db.lookup(None, "!!!").is_none());
    assert!(db.games["empty"].hide.is_empty());
    assert!(matches!(
        CompatDb::parse(r#"{"schema":5}"#),
        Err(ManifestError::UnsupportedSchema(5))
    ));
    assert_eq!(
        normalize_title("The Witcher 3: Wild Hunt"),
        "thewitcher3wildhunt"
    );
}

#[test]
fn fallback_order_remote_cache_bundled() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("sub/manifest.json");
    let bundled = manifest_json("bundled");
    let fail = || Err::<String, String>("offline".into());

    // Nothing cached: bundled.
    let loaded = load_with_fallback::<Manifest, _>(fail, &cache, &bundled).unwrap();
    assert_eq!(loaded.source, Source::Bundled);
    assert_eq!(loaded.value.components["opti"].version, "bundled");

    // Remote wins and is cached.
    let loaded = load_with_fallback::<Manifest, _>(
        || Ok::<_, String>(manifest_json("remote")),
        &cache,
        &bundled,
    )
    .unwrap();
    assert_eq!(loaded.source, Source::Remote);
    assert_eq!(loaded.value.components["opti"].version, "remote");
    assert!(std::fs::read_to_string(&cache).unwrap().contains("remote"));
    assert_eq!(
        std::fs::read_dir(cache.parent().unwrap()).unwrap().count(),
        1
    );

    // Fetch failure: cache.
    let loaded = load_with_fallback::<Manifest, _>(fail, &cache, &bundled).unwrap();
    assert_eq!(loaded.source, Source::Cache);
    assert_eq!(loaded.value.components["opti"].version, "remote");

    // Invalid remote is rejected and does not overwrite the cache.
    let invalid = manifest_json("evil").replace("https://x/a.7z", "http://x/a.7z");
    let loaded =
        load_with_fallback::<Manifest, _>(|| Ok::<_, String>(invalid), &cache, &bundled).unwrap();
    assert_eq!(loaded.source, Source::Cache);
    assert!(std::fs::read_to_string(&cache).unwrap().contains("remote"));

    // Corrupt cache: bundled.
    std::fs::write(&cache, "not json").unwrap();
    let loaded = load_with_fallback::<Manifest, _>(fail, &cache, &bundled).unwrap();
    assert_eq!(loaded.source, Source::Bundled);

    // Invalid bundled copy is an error.
    assert!(load_with_fallback::<Manifest, _>(fail, &cache, "{}").is_err());
}

#[test]
fn fallback_works_for_compat() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("compat.json");
    let loaded = load_with_fallback::<CompatDb, _>(
        || Ok::<_, String>(r#"{"schema":1,"games":{}}"#.to_string()),
        &cache,
        r#"{"schema":1}"#,
    )
    .unwrap();
    assert_eq!(loaded.source, Source::Remote);
}
