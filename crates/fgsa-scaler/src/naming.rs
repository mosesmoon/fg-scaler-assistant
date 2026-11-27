//! OptiScaler proxy-DLL name selection (pure: the caller supplies what lies beside the exe).

use std::sync::LazyLock;

use regex::Regex;

/// Every name OptiScaler can be installed under, in detection order.
pub const NAMES: [&str; 8] = [
    "dxgi.dll",
    "winmm.dll",
    "version.dll",
    "dbghelp.dll",
    "d3d12.dll",
    "wininet.dll",
    "winhttp.dll",
    "OptiScaler.asi",
];

/// Names tried, in order, when `dxgi.dll` is not usable.
pub const FALLBACKS: [&str; 5] = [
    "winmm.dll",
    "version.dll",
    "dbghelp.dll",
    "winhttp.dll",
    "wininet.dll",
];

/// Game name (as Steam shows it) to the name OptiScaler's compatibility list asks for.
pub const GAME_NAMES: [(&str, &str); 15] = [
    ("A Quiet Place: The Road Ahead", "winmm.dll"),
    ("DEAD OR ALIVE 6", "d3d12.dll"),
    ("DEAD OR ALIVE 6 Last Round", "d3d12.dll"),
    ("Dragon Age: The Veilguard", "winmm.dll"),
    ("Forspoken", "d3d12.dll"),
    (
        "Grand Theft Auto: San Andreas \u{2013} The Definitive Edition",
        "d3d12.dll",
    ),
    (
        "Grand Theft Auto: Vice City \u{2013} The Definitive Edition",
        "d3d12.dll",
    ),
    (
        "Grand Theft Auto III \u{2013} The Definitive Edition",
        "d3d12.dll",
    ),
    ("Immortals of Aveum", "d3d12.dll"),
    ("INDIKA", "d3d12.dll"),
    ("Marvel's Midnight Suns", "d3d12.dll"),
    ("Need for Speed Unbound", "d3d12.dll"),
    ("Redfall", "winmm.dll"),
    ("The Casting of Frank Stone", "winmm.dll"),
    ("WILD HEARTS", "winmm.dll"),
];

/// Why a name was chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameReason {
    /// Picked by hand for this game.
    User,
    /// An OptiScaler already sits beside the exe under this name.
    Installed,
    /// The compatibility list (built in or from the remote database) asks for it.
    Listed,
    /// Vulkan game: first free fallback.
    Vulkan,
    /// `dxgi.dll` belongs to the game or another mod, or the launch options block it.
    Taken,
    /// Nothing special: `dxgi.dll`.
    Default,
}

/// The chosen file name and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameChoice {
    /// File name to install OptiScaler as.
    pub name: String,
    /// Reason for the choice.
    pub reason: NameReason,
}

/// Plain inputs of [`choose_name`].
#[derive(Debug, Clone, Copy, Default)]
pub struct NameInputs<'a> {
    /// The game's graphics API is Vulkan.
    pub is_vulkan: bool,
    /// Names the game is known by (Steam name, store titles, ...).
    pub game_names: &'a [&'a str],
    /// The user's per-game choice.
    pub chosen: Option<&'a str>,
    /// Names the user's `WINEDLLOVERRIDES` keeps from loading natively.
    pub blocked: &'a [&'a str],
    /// Files beside the exe that are an OptiScaler build.
    pub optiscaler_beside: &'a [&'a str],
    /// Files beside the exe that are not OptiScaler (the game's own or another mod's).
    pub foreign_beside: &'a [&'a str],
    /// Name from the remote compatibility database; replaces the built-in table entry.
    pub db_name: Option<&'a str>,
}

/// The names the UI offers for manual selection.
pub fn selectable_names() -> &'static [&'static str] {
    &NAMES
}

/// The canonical spelling of a selectable name (case-insensitive), if it is one.
pub fn canonical_name(name: &str) -> Option<&'static str> {
    NAMES.iter().copied().find(|n| n.eq_ignore_ascii_case(name))
}

/// Whether this name needs no `WINEDLLOVERRIDES` launch option.
pub fn needs_launch_option(name: &str) -> bool {
    crate::dlloverride::needs_override(name)
}

static EDITION_WORDS: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"\b(the|definitive edition|edition)\b").ok());

fn key(name: &str) -> String {
    let text: String = name
        .chars()
        .filter(|c| !matches!(c, '\u{2122}' | '\u{00ae}' | '\u{00a9}'))
        .collect();
    let text = text.to_lowercase().replace('&', "and");
    let text = match EDITION_WORDS.as_ref() {
        Some(re) => re.replace_all(&text, " ").into_owned(),
        None => text,
    };
    text.chars()
        .filter(|c| c.is_ascii_digit() || c.is_ascii_lowercase())
        .collect()
}

/// The built-in compatibility-list name for any of these game names.
pub fn listed_name(game_names: &[&str]) -> Option<&'static str> {
    let table: Vec<(String, &'static str)> = GAME_NAMES.iter().map(|(g, d)| (key(g), *d)).collect();
    game_names
        .iter()
        .find_map(|n| table.iter().find(|(k, _)| *k == key(n)).map(|(_, d)| *d))
}

fn contains(list: &[&str], name: &str) -> bool {
    list.iter().any(|n| n.eq_ignore_ascii_case(name))
}

fn is_free(inputs: &NameInputs<'_>, name: &str) -> bool {
    !contains(inputs.blocked, name) && !contains(inputs.foreign_beside, name)
}

fn first_free(inputs: &NameInputs<'_>) -> &'static str {
    FALLBACKS
        .iter()
        .copied()
        .find(|n| is_free(inputs, n))
        .unwrap_or(FALLBACKS[0])
}

/// Chooses the proxy-DLL name for OptiScaler in this game.
pub fn choose_name(inputs: &NameInputs<'_>) -> NameChoice {
    let pick = |name: &str, reason| NameChoice {
        name: name.to_owned(),
        reason,
    };
    if let Some(name) = inputs.chosen.and_then(canonical_name) {
        return pick(name, NameReason::User);
    }
    let installed = NAMES
        .iter()
        .copied()
        .find(|n| contains(inputs.optiscaler_beside, n));
    if let Some(name) = installed
        && !contains(inputs.blocked, name)
    {
        return pick(name, NameReason::Installed);
    }
    let listed = inputs
        .db_name
        .and_then(canonical_name)
        .or_else(|| listed_name(inputs.game_names));
    if let Some(name) = listed
        && is_free(inputs, name)
    {
        return pick(name, NameReason::Listed);
    }
    if inputs.is_vulkan {
        return pick(first_free(inputs), NameReason::Vulkan);
    }
    if !is_free(inputs, "dxgi.dll") {
        return pick(first_free(inputs), NameReason::Taken);
    }
    pick("dxgi.dll", NameReason::Default)
}
