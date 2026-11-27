#![allow(clippy::unwrap_used)]

use std::cmp::Ordering;

use fgsa_updater::fetch::FetchError;
use fgsa_updater::github::{
    GithubError, compare_tags, latest_stable, list_releases, parse_releases, parse_version,
};

const HASH: &str = "ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789";

fn json() -> String {
    format!(
        r#"[
 {{"tag_name":"v3.4.0-rc1","name":"rc","draft":false,"prerelease":true,"published_at":"2026-11-03T00:00:00Z","assets":[]}},
 {{"tag_name":"v3.5.0","name":"draft","draft":true,"prerelease":false,"published_at":null,"assets":[]}},
 {{"tag_name":"v3.3.0","name":"Stable","draft":false,"prerelease":false,"published_at":"2026-11-01T00:00:00Z","extra":1,"assets":[
   {{"name":"H-3.3.0.zip","browser_download_url":"https://g/h.zip","size":42,"digest":"sha256:{HASH}"}},
   {{"name":"nodigest.zip","browser_download_url":"https://g/n.zip","size":1,"digest":null}},
   {{"name":"missing.zip","browser_download_url":"https://g/m.zip","size":2}},
   {{"name":"bad.zip","browser_download_url":"https://g/b.zip","size":3,"digest":"sha1:abc"}}]}},
 {{"tag_name":"v3.2.1","name":null,"draft":false,"prerelease":false,"published_at":"2026-10-01T00:00:00Z","assets":[]}}
]"#
    )
}

#[test]
fn parses_flags_and_digests() {
    let releases = parse_releases(&json()).unwrap();
    assert_eq!(releases.len(), 4);
    assert!(releases[0].prerelease && !releases[0].draft);
    assert!(releases[1].draft && releases[1].published_at.is_none());
    let stable = &releases[2];
    assert_eq!(stable.tag, "v3.3.0");
    assert_eq!(
        stable.assets[0].sha256.as_deref(),
        Some(HASH.to_ascii_lowercase().as_str())
    );
    assert_eq!(stable.assets[0].size, 42);
    assert_eq!(stable.assets[0].url, "https://g/h.zip");
    assert!(stable.assets[1].sha256.is_none());
    assert!(stable.assets[2].sha256.is_none());
    assert!(stable.assets[3].sha256.is_none());
    assert_eq!(releases[3].name, "");
}

#[test]
fn latest_stable_skips_drafts_and_prereleases() {
    let releases = parse_releases(&json()).unwrap();
    assert_eq!(latest_stable(&releases).unwrap().tag, "v3.3.0");
    assert!(latest_stable(&releases[..2]).is_none());
    assert!(latest_stable(&[]).is_none());
}

#[test]
fn latest_stable_prefers_highest_version_not_order() {
    let json = r#"[
      {"tag_name":"v1.9.0","draft":false,"prerelease":false},
      {"tag_name":"v1.10.0","draft":false,"prerelease":false}]"#;
    assert_eq!(
        latest_stable(&parse_releases(json).unwrap()).unwrap().tag,
        "v1.10.0"
    );
}

#[test]
fn list_releases_builds_url_and_propagates_errors() {
    let seen = std::cell::RefCell::new(String::new());
    let fetcher = |url: &str| -> Result<String, FetchError> {
        *seen.borrow_mut() = url.to_string();
        Ok("[]".to_string())
    };
    assert!(list_releases("o", "r", 10, &fetcher).unwrap().is_empty());
    assert_eq!(
        *seen.borrow(),
        "https://api.github.com/repos/o/r/releases?per_page=10"
    );

    let failing = |_: &str| -> Result<String, FetchError> { Err(FetchError::Http("down".into())) };
    assert!(matches!(
        list_releases("o", "r", 1, &failing),
        Err(GithubError::Fetch(_))
    ));
    let garbage = |_: &str| -> Result<String, FetchError> { Ok("{".into()) };
    assert!(matches!(
        list_releases("o", "r", 1, &garbage),
        Err(GithubError::Parse(_))
    ));
}

#[test]
fn version_ordering() {
    assert_eq!(compare_tags("v3.3.0", "v3.2.9"), Some(Ordering::Greater));
    assert_eq!(compare_tags("v1.10.0", "v1.9.0"), Some(Ordering::Greater));
    assert_eq!(compare_tags("v3.3", "v3.3.0"), Some(Ordering::Equal));
    assert_eq!(
        compare_tags("render-v5.0.0", "render-v4.9.9"),
        Some(Ordering::Greater)
    );
    assert_eq!(
        compare_tags("dll-2026-11-05", "dll-2026-10-30"),
        Some(Ordering::Greater)
    );
    assert_eq!(
        compare_tags("dll-2026-11-05", "dll-2026-11-05"),
        Some(Ordering::Equal)
    );
    assert_eq!(compare_tags("v3.3.0-rc1", "v3.3.0"), Some(Ordering::Less));
    assert_eq!(
        compare_tags("v3.3.0-rc2", "v3.3.0-rc1"),
        Some(Ordering::Greater)
    );
    assert_eq!(compare_tags("nightly", "v1.0"), None);
    assert_eq!(
        parse_version("render-v5.0.0").unwrap().numbers,
        vec![5, 0, 0]
    );
    assert_eq!(
        parse_version("dll-2026-11-05").unwrap().numbers,
        vec![2026, 11, 5]
    );
    assert!(parse_version("v3.3.0").unwrap().pre.is_none());
}
