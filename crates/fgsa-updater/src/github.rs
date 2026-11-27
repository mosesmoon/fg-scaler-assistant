//! GitHub release listing and version comparison.

use std::cmp::Ordering;

use serde::Deserialize;

use crate::fetch::FetchError;

/// Errors from listing releases.
#[derive(Debug, thiserror::Error)]
pub enum GithubError {
    /// Fetching failed.
    #[error(transparent)]
    Fetch(#[from] FetchError),
    /// The response was not the expected JSON.
    #[error("invalid release JSON: {0}")]
    Parse(#[from] serde_json::Error),
}

/// A release asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    /// File name.
    pub name: String,
    /// Browser download URL.
    pub url: String,
    /// Size in bytes.
    pub size: u64,
    /// Lower-case hex SHA-256 from the asset `digest`, when present.
    pub sha256: Option<String>,
}

/// A GitHub release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// Tag name.
    pub tag: String,
    /// Release title.
    pub name: String,
    /// Draft flag.
    pub draft: bool,
    /// Prerelease flag.
    pub prerelease: bool,
    /// Publication timestamp (RFC 3339), if published.
    pub published_at: Option<String>,
    /// Attached assets.
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Deserialize)]
struct RawAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<RawAsset>,
}

fn parse_digest(digest: Option<String>) -> Option<String> {
    let digest = digest?;
    let hex = digest.strip_prefix("sha256:")?.to_ascii_lowercase();
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hex)
}

/// Parse the releases API JSON (drafts and prereleases are kept, flagged).
pub fn parse_releases(json: &str) -> Result<Vec<Release>, GithubError> {
    let raw: Vec<RawRelease> = serde_json::from_str(json)?;
    Ok(raw
        .into_iter()
        .map(|r| Release {
            tag: r.tag_name,
            name: r.name.unwrap_or_default(),
            draft: r.draft,
            prerelease: r.prerelease,
            published_at: r.published_at,
            assets: r
                .assets
                .into_iter()
                .map(|a| ReleaseAsset {
                    name: a.name,
                    url: a.browser_download_url,
                    size: a.size,
                    sha256: parse_digest(a.digest),
                })
                .collect(),
        })
        .collect())
}

/// List releases of `owner/repo` through `fetcher` (URL in, body text out).
pub fn list_releases(
    owner: &str,
    repo: &str,
    per_page: u32,
    fetcher: &dyn Fn(&str) -> Result<String, FetchError>,
) -> Result<Vec<Release>, GithubError> {
    let url = format!("https://api.github.com/repos/{owner}/{repo}/releases?per_page={per_page}");
    parse_releases(&fetcher(&url)?)
}

/// The newest non-draft, non-prerelease release: highest parsable tag version,
/// with API order (newest first) breaking ties and covering unparsable tags.
pub fn latest_stable(releases: &[Release]) -> Option<&Release> {
    let mut best: Option<&Release> = None;
    for release in releases.iter().filter(|r| !r.draft && !r.prerelease) {
        best = match best {
            Some(current) => match (parse_version(&release.tag), parse_version(&current.tag)) {
                (Some(new), Some(old)) if new > old => Some(release),
                _ => Some(current),
            },
            None => Some(release),
        };
    }
    best
}

/// A version parsed from a tag such as `v3.3.0`, `render-v5.0.0` or `dll-2026-11-05`.
#[derive(Debug, Clone)]
pub struct Version {
    /// Numeric components.
    pub numbers: Vec<u64>,
    /// Non-numeric suffix (e.g. `rc1`) marking a prerelease.
    pub pre: Option<String>,
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let len = self.numbers.len().max(other.numbers.len());
        for i in 0..len {
            let a = self.numbers.get(i).copied().unwrap_or(0);
            let b = other.numbers.get(i).copied().unwrap_or(0);
            match a.cmp(&b) {
                Ordering::Equal => {}
                unequal => return unequal,
            }
        }
        match (&self.pre, &other.pre) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Version {}

/// Parse the first number sequence of a tag; `None` when it has no digits.
pub fn parse_version(tag: &str) -> Option<Version> {
    let start = tag.find(|c: char| c.is_ascii_digit())?;
    let mut numbers = Vec::new();
    let mut pre = None;
    for part in tag[start..].split(['.', '-', '_']) {
        if pre.is_some() {
            break;
        }
        if let Ok(n) = part.parse::<u64>() {
            numbers.push(n);
        } else {
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            if let Ok(n) = digits.parse::<u64>() {
                numbers.push(n);
            }
            pre = Some(part[digits.len()..].to_string());
        }
    }
    Some(Version { numbers, pre })
}

/// Compare two tags by version; `None` when either has no version.
pub fn compare_tags(a: &str, b: &str) -> Option<Ordering> {
    Some(parse_version(a)?.cmp(&parse_version(b)?))
}
