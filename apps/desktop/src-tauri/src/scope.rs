//! The asset-protocol scope for cover images.
//!
//! Covers are local files of Steam's library cache. The webview reads them through Tauri's
//! `asset:` protocol, whose static scope in `tauri.conf.json` is empty: a folder is added only
//! when the backend has reported a cover inside it (in the result of `games.list` or
//! `games.get`), before that result reaches the page, so the first request never races the
//! scope. Only folders are allowed, never a single path above the user's home or `/`.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

/// The folder of Steam's library cache that holds every cover (`.../appcache/librarycache`).
const STEAM_CACHE: &str = "librarycache";

/// The covers named in a `games.list` result (an array) or a `games.get` result (one object).
pub fn covers_in(result: &Value) -> Vec<PathBuf> {
    let cover = |game: &Value| {
        game.get("cover")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    match result {
        Value::Array(games) => games.iter().filter_map(cover).collect(),
        Value::Object(_) => cover(result).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// The folder to allow for a cover: Steam's `librarycache` when the file is inside it, else the
/// file's own folder. Folders too shallow to be a cover cache (`/`, `/home`, the home itself)
/// are refused.
pub fn scope_dir(cover: &Path) -> Option<PathBuf> {
    let parent = cover.parent()?;
    let mut dir = PathBuf::new();
    let mut found = None;
    for component in parent.components() {
        dir.push(component);
        if matches!(component, Component::Normal(name) if name == STEAM_CACHE) {
            found = Some(dir.clone());
            break;
        }
    }
    let dir = found.unwrap_or_else(|| parent.to_path_buf());
    // `/`, `/home` and `/home/<user>` have at most three components (root, home, user).
    let depth = dir
        .components()
        .filter(|component| matches!(component, Component::Normal(_)))
        .count();
    (depth >= 3 && dir.components().all(|c| !matches!(c, Component::ParentDir))).then_some(dir)
}

/// The folders to allow for the covers of a result.
pub fn scope_dirs(result: &Value) -> BTreeSet<PathBuf> {
    covers_in(result)
        .iter()
        .filter_map(|cover| scope_dir(cover))
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn steam_covers_share_the_library_cache_folder() {
        let a =
            Path::new("/home/u/.local/share/Steam/appcache/librarycache/1245620/library_hero.jpg");
        let b =
            Path::new("/home/u/.local/share/Steam/appcache/librarycache/730_library_600x900.jpg");
        let expected = PathBuf::from("/home/u/.local/share/Steam/appcache/librarycache");
        assert_eq!(scope_dir(a), Some(expected.clone()));
        assert_eq!(scope_dir(b), Some(expected));
    }

    #[test]
    fn other_covers_allow_only_their_own_folder() {
        let cover = Path::new("/home/u/.local/share/lutris/coverart/game.jpg");
        assert_eq!(
            scope_dir(cover),
            Some(PathBuf::from("/home/u/.local/share/lutris/coverart"))
        );
    }

    #[test]
    fn shallow_or_relative_folders_are_refused() {
        assert_eq!(scope_dir(Path::new("/cover.jpg")), None);
        assert_eq!(scope_dir(Path::new("/home/cover.jpg")), None);
        assert_eq!(scope_dir(Path::new("/home/u/cover.jpg")), None);
        assert_eq!(scope_dir(Path::new("/a/../b/c/cover.jpg")), None);
    }

    #[test]
    fn reads_covers_from_a_list_and_from_one_game() {
        let list = json!([
            { "id": "steam:1", "cover": "/home/u/.steam/appcache/librarycache/1/c.jpg" },
            { "id": "steam:2", "cover": null },
            { "id": "steam:3", "cover": "relative/c.jpg" },
            { "id": "steam:4" }
        ]);
        assert_eq!(covers_in(&list).len(), 1);
        let one =
            json!({ "id": "steam:1", "cover": "/home/u/.steam/appcache/librarycache/1/c.jpg" });
        assert_eq!(covers_in(&one).len(), 1);
        assert!(covers_in(&json!(null)).is_empty());
        assert!(covers_in(&json!("x")).is_empty());
    }

    #[test]
    fn scope_dirs_deduplicates() {
        let list = json!([
            { "cover": "/home/u/.steam/appcache/librarycache/1/c.jpg" },
            { "cover": "/home/u/.steam/appcache/librarycache/2/c.jpg" },
            { "cover": "/home/u/.steam/appcache/librarycache/3_hero.jpg" }
        ]);
        assert_eq!(scope_dirs(&list).len(), 1);
    }
}
