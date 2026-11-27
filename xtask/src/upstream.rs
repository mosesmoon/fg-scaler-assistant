//! `upstream`: compare the pinned manifest with each upstream's releases.
//!
//! The comparison and asset matching are pure functions over parsed releases and the parsed
//! manifest; the release fetcher is injected. A newer release is never adopted silently: with
//! `--write` the manifest entry is rewritten and flagged `[UNVERIFIED ...]` for human review.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use fgsa_updater::fetch::FetchError;
use fgsa_updater::github::{Release, compare_tags, latest_stable, list_releases};
use fgsa_updater::manifest::{ComponentEntry, Manifest};
use serde::Serialize;
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::ser::{SerializeMap, SerializeSeq, Serializer};
use serde_json::Value as Leaf;

/// Text appended to `supported` of every automatically adopted component.
pub const UNVERIFIED_MARKER: &str =
    " [UNVERIFIED: adopted automatically, needs install-logic check]";

/// Where a tracked component's releases come from and how its tags are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Upstream {
    /// GitHub owner.
    pub owner: &'static str,
    /// GitHub repository.
    pub repo: &'static str,
    /// Only tags starting with this are considered.
    pub tag_prefix: &'static str,
    /// Stripped from a tag to get the manifest version.
    pub version_prefix: &'static str,
    /// Stripped from the version to get the token that appears in asset names.
    pub name_prefix: &'static str,
    /// Whether prereleases count as releases.
    pub prereleases: bool,
}

/// How a component is treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// Followed upstream.
    Track(Upstream),
    /// Pinned on purpose; never proposed for change.
    Pinned,
}

const fn track(
    owner: &'static str,
    repo: &'static str,
    tag_prefix: &'static str,
    version_prefix: &'static str,
    name_prefix: &'static str,
    prereleases: bool,
) -> Rule {
    Rule::Track(Upstream {
        owner,
        repo,
        tag_prefix,
        version_prefix,
        name_prefix,
        prereleases,
    })
}

/// The built-in table of component keys and their upstream rule.
pub const TABLE: &[(&str, Rule)] = &[
    (
        "mako-renderer",
        track("eugeniosegala", "MAKO", "render-v", "render-v", "", false),
    ),
    (
        "optiscaler",
        track("optiscaler", "OptiScaler", "v", "v", "", false),
    ),
    (
        "fsr4-dll",
        track(
            "zgauthier2000",
            "fsr4-shader-performance-overrides",
            "dll-",
            "",
            "dll-",
            false,
        ),
    ),
    (
        "helixsr",
        track("lonewolf0622", "HelixSR", "v", "v", "", false),
    ),
    (
        "anr-fg",
        track("apex-compute", "ANR", "FG-", "FG-", "", true),
    ),
    ("7zip", track("ip7z", "7zip", "", "", "", false)),
    ("dxc", Rule::Pinned),
    ("dxc-2609", Rule::Pinned),
    ("python-portable", Rule::Pinned),
    ("optiscaler-nightly", Rule::Pinned),
    ("optipatcher", Rule::Pinned),
    ("fsr4-valve-deck", Rule::Pinned),
    ("helixsr-legacy", Rule::Pinned),
];

/// Outcome of comparing one component.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Pinned version is the newest upstream one.
    UpToDate,
    /// Upstream has a newer release.
    NewerAvailable,
    /// Pinned on purpose.
    Pinned,
    /// Releases could not be fetched or understood.
    Error(String),
}

impl Status {
    fn label(&self) -> String {
        match self {
            Self::UpToDate => "up-to-date".into(),
            Self::NewerAvailable => "newer-available".into(),
            Self::Pinned => "pinned".into(),
            Self::Error(reason) => format!("error({reason})"),
        }
    }
}

/// One asset of a proposed adoption, matched to a pinned asset by position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdoptedAsset {
    /// New file name (pinned name with the version substituted).
    pub name: String,
    /// New download URL.
    pub url: String,
    /// New SHA-256 from the release's published digest.
    pub sha256: String,
    /// New size in bytes.
    pub size: u64,
}

/// A manifest change that `--write` would make for one component.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adoption {
    /// New manifest version.
    pub version: String,
    /// New assets, in the order of the pinned assets.
    pub assets: Vec<AdoptedAsset>,
}

/// Result of checking one component.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Component key.
    pub key: String,
    /// Pinned version.
    pub pinned: String,
    /// Latest upstream version, when known.
    pub latest: Option<String>,
    /// Comparison outcome.
    pub status: Status,
    /// For `NewerAvailable`: the change to adopt, or why it cannot be adopted.
    pub adoption: Option<Result<Adoption, String>>,
}

/// Fetches the releases of `(owner, repo)`; the error is a short reason.
pub type ReleaseFetcher<'a> = &'a dyn Fn(&str, &str) -> Result<Vec<Release>, String>;

/// The newest release matching the component's tag rule, with its manifest version.
pub fn latest_release<'a>(
    upstream: &Upstream,
    releases: &'a [Release],
) -> Option<(&'a Release, String)> {
    let candidates: Vec<Release> = releases
        .iter()
        .filter(|r| r.tag.starts_with(upstream.tag_prefix))
        .map(|r| {
            let mut r = r.clone();
            if upstream.prereleases {
                r.prerelease = false;
            }
            r
        })
        .collect();
    let best = latest_stable(&candidates)?;
    let tag = best.tag.clone();
    let original = releases.iter().find(|r| r.tag == tag)?;
    let version = tag
        .strip_prefix(upstream.version_prefix)
        .unwrap_or(&tag)
        .to_string();
    Some((original, version))
}

/// Match every pinned asset to an asset of `release` by substituting the version in its name.
/// All assets must be present and carry a published digest.
pub fn match_assets(
    upstream: &Upstream,
    entry: &ComponentEntry,
    release: &Release,
    new_version: &str,
) -> Result<Vec<AdoptedAsset>, String> {
    let old_token = entry
        .version
        .strip_prefix(upstream.name_prefix)
        .unwrap_or(&entry.version);
    let new_token = new_version
        .strip_prefix(upstream.name_prefix)
        .unwrap_or(new_version);
    let mut out = Vec::new();
    for pinned in &entry.assets {
        let wanted = if old_token.is_empty() {
            pinned.name.clone()
        } else {
            pinned.name.replace(old_token, new_token)
        };
        let found = release
            .assets
            .iter()
            .find(|a| a.name == wanted)
            .ok_or_else(|| format!("no asset named {wanted}"))?;
        let sha256 = found
            .sha256
            .clone()
            .ok_or_else(|| format!("asset {wanted} has no published digest"))?;
        if found.size == 0 {
            return Err(format!("asset {wanted} has size 0"));
        }
        out.push(AdoptedAsset {
            name: wanted,
            url: found.url.clone(),
            sha256,
            size: found.size,
        });
    }
    Ok(out)
}

/// Check one component against its upstream releases.
pub fn check_component(
    key: &str,
    rule: Rule,
    entry: &ComponentEntry,
    fetch: ReleaseFetcher<'_>,
) -> Report {
    let mut report = Report {
        key: key.to_string(),
        pinned: entry.version.clone(),
        latest: None,
        status: Status::Pinned,
        adoption: None,
    };
    let Rule::Track(upstream) = rule else {
        return report;
    };
    let releases = match fetch(upstream.owner, upstream.repo) {
        Ok(releases) => releases,
        Err(reason) => {
            report.status = Status::Error(reason);
            return report;
        }
    };
    let Some((release, version)) = latest_release(&upstream, &releases) else {
        report.status = Status::Error("no matching release".into());
        return report;
    };
    report.latest = Some(version.clone());
    report.status = match compare_tags(&version, &entry.version) {
        Some(std::cmp::Ordering::Greater) => Status::NewerAvailable,
        Some(_) => Status::UpToDate,
        None => Status::Error(format!("cannot compare {version} with {}", entry.version)),
    };
    if report.status == Status::NewerAvailable {
        report.adoption = Some(
            match_assets(&upstream, entry, release, &version)
                .map(|assets| Adoption { version, assets }),
        );
    }
    report
}

/// Check every component of the manifest. Components missing from [`TABLE`] are reported pinned.
pub fn check_all(manifest: &Manifest, fetch: ReleaseFetcher<'_>) -> Vec<Report> {
    manifest
        .components
        .iter()
        .map(|(key, entry)| {
            let rule = TABLE
                .iter()
                .find(|(k, _)| k == key)
                .map_or(Rule::Pinned, |(_, rule)| *rule);
            check_component(key, rule, entry, fetch)
        })
        .collect()
}

/// Failure of the `upstream` command.
#[derive(Debug)]
pub enum UpstreamError {
    /// Bad command line.
    Usage(String),
    /// The manifest file could not be read or written.
    Io(PathBuf, io::Error),
    /// The manifest is invalid.
    Manifest(String),
}

impl fmt::Display for UpstreamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(message) => write!(f, "{message}"),
            Self::Io(path, source) => write!(f, "{}: {source}", path.display()),
            Self::Manifest(message) => write!(f, "invalid manifest: {message}"),
        }
    }
}

impl std::error::Error for UpstreamError {}

/// JSON that keeps object keys in file order (serde_json's own map would sort them).
#[derive(Debug, Clone)]
enum Doc {
    Object(Vec<(String, Doc)>),
    Array(Vec<Doc>),
    Leaf(Leaf),
}

impl Doc {
    fn get_mut(&mut self, key: &str) -> Option<&mut Doc> {
        match self {
            Self::Object(fields) => fields.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn set(&mut self, key: &str, value: Leaf) {
        if let Self::Object(fields) = self {
            match fields.iter_mut().find(|(k, _)| k == key) {
                Some((_, slot)) => *slot = Self::Leaf(value),
                None => fields.push((key.to_string(), Self::Leaf(value))),
            }
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Leaf(Leaf::String(s)) => Some(s),
            _ => None,
        }
    }
}

struct DocVisitor;

impl<'de> Visitor<'de> for DocVisitor {
    type Value = Doc;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "any JSON value")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Doc, A::Error> {
        let mut fields = Vec::new();
        while let Some((key, value)) = map.next_entry::<String, Doc>()? {
            fields.push((key, value));
        }
        Ok(Doc::Object(fields))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Doc, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element::<Doc>()? {
            items.push(item);
        }
        Ok(Doc::Array(items))
    }

    fn visit_bool<E: de::Error>(self, v: bool) -> Result<Doc, E> {
        Ok(Doc::Leaf(Leaf::Bool(v)))
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Doc, E> {
        Ok(Doc::Leaf(Leaf::from(v)))
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Doc, E> {
        Ok(Doc::Leaf(Leaf::from(v)))
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Doc, E> {
        Ok(Doc::Leaf(Leaf::from(v)))
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Doc, E> {
        Ok(Doc::Leaf(Leaf::String(v.to_string())))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Doc, E> {
        Ok(Doc::Leaf(Leaf::Null))
    }
}

impl<'de> Deserialize<'de> for Doc {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(DocVisitor)
    }
}

impl Serialize for Doc {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Object(fields) => {
                let mut map = serializer.serialize_map(Some(fields.len()))?;
                for (key, value) in fields {
                    map.serialize_entry(key, value)?;
                }
                map.end()
            }
            Self::Array(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(item)?;
                }
                seq.end()
            }
            Self::Leaf(value) => value.serialize(serializer),
        }
    }
}

/// Rewrite the adopted components in manifest text, keeping everything else in place.
/// Returns the new text (2-space indent, trailing newline) and the keys that were changed.
pub fn apply(text: &str, reports: &[Report]) -> Result<(String, Vec<String>), UpstreamError> {
    let bad = |m: &str| UpstreamError::Manifest(m.to_string());
    let mut root: Doc =
        serde_json::from_str(text).map_err(|e| UpstreamError::Manifest(e.to_string()))?;
    let components = root
        .get_mut("components")
        .ok_or_else(|| bad("no components object"))?;
    let mut changed = Vec::new();
    for report in reports {
        let Some(Ok(adoption)) = &report.adoption else {
            continue;
        };
        let entry = components
            .get_mut(&report.key)
            .ok_or_else(|| bad("component missing"))?;
        let Some(Doc::Array(assets)) = entry.get_mut("assets") else {
            return Err(bad("component has no assets"));
        };
        if assets.len() != adoption.assets.len() {
            return Err(bad("asset count changed"));
        }
        for (asset, new) in assets.iter_mut().zip(&adoption.assets) {
            asset.set("name", Leaf::from(new.name.clone()));
            asset.set("url", Leaf::from(new.url.clone()));
            asset.set("sha256", Leaf::from(new.sha256.clone()));
            asset.set("size", Leaf::from(new.size));
        }
        let supported = match entry.get_mut("supported").and_then(|d| d.as_str()) {
            Some(old) => format!("{old}{UNVERIFIED_MARKER}"),
            None => UNVERIFIED_MARKER.trim_start().to_string(),
        };
        entry.set("version", Leaf::from(adoption.version.clone()));
        entry.set("supported", Leaf::from(supported));
        changed.push(report.key.clone());
    }
    let mut out =
        serde_json::to_string_pretty(&root).map_err(|e| UpstreamError::Manifest(e.to_string()))?;
    out.push('\n');
    Ok((out, changed))
}

/// One line of the plain-text output.
pub fn format_line(report: &Report) -> String {
    format!(
        "{}  pinned={}  latest={}  status={}",
        report.key,
        report.pinned,
        report.latest.as_deref().unwrap_or("-"),
        report.status.label()
    )
}

#[derive(Serialize)]
struct JsonEntry<'a> {
    key: &'a str,
    pinned: &'a str,
    latest: Option<&'a str>,
    status: &'static str,
    reason: Option<&'a str>,
    adoptable: Option<bool>,
    adopt_blocker: Option<&'a str>,
}

/// The reports as a JSON array.
pub fn to_json(reports: &[Report]) -> String {
    let entries: Vec<JsonEntry<'_>> = reports
        .iter()
        .map(|r| JsonEntry {
            key: &r.key,
            pinned: &r.pinned,
            latest: r.latest.as_deref(),
            status: match r.status {
                Status::UpToDate => "up-to-date",
                Status::NewerAvailable => "newer-available",
                Status::Pinned => "pinned",
                Status::Error(_) => "error",
            },
            reason: match &r.status {
                Status::Error(reason) => Some(reason),
                _ => None,
            },
            adoptable: r.adoption.as_ref().map(Result::is_ok),
            adopt_blocker: match &r.adoption {
                Some(Err(reason)) => Some(reason),
                _ => None,
            },
        })
        .collect();
    serde_json::to_string_pretty(&entries).unwrap_or_else(|_| "[]".into())
}

/// True when at least one tracked component was checked and every one of them failed.
pub fn all_fetches_failed(reports: &[Report]) -> bool {
    let tracked: Vec<&Report> = reports
        .iter()
        .filter(|r| r.status != Status::Pinned)
        .collect();
    !tracked.is_empty() && tracked.iter().all(|r| matches!(r.status, Status::Error(_)))
}

/// Command-line options of `upstream`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// JSON output.
    pub json: bool,
    /// Rewrite the manifest.
    pub write: bool,
}

/// Parse the arguments after `upstream`.
pub fn parse_args(args: &[String]) -> Result<Options, UpstreamError> {
    let mut options = Options::default();
    let mut dry_run = false;
    for arg in args {
        match arg.as_str() {
            "--dry-run" => dry_run = true,
            "--json" => options.json = true,
            "--write" => options.write = true,
            other => {
                return Err(UpstreamError::Usage(format!(
                    "unknown option {other}; usage: upstream [--dry-run] [--json] [--write]"
                )));
            }
        }
    }
    if dry_run && options.write {
        return Err(UpstreamError::Usage(
            "--dry-run and --write exclude each other".into(),
        ));
    }
    Ok(options)
}

fn manifest_path() -> Result<PathBuf, UpstreamError> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(|root| root.join("manifest").join("manifest.json"))
        .ok_or_else(|| UpstreamError::Manifest("cannot locate the workspace root".into()))
}

fn http_get(url: &str, token: Option<&str>) -> Result<String, FetchError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .user_agent("fg-scaler-assistant-xtask")
        .build()
        .into();
    let mut request = agent
        .get(url)
        .header("Accept", "application/vnd.github+json");
    if let Some(token) = token {
        request = request.header("Authorization", &format!("Bearer {token}"));
    }
    let mut response = request
        .call()
        .map_err(|e| FetchError::Http(e.to_string()))?;
    response
        .body_mut()
        .read_to_string()
        .map_err(|e| FetchError::Http(e.to_string()))
}

/// Run `upstream` against the workspace manifest and the real GitHub API.
pub fn run(args: &[String]) -> Result<ExitCode, UpstreamError> {
    let options = parse_args(args)?;
    let path = manifest_path()?;
    let text = fs::read_to_string(&path).map_err(|e| UpstreamError::Io(path.clone(), e))?;
    let manifest = Manifest::parse(&text).map_err(|e| UpstreamError::Manifest(e.to_string()))?;

    let token = std::env::var("GITHUB_TOKEN").ok().filter(|t| !t.is_empty());
    let cache = RefCell::new(BTreeMap::<String, Result<Vec<Release>, String>>::new());
    let fetch = |owner: &str, repo: &str| -> Result<Vec<Release>, String> {
        let id = format!("{owner}/{repo}");
        if let Some(hit) = cache.borrow().get(&id) {
            return hit.clone();
        }
        let result = list_releases(owner, repo, 100, &|url| http_get(url, token.as_deref()))
            .map_err(|e| e.to_string());
        cache.borrow_mut().insert(id, result.clone());
        result
    };
    let reports = check_all(&manifest, &fetch);

    if options.json {
        println!("{}", to_json(&reports));
    } else {
        for report in &reports {
            println!("{}", format_line(report));
        }
    }

    for report in &reports {
        if let Some(Err(reason)) = &report.adoption {
            eprintln!("{}: not adoptable ({reason})", report.key);
        }
    }
    if options.write {
        let (new_text, changed) = apply(&text, &reports)?;
        if !changed.is_empty() {
            fs::write(&path, new_text).map_err(|e| UpstreamError::Io(path.clone(), e))?;
        }
        for key in &changed {
            eprintln!("{key}: manifest updated (unverified)");
        }
    }

    Ok(if all_fetches_failed(&reports) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}
