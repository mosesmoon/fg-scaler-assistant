//! Tests of the pure `upstream` logic. `xtask` is a binary crate, so the module is included
//! by path instead of imported.
#![allow(clippy::unwrap_used, dead_code)]

#[path = "../src/upstream.rs"]
mod upstream;

use fgsa_updater::github::{Release, ReleaseAsset};
use fgsa_updater::manifest::Manifest;
use upstream::{Report, Status, UNVERIFIED_MARKER, apply, check_all, parse_args, to_json};

const SHA_OLD: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const SHA_NEW: &str = "2222222222222222222222222222222222222222222222222222222222222222";

fn manifest_text() -> String {
    format!(
        r#"{{
  "schema": 1,
  "generated": "2026-11-28",
  "components": {{
    "dxc": {{
      "version": "1.9.2607",
      "supported": "pinned compiler",
      "notes": "",
      "experimental": false,
      "assets": [
        {{
          "name": "dxc_2026_07_29.zip",
          "url": "https://example.com/dxc.zip",
          "sha256": "{SHA_OLD}",
          "size": 10,
          "archive": "zip",
          "members": []
        }}
      ]
    }},
    "fsr4-dll": {{
      "version": "dll-2026-11-05",
      "supported": "checked",
      "assets": [
        {{
          "name": "fsr4-rx7000-2026-11-05.7z",
          "url": "https://example.com/old-a.7z",
          "sha256": "{SHA_OLD}",
          "size": 10,
          "archive": "7z",
          "members": [],
          "when": {{
            "gpu_pack": "rx7000"
          }}
        }},
        {{
          "name": "fsr4-rx6000-2026-11-05.7z",
          "url": "https://example.com/old-b.7z",
          "sha256": "{SHA_OLD}",
          "size": 11,
          "archive": "7z",
          "members": []
        }}
      ]
    }},
    "helixsr": {{
      "version": "3.3.0",
      "supported": "ok",
      "assets": [
        {{
          "name": "HelixSR-3.3.0.zip",
          "url": "https://example.com/old.zip",
          "sha256": "{SHA_OLD}",
          "size": 10,
          "archive": "zip",
          "members": []
        }}
      ]
    }},
    "mako-renderer": {{
      "version": "5.0.0",
      "supported": "render-v5.0.0",
      "assets": [
        {{
          "name": "MAKO-Renderer-v5.0.0-linux.tar.xz",
          "url": "https://example.com/old.tar.xz",
          "sha256": "{SHA_OLD}",
          "size": 10,
          "archive": "tar.xz",
          "members": []
        }}
      ]
    }},
    "optiscaler": {{
      "version": "0.9.4",
      "supported": "ok",
      "assets": [
        {{
          "name": "Optiscaler_0.9.4-final.20260718._MM.7z",
          "url": "https://example.com/old.7z",
          "sha256": "{SHA_OLD}",
          "size": 10,
          "archive": "7z",
          "members": []
        }}
      ]
    }}
  }}
}}
"#
    )
}

fn asset(name: &str, digest: bool) -> ReleaseAsset {
    ReleaseAsset {
        name: name.to_string(),
        url: format!("https://example.com/new/{name}"),
        size: 99,
        sha256: digest.then(|| SHA_NEW.to_string()),
    }
}

fn release(tag: &str, prerelease: bool, assets: Vec<ReleaseAsset>) -> Release {
    Release {
        tag: tag.to_string(),
        name: tag.to_string(),
        draft: false,
        prerelease,
        published_at: None,
        assets,
    }
}

type Upstreams = Vec<(&'static str, Vec<Release>)>;

/// Fake upstreams: repo name to releases. Unknown repos fail.
fn fetcher(releases: Upstreams) -> impl Fn(&str, &str) -> Result<Vec<Release>, String> {
    move |_owner, repo| {
        releases
            .iter()
            .find(|(name, _)| *name == repo)
            .map(|(_, list)| list.clone())
            .ok_or_else(|| "unreachable".to_string())
    }
}

fn report<'a>(reports: &'a [Report], key: &str) -> &'a Report {
    reports.iter().find(|r| r.key == key).unwrap()
}

fn all_current() -> Upstreams {
    vec![
        ("MAKO", vec![release("render-v5.0.0", false, vec![])]),
        ("OptiScaler", vec![release("v0.9.4", false, vec![])]),
        (
            "fsr4-shader-performance-overrides",
            vec![release("dll-2026-11-05", false, vec![])],
        ),
        ("HelixSR", vec![release("v3.3.0", false, vec![])]),
    ]
}

fn with(mut data: Upstreams, repo: &'static str, releases: Vec<Release>) -> Upstreams {
    for entry in &mut data {
        if entry.0 == repo {
            entry.1 = releases;
            return data;
        }
    }
    unreachable!("unknown repo {repo}")
}

fn manifest() -> Manifest {
    Manifest::parse(&manifest_text()).unwrap()
}

fn fsr4_release() -> Vec<Release> {
    vec![release(
        "dll-2026-11-22",
        false,
        vec![
            asset("fsr4-rx7000-2026-11-22.7z", true),
            asset("fsr4-rx6000-2026-11-22.7z", true),
        ],
    )]
}

#[test]
fn up_to_date_everywhere() {
    let reports = check_all(&manifest(), &fetcher(all_current()));
    for key in ["fsr4-dll", "helixsr", "mako-renderer", "optiscaler"] {
        assert_eq!(report(&reports, key).status, Status::UpToDate, "{key}");
    }
    assert_eq!(
        upstream::format_line(report(&reports, "helixsr")),
        "helixsr  pinned=3.3.0  latest=3.3.0  status=up-to-date"
    );
}

#[test]
fn newer_release_is_reported() {
    let data = with(
        all_current(),
        "HelixSR",
        vec![
            release("v3.4.0", false, vec![asset("HelixSR-3.4.0.zip", true)]),
            release("v3.3.0", false, vec![]),
        ],
    );
    let reports = check_all(&manifest(), &fetcher(data));
    let found = report(&reports, "helixsr");
    assert_eq!(found.status, Status::NewerAvailable);
    assert_eq!(found.latest.as_deref(), Some("3.4.0"));
    assert_eq!(
        upstream::format_line(found),
        "helixsr  pinned=3.3.0  latest=3.4.0  status=newer-available"
    );
    let adoption = found.adoption.clone().unwrap().unwrap();
    assert_eq!(adoption.version, "3.4.0");
    assert_eq!(adoption.assets[0].name, "HelixSR-3.4.0.zip");
}

#[test]
fn mako_ignores_other_tag_prefixes() {
    let data = with(
        all_current(),
        "MAKO",
        vec![
            release("plugin-v6.0.0", false, vec![]),
            release("render-v5.0.0", false, vec![]),
        ],
    );
    let reports = check_all(&manifest(), &fetcher(data));
    let found = report(&reports, "mako-renderer");
    assert_eq!(found.status, Status::UpToDate);
    assert_eq!(found.latest.as_deref(), Some("5.0.0"));
}

#[test]
fn prereleases_are_ignored() {
    let data = with(
        all_current(),
        "OptiScaler",
        vec![
            release("v0.10.0-pre1", true, vec![]),
            release("v0.9.4", false, vec![]),
        ],
    );
    let reports = check_all(&manifest(), &fetcher(data));
    assert_eq!(report(&reports, "optiscaler").status, Status::UpToDate);
}

#[test]
fn pinned_components_are_untouched_and_unfetched() {
    let reports = check_all(&manifest(), &fetcher(all_current()));
    let found = report(&reports, "dxc");
    assert_eq!(found.status, Status::Pinned);
    assert_eq!(found.latest, None);
    assert!(found.adoption.is_none());
    assert_eq!(
        upstream::format_line(found),
        "dxc  pinned=1.9.2607  latest=-  status=pinned"
    );
}

#[test]
fn fetch_failure_is_an_error_status() {
    let reports = check_all(&manifest(), &fetcher(vec![]));
    assert_eq!(
        report(&reports, "helixsr").status,
        Status::Error("unreachable".into())
    );
    assert!(upstream::all_fetches_failed(&reports));
    let reports = check_all(&manifest(), &fetcher(all_current()));
    assert!(!upstream::all_fetches_failed(&reports));
}

#[test]
fn multi_asset_names_get_the_date_substituted() {
    let data = with(
        all_current(),
        "fsr4-shader-performance-overrides",
        fsr4_release(),
    );
    let reports = check_all(&manifest(), &fetcher(data));
    let found = report(&reports, "fsr4-dll");
    assert_eq!(found.status, Status::NewerAvailable);
    let adoption = found.adoption.clone().unwrap().unwrap();
    assert_eq!(adoption.version, "dll-2026-11-22");
    let names: Vec<_> = adoption.assets.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(
        names,
        ["fsr4-rx7000-2026-11-22.7z", "fsr4-rx6000-2026-11-22.7z"]
    );
}

#[test]
fn multi_asset_with_one_missing_asset_is_not_adopted() {
    let data = with(
        all_current(),
        "fsr4-shader-performance-overrides",
        vec![release(
            "dll-2026-11-22",
            false,
            vec![asset("fsr4-rx7000-2026-11-22.7z", true)],
        )],
    );
    let reports = check_all(&manifest(), &fetcher(data));
    assert!(
        report(&reports, "fsr4-dll")
            .adoption
            .clone()
            .unwrap()
            .is_err()
    );
}

#[test]
fn unmatched_asset_name_is_not_adopted() {
    let data = with(
        all_current(),
        "OptiScaler",
        vec![release(
            "v0.9.5",
            false,
            vec![asset("Optiscaler_0.9.5-final.20261001._MM.7z", true)],
        )],
    );
    let reports = check_all(&manifest(), &fetcher(data));
    let found = report(&reports, "optiscaler");
    assert_eq!(found.status, Status::NewerAvailable);
    assert!(found.adoption.clone().unwrap().is_err());
    let text = manifest_text();
    let (out, changed) = apply(&text, &reports).unwrap();
    assert!(changed.is_empty());
    assert_eq!(out, text);
}

#[test]
fn missing_digest_is_not_adopted() {
    let data = with(
        all_current(),
        "HelixSR",
        vec![release(
            "v3.4.0",
            false,
            vec![asset("HelixSR-3.4.0.zip", false)],
        )],
    );
    let reports = check_all(&manifest(), &fetcher(data));
    let found = report(&reports, "helixsr");
    assert_eq!(found.status, Status::NewerAvailable);
    assert!(found.adoption.clone().unwrap().is_err());
    assert!(to_json(&reports).contains("\"adoptable\": false"));
    let (_, changed) = apply(&manifest_text(), &reports).unwrap();
    assert!(changed.is_empty());
}

#[test]
fn write_changes_only_adopted_components_and_adds_marker() {
    let data = with(
        all_current(),
        "MAKO",
        vec![release(
            "render-v5.1.0",
            false,
            vec![asset("MAKO-Renderer-v5.1.0-linux.tar.xz", true)],
        )],
    );
    let reports = check_all(&manifest(), &fetcher(data));
    let text = manifest_text();
    let (out, changed) = apply(&text, &reports).unwrap();
    assert_eq!(changed, ["mako-renderer"]);
    assert!(out.ends_with("}\n") && !out.ends_with("\n\n"));

    // Everything outside mako-renderer is byte-identical.
    let start = text.find("    \"mako-renderer\"").unwrap();
    let end = text.find("    \"optiscaler\"").unwrap();
    let out_start = out.find("    \"mako-renderer\"").unwrap();
    let out_end = out.find("    \"optiscaler\"").unwrap();
    assert_eq!(text[..start], out[..out_start]);
    assert_eq!(text[end..], out[out_end..]);

    // The adopted component is rewritten, keeping key order.
    let new = Manifest::parse(&out).unwrap();
    let entry = &new.components["mako-renderer"];
    assert_eq!(entry.version, "5.1.0");
    assert_eq!(
        entry.supported.as_deref(),
        Some(format!("render-v5.0.0{UNVERIFIED_MARKER}").as_str())
    );
    let first = &entry.assets[0];
    assert_eq!(first.name, "MAKO-Renderer-v5.1.0-linux.tar.xz");
    assert_eq!(
        first.url,
        "https://example.com/new/MAKO-Renderer-v5.1.0-linux.tar.xz"
    );
    assert_eq!(first.sha256, SHA_NEW);
    assert_eq!(first.size, 99);
    let block = &out[out_start..out_end];
    let mut at = 0;
    for key in [
        "\"version\"",
        "\"supported\"",
        "\"assets\"",
        "\"name\"",
        "\"url\"",
        "\"sha256\"",
        "\"size\"",
        "\"archive\"",
    ] {
        at += block[at..].find(key).unwrap();
    }
}

#[test]
fn write_keeps_when_conditions_of_multi_asset_components() {
    let data = with(
        all_current(),
        "fsr4-shader-performance-overrides",
        fsr4_release(),
    );
    let reports = check_all(&manifest(), &fetcher(data));
    let (out, changed) = apply(&manifest_text(), &reports).unwrap();
    assert_eq!(changed, ["fsr4-dll"]);
    let new = Manifest::parse(&out).unwrap();
    let entry = &new.components["fsr4-dll"];
    assert_eq!(entry.version, "dll-2026-11-22");
    assert_eq!(entry.assets[0].when.as_ref().unwrap()["gpu_pack"], "rx7000");
    assert!(entry.assets[1].when.is_none());
    assert!(!out.contains("\"when\": null"));
}

#[test]
fn rewriting_without_changes_is_a_fixed_point() {
    let text = manifest_text();
    let (out, changed) = apply(&text, &[]).unwrap();
    assert!(changed.is_empty());
    assert_eq!(out, text);
}

#[test]
fn argument_parsing() {
    let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(parse_args(&args(&[])).is_ok());
    assert!(parse_args(&args(&["--dry-run", "--json"])).unwrap().json);
    assert!(parse_args(&args(&["--write"])).unwrap().write);
    assert!(parse_args(&args(&["--write", "--dry-run"])).is_err());
    assert!(parse_args(&args(&["--bogus"])).is_err());
}
