//! The decision of when the game-start overlay appears, and what it says.
//!
//! [`OverlayMachine`] is a pure state machine: it is given the running games (with what MAKO and
//! the upscaler layer report for each) every time the runtime event arrives, and answers with the
//! payloads to show. Nothing in this module touches a window, the backend or the clock (the
//! caller passes `now`), so every rule is tested.
//!
//! Rules, per game session (a session starts when a configured game is first seen running and
//! ends when it has been gone for [`EXIT_GRACE`]):
//!
//! * the overlay is shown **once**, the first time frame generation (MAKO) or the upscaler is
//!   seen loaded, with one line per configured concept (loaded, or waiting with the next step);
//! * when nothing has loaded after [`WARNING_AFTER`] (90 s) it is shown once as the warning
//!   variant, every line "not loaded";
//! * when the overlay setting is off the session is consumed silently (turning the setting on
//!   later does not pop up a card for a game that has been running for an hour).
//!
//! The payload is typed and key-based like everything the backend sends: the overlay page turns
//! `kind` and `params` into words.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Map, Value, json};

/// A configured game with nothing loaded after this long gets the warning variant.
pub const WARNING_AFTER: Duration = Duration::from_secs(90);
/// A game missing from the runtime for this long has exited (its next start is a new session).
pub const EXIT_GRACE: Duration = Duration::from_secs(10);
/// How long the normal card stays.
pub const SHOW_SECONDS: u32 = 10;
/// How long the warning card stays.
pub const WARNING_SECONDS: u32 = 15;

/// Width of the overlay window in logical pixels (the 340 px card plus room for its shadow).
pub const WINDOW_WIDTH: f64 = 372.0;
/// Distance of the window from the right edge of the monitor, logical pixels.
pub const MARGIN_RIGHT: f64 = 24.0;
/// Distance from the bottom edge (leaves room for a taskbar).
pub const MARGIN_BOTTOM: f64 = 56.0;

/// The two concepts the app keeps apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Concept {
    /// Frame generation (MAKO).
    Fg,
    /// Upscaling.
    Sr,
}

/// What a concept is doing in the running game; the names match `LiveResult` of `@fgsa/ui`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LineResult {
    /// Loaded.
    Loaded,
    /// Configured, not loaded yet (the game has to select it).
    Waiting,
    /// Not loaded.
    NotLoaded,
}

/// The sentence of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    /// MAKO is running (`params`: `mode`, `multiplier`, `target_fps`, `max_multiplier`).
    MakoLoaded,
    /// MAKO is loaded but has written no state yet.
    MakoWaiting,
    /// MAKO did not load.
    MakoNotLoaded,
    /// The upscaler is loaded (`params.upscaler`: the backend's label).
    UpscalerLoaded,
    /// The upscaler waits for the game's settings (`params.upscaler`, `params.select`).
    UpscalerWaiting,
    /// The upscaler did not load (`params.upscaler` when known).
    UpscalerNotLoaded,
}

impl LineKind {
    fn of(concept: Concept, result: LineResult) -> Self {
        match (concept, result) {
            (Concept::Fg, LineResult::Loaded) => Self::MakoLoaded,
            (Concept::Fg, LineResult::Waiting) => Self::MakoWaiting,
            (Concept::Fg, LineResult::NotLoaded) => Self::MakoNotLoaded,
            (Concept::Sr, LineResult::Loaded) => Self::UpscalerLoaded,
            (Concept::Sr, LineResult::Waiting) => Self::UpscalerWaiting,
            (Concept::Sr, LineResult::NotLoaded) => Self::UpscalerNotLoaded,
        }
    }
}

/// Normal card or the 90-second warning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    /// The card of a game that loaded.
    Normal,
    /// Red frame: nothing loaded after 90 s.
    Warning,
}

/// One row of the card.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OverlayLine {
    /// Which concept the row is about.
    pub concept: Concept,
    /// Loaded, waiting or not loaded.
    pub result: LineResult,
    /// Which sentence to show.
    pub kind: LineKind,
    /// Values for the sentence.
    pub params: Map<String, Value>,
}

/// What the overlay window shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OverlayPayload {
    /// The game's id.
    pub game: String,
    /// The game's name in the UI language.
    pub title: String,
    /// Normal or warning.
    pub tone: Tone,
    /// One row per configured concept (frame generation first).
    pub lines: Vec<OverlayLine>,
    /// How long the card stays, in seconds.
    pub seconds: u32,
}

/// What one concept reports for a running game.
#[derive(Debug, Clone, PartialEq)]
pub struct ConceptState {
    /// Loaded, waiting or not loaded.
    pub result: LineResult,
    /// Values for the sentence.
    pub params: Map<String, Value>,
}

/// A running game and its configured concepts (`None` = the concept is not set up for it).
#[derive(Debug, Clone, PartialEq)]
pub struct GameState {
    /// Game id.
    pub id: String,
    /// Title for the card.
    pub title: String,
    /// Frame generation, when MAKO is set up for the game.
    pub fg: Option<ConceptState>,
    /// Upscaling, when an upscaler is installed for the game.
    pub sr: Option<ConceptState>,
}

impl GameState {
    fn concepts(&self) -> impl Iterator<Item = (Concept, &ConceptState)> {
        self.fg
            .iter()
            .map(|state| (Concept::Fg, state))
            .chain(self.sr.iter().map(|state| (Concept::Sr, state)))
    }

    fn any_loaded(&self) -> bool {
        self.concepts()
            .any(|(_, state)| state.result == LineResult::Loaded)
    }

    /// The card for this state. In the warning variant everything that is not loaded reads as
    /// "not loaded" (the time for waiting is over).
    pub fn payload(&self, tone: Tone) -> OverlayPayload {
        let lines = self
            .concepts()
            .map(|(concept, state)| {
                let result = match (tone, state.result) {
                    (Tone::Warning, LineResult::Waiting) => LineResult::NotLoaded,
                    (_, result) => result,
                };
                OverlayLine {
                    concept,
                    result,
                    kind: LineKind::of(concept, result),
                    params: state.params.clone(),
                }
            })
            .collect();
        OverlayPayload {
            game: self.id.clone(),
            title: self.title.clone(),
            tone,
            lines,
            seconds: match tone {
                Tone::Normal => SHOW_SECONDS,
                Tone::Warning => WARNING_SECONDS,
            },
        }
    }
}

#[derive(Debug)]
struct Session {
    first_seen: Instant,
    last_seen: Instant,
    shown: bool,
}

/// The state machine: one [`Session`] per running configured game.
#[derive(Debug, Default)]
pub struct OverlayMachine {
    sessions: HashMap<String, Session>,
}

impl OverlayMachine {
    /// A machine with no sessions.
    pub fn new() -> Self {
        Self::default()
    }

    /// True while `game` has a session (the caller can skip looking it up again).
    pub fn has_session(&self, game: &str) -> bool {
        self.sessions.contains_key(game)
    }

    /// Feeds the running games at `now`; returns the cards to show now. `enabled` is the
    /// overlay setting.
    pub fn step(
        &mut self,
        now: Instant,
        enabled: bool,
        games: &[GameState],
    ) -> Vec<OverlayPayload> {
        let present: HashSet<&str> = games.iter().map(|game| game.id.as_str()).collect();
        self.sessions.retain(|id, session| {
            present.contains(id.as_str())
                || now.saturating_duration_since(session.last_seen) < EXIT_GRACE
        });
        let mut shown = Vec::new();
        for game in games {
            let session = self.sessions.entry(game.id.clone()).or_insert(Session {
                first_seen: now,
                last_seen: now,
                shown: false,
            });
            session.last_seen = now;
            if session.shown {
                continue;
            }
            let tone = if game.any_loaded() {
                Tone::Normal
            } else if now.saturating_duration_since(session.first_seen) >= WARNING_AFTER {
                Tone::Warning
            } else {
                continue;
            };
            session.shown = true;
            if enabled {
                shown.push(game.payload(tone));
            }
        }
        shown
    }
}

// ---- reading the backend's JSON ------------------------------------------------------------------

/// What the overlay needs to know about a game besides its runtime state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameInfo {
    /// The title to show.
    pub title: String,
    /// MAKO is set up for the game.
    pub fg_configured: bool,
    /// An upscaler is installed for the game.
    pub sr_configured: bool,
}

/// Reads a `GameDto` (the result of `games.get`).
pub fn game_info(dto: &Value, id: &str) -> GameInfo {
    let text = |key: &str| {
        dto.get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
    };
    let kind = |slot: &str| {
        dto.get(slot)
            .and_then(|value| value.get("kind"))
            .and_then(Value::as_str)
    };
    GameInfo {
        title: text("display_title")
            .or_else(|| text("title"))
            .unwrap_or(id)
            .to_owned(),
        fg_configured: kind("frame_generation") == Some("mako"),
        sr_configured: matches!(
            kind("upscaling"),
            Some("opti_scaler" | "helix_sr" | "anr_fg")
        ),
    }
}

fn copy(map: &mut Map<String, Value>, from: &Value, key: &str) {
    if let Some(value) = from.get(key) {
        map.insert(key.to_owned(), value.clone());
    }
}

/// MAKO's state of a running game, from the `summary` of a `MakoRuntimeView`.
pub fn mako_state(summary: &Value) -> ConceptState {
    let mut params = Map::new();
    let result = match summary.get("state").and_then(Value::as_str) {
        Some("live") => {
            if summary.get("phase").and_then(Value::as_str) == Some("failed") {
                LineResult::NotLoaded
            } else {
                let generation = summary.get("frame_generation");
                let active = generation
                    .and_then(|value| value.get("state"))
                    .and_then(Value::as_str)
                    == Some("active");
                match generation.and_then(|value| value.get("mode")) {
                    Some(mode) if active => {
                        copy(&mut params, mode, "mode");
                        copy(&mut params, mode, "multiplier");
                        copy(&mut params, mode, "target_fps");
                        copy(&mut params, mode, "max_multiplier");
                    }
                    _ => {
                        params.insert("mode".to_owned(), json!("inactive"));
                    }
                }
                LineResult::Loaded
            }
        }
        Some("not_loaded") => LineResult::NotLoaded,
        _ => LineResult::Waiting,
    };
    ConceptState { result, params }
}

/// The upscaler's state of a running game, from the `status` of a `ScalerRuntimeView`.
pub fn scaler_state(status: &Value) -> ConceptState {
    let headline = status.get("headline");
    let kind = headline
        .and_then(|value| value.get("kind"))
        .and_then(Value::as_str);
    let mut params = Map::new();
    if let Some(headline) = headline {
        copy(&mut params, headline, "upscaler");
        copy(&mut params, headline, "select");
    }
    let result = match kind {
        Some("loaded") => LineResult::Loaded,
        Some("not_loaded_yet" | "installed") => LineResult::Waiting,
        _ => LineResult::NotLoaded,
    };
    ConceptState { result, params }
}

/// The state of a running game for the machine; `None` when neither concept is set up (there
/// is nothing to report about it). A concept that is set up but missing from the runtime lists
/// reads as waiting.
pub fn game_state(
    id: &str,
    info: &GameInfo,
    mako_summary: Option<&Value>,
    scaler_status: Option<&Value>,
) -> Option<GameState> {
    let waiting = || ConceptState {
        result: LineResult::Waiting,
        params: Map::new(),
    };
    let fg = info
        .fg_configured
        .then(|| mako_summary.map_or_else(waiting, mako_state));
    let sr = info
        .sr_configured
        .then(|| scaler_status.map_or_else(waiting, scaler_state));
    if fg.is_none() && sr.is_none() {
        return None;
    }
    Some(GameState {
        id: id.to_owned(),
        title: info.title.clone(),
        fg,
        sr,
    })
}

/// A card for the settings page's "show a test": MAKO loaded, the upscaler waiting.
pub fn sample_payload() -> OverlayPayload {
    let mut mako = Map::new();
    mako.insert("mode".to_owned(), json!("adaptive"));
    mako.insert("target_fps".to_owned(), json!(120));
    mako.insert("max_multiplier".to_owned(), json!(3));
    let mut scaler = Map::new();
    scaler.insert(
        "upscaler".to_owned(),
        json!({ "kind": "fsr", "choice": { "Fsr4": "lite_lossy" } }),
    );
    scaler.insert("select".to_owned(), json!("dlss_fsr_or_xess"));
    GameState {
        id: "sample".to_owned(),
        title: "Sample Game".to_owned(),
        fg: Some(ConceptState {
            result: LineResult::Loaded,
            params: mako,
        }),
        sr: Some(ConceptState {
            result: LineResult::Waiting,
            params: scaler,
        }),
    }
    .payload(Tone::Normal)
}

// ---- geometry ------------------------------------------------------------------------------------

/// A monitor's rectangle in physical pixels, with its scale factor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorRect {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Device pixels per logical pixel.
    pub scale: f64,
}

/// The window height for a card that measures `content` logical pixels (shadow room added),
/// kept within sane bounds.
pub fn window_height(content: f64) -> f64 {
    if !content.is_finite() {
        return 160.0;
    }
    (content + 32.0).clamp(96.0, 520.0)
}

/// The top-left corner (physical pixels) of a `width` x `height` (logical) window in the bottom
/// right corner of `monitor`.
pub fn bottom_right(monitor: MonitorRect, width: f64, height: f64) -> (i32, i32) {
    let scale = if monitor.scale.is_finite() && monitor.scale > 0.0 {
        monitor.scale
    } else {
        1.0
    };
    let right = f64::from(monitor.x) + f64::from(monitor.width);
    let bottom = f64::from(monitor.y) + f64::from(monitor.height);
    let x = right - (width + MARGIN_RIGHT) * scale;
    let y = bottom - (height + MARGIN_BOTTOM) * scale;
    // Rounded to whole pixels; the cast cannot overflow for any real monitor.
    (
        x.max(f64::from(monitor.x)).round() as i32,
        y.max(f64::from(monitor.y)).round() as i32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, seconds: u64) -> Instant {
        start + Duration::from_secs(seconds)
    }

    fn concept(result: LineResult) -> Option<ConceptState> {
        Some(ConceptState {
            result,
            params: Map::new(),
        })
    }

    fn game(id: &str, fg: Option<LineResult>, sr: Option<LineResult>) -> GameState {
        GameState {
            id: id.to_owned(),
            title: format!("Title {id}"),
            fg: fg.and_then(concept),
            sr: sr.and_then(concept),
        }
    }

    #[test]
    fn shows_once_when_something_is_first_seen_loaded() {
        let t0 = Instant::now();
        let mut machine = OverlayMachine::new();
        let waiting = game(
            "steam:1",
            Some(LineResult::Waiting),
            Some(LineResult::Waiting),
        );
        assert!(
            machine
                .step(t0, true, std::slice::from_ref(&waiting))
                .is_empty()
        );
        assert!(machine.step(at(t0, 3), true, &[waiting]).is_empty());
        let loaded = game(
            "steam:1",
            Some(LineResult::Loaded),
            Some(LineResult::Waiting),
        );
        let shown = machine.step(at(t0, 6), true, std::slice::from_ref(&loaded));
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].tone, Tone::Normal);
        assert_eq!(shown[0].seconds, SHOW_SECONDS);
        assert_eq!(shown[0].title, "Title steam:1");
        let kinds: Vec<LineKind> = shown[0].lines.iter().map(|line| line.kind).collect();
        assert_eq!(kinds, [LineKind::MakoLoaded, LineKind::UpscalerWaiting]);
        // never again in this session, even at 90 s and with everything loaded
        assert!(
            machine
                .step(at(t0, 9), true, std::slice::from_ref(&loaded))
                .is_empty()
        );
        assert!(machine.step(at(t0, 100), true, &[loaded]).is_empty());
    }

    #[test]
    fn a_game_with_one_concept_gets_one_line() {
        let t0 = Instant::now();
        let mut machine = OverlayMachine::new();
        let only_sr = game("g", None, Some(LineResult::Loaded));
        let shown = machine.step(t0, true, &[only_sr]);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].lines.len(), 1);
        assert_eq!(shown[0].lines[0].concept, Concept::Sr);
        assert_eq!(shown[0].lines[0].kind, LineKind::UpscalerLoaded);
    }

    #[test]
    fn warns_once_after_ninety_seconds_with_nothing_loaded() {
        let t0 = Instant::now();
        let mut machine = OverlayMachine::new();
        let stuck = game("g", Some(LineResult::NotLoaded), Some(LineResult::Waiting));
        assert!(
            machine
                .step(t0, true, std::slice::from_ref(&stuck))
                .is_empty()
        );
        assert!(
            machine
                .step(at(t0, 89), true, std::slice::from_ref(&stuck))
                .is_empty()
        );
        let shown = machine.step(at(t0, 90), true, std::slice::from_ref(&stuck));
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].tone, Tone::Warning);
        assert_eq!(shown[0].seconds, WARNING_SECONDS);
        // waiting reads as not loaded once the time is up
        assert!(
            shown[0]
                .lines
                .iter()
                .all(|line| line.result == LineResult::NotLoaded)
        );
        assert_eq!(shown[0].lines[1].kind, LineKind::UpscalerNotLoaded);
        assert!(machine.step(at(t0, 120), true, &[stuck]).is_empty());
    }

    #[test]
    fn something_loading_after_the_warning_does_not_show_a_second_card() {
        let t0 = Instant::now();
        let mut machine = OverlayMachine::new();
        let stuck = game("g", Some(LineResult::NotLoaded), None);
        assert_eq!(machine.step(at(t0, 95), true, &[stuck]).len(), 0);
        // first seen at 95: the 90 s count starts there
        let stuck = game("g", Some(LineResult::NotLoaded), None);
        assert_eq!(machine.step(at(t0, 185), true, &[stuck]).len(), 1);
        let loaded = game("g", Some(LineResult::Loaded), None);
        assert!(machine.step(at(t0, 190), true, &[loaded]).is_empty());
    }

    #[test]
    fn the_setting_off_consumes_the_session_silently() {
        let t0 = Instant::now();
        let mut machine = OverlayMachine::new();
        let loaded = game("g", Some(LineResult::Loaded), None);
        assert!(
            machine
                .step(t0, false, std::slice::from_ref(&loaded))
                .is_empty()
        );
        // turned on later in the same session: still nothing
        assert!(
            machine
                .step(at(t0, 3), true, std::slice::from_ref(&loaded))
                .is_empty()
        );
        // and off also swallows the warning
        let stuck = game("h", Some(LineResult::NotLoaded), None);
        assert!(
            machine
                .step(at(t0, 3), false, std::slice::from_ref(&stuck))
                .is_empty()
        );
        assert!(
            machine
                .step(at(t0, 100), false, std::slice::from_ref(&stuck))
                .is_empty()
        );
        assert!(machine.step(at(t0, 103), true, &[stuck]).is_empty());
    }

    #[test]
    fn exit_ends_the_session_and_the_next_start_shows_again() {
        let t0 = Instant::now();
        let mut machine = OverlayMachine::new();
        let loaded = game("g", Some(LineResult::Loaded), None);
        assert_eq!(
            machine.step(t0, true, std::slice::from_ref(&loaded)).len(),
            1
        );
        assert!(machine.has_session("g"));
        // a short gap (one missed poll) is the same session
        assert!(machine.step(at(t0, 3), true, &[]).is_empty());
        assert!(
            machine
                .step(at(t0, 6), true, std::slice::from_ref(&loaded))
                .is_empty()
        );
        // gone for the grace period: the session ends
        assert!(machine.step(at(t0, 8), true, &[]).is_empty());
        assert!(
            machine
                .step(at(t0, 8 + EXIT_GRACE.as_secs()), true, &[])
                .is_empty()
        );
        assert!(!machine.has_session("g"));
        // started again: shown again
        let again = machine.step(at(t0, 40), true, &[loaded]);
        assert_eq!(again.len(), 1);
    }

    #[test]
    fn games_are_independent() {
        let t0 = Instant::now();
        let mut machine = OverlayMachine::new();
        let a = game("a", Some(LineResult::Loaded), None);
        let b = game("b", Some(LineResult::Waiting), None);
        let shown = machine.step(t0, true, &[a.clone(), b.clone()]);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].game, "a");
        let b_loaded = game("b", Some(LineResult::Loaded), None);
        let shown = machine.step(at(t0, 3), true, &[a, b_loaded]);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].game, "b");
    }

    #[test]
    fn payload_serialises_to_the_shape_the_overlay_page_reads() {
        let payload = sample_payload();
        let value = serde_json::to_value(&payload).unwrap_or(Value::Null);
        assert_eq!(value["game"], "sample");
        assert_eq!(value["title"], "Sample Game");
        assert_eq!(value["tone"], "normal");
        assert_eq!(value["seconds"], 10);
        assert_eq!(value["lines"][0]["concept"], "fg");
        assert_eq!(value["lines"][0]["result"], "loaded");
        assert_eq!(value["lines"][0]["kind"], "mako_loaded");
        assert_eq!(value["lines"][0]["params"]["mode"], "adaptive");
        assert_eq!(value["lines"][0]["params"]["target_fps"], 120);
        assert_eq!(value["lines"][1]["result"], "waiting");
        assert_eq!(value["lines"][1]["kind"], "upscaler_waiting");
        assert_eq!(value["lines"][1]["params"]["select"], "dlss_fsr_or_xess");
        let sr = value["lines"][1]["concept"].clone();
        assert_eq!(sr, "sr");
        let not_loaded = serde_json::to_value(LineResult::NotLoaded).unwrap_or(Value::Null);
        assert_eq!(not_loaded, "notLoaded");
    }

    #[test]
    fn reads_a_game_dto() {
        let dto = json!({
            "title": "Original",
            "display_title": "本地化",
            "frame_generation": { "kind": "mako", "profile": "p", "summary": {} },
            "upscaling": { "kind": "opti_scaler", "proxy_dll": "winmm.dll" }
        });
        let info = game_info(&dto, "steam:1");
        assert_eq!(info.title, "本地化");
        assert!(info.fg_configured && info.sr_configured);

        let off = json!({ "title": "T", "frame_generation": { "kind": "off" }, "upscaling": { "kind": "foreign" } });
        let info = game_info(&off, "steam:2");
        assert_eq!(info.title, "T");
        assert!(!info.fg_configured && !info.sr_configured);

        let empty = game_info(&json!({}), "steam:3");
        assert_eq!(empty.title, "steam:3");
    }

    #[test]
    fn reads_mako_summaries() {
        let live = json!({
            "state": "live", "phase": "active", "profile": "p",
            "frame_generation": { "state": "active", "mode": { "mode": "fixed", "multiplier": 3 } }
        });
        let state = mako_state(&live);
        assert_eq!(state.result, LineResult::Loaded);
        assert_eq!(state.params["mode"], "fixed");
        assert_eq!(state.params["multiplier"], 3);

        let scaling_only = json!({
            "state": "live", "phase": "active",
            "frame_generation": { "state": "inactive", "reason": "disabled" }
        });
        let state = mako_state(&scaling_only);
        assert_eq!(state.result, LineResult::Loaded);
        assert_eq!(state.params["mode"], "inactive");

        let failed = json!({ "state": "live", "phase": "failed" });
        assert_eq!(mako_state(&failed).result, LineResult::NotLoaded);
        assert_eq!(
            mako_state(&json!({ "state": "not_loaded" })).result,
            LineResult::NotLoaded
        );
        assert_eq!(
            mako_state(&json!({ "state": "waiting_for_state" })).result,
            LineResult::Waiting
        );
    }

    #[test]
    fn reads_upscaler_statuses() {
        let upscaler = json!({ "kind": "fsr", "choice": "Fsr3" });
        let loaded = json!({ "headline": { "kind": "loaded", "upscaler": upscaler } });
        let state = scaler_state(&loaded);
        assert_eq!(state.result, LineResult::Loaded);
        assert_eq!(state.params["upscaler"]["choice"], "Fsr3");

        let waiting = json!({ "headline": { "kind": "not_loaded_yet", "upscaler": upscaler, "select": "dlss" } });
        let state = scaler_state(&waiting);
        assert_eq!(state.result, LineResult::Waiting);
        assert_eq!(state.params["select"], "dlss");

        let without = json!({ "headline": { "kind": "running_without" } });
        assert_eq!(scaler_state(&without).result, LineResult::NotLoaded);
    }

    #[test]
    fn game_state_skips_games_without_a_configured_concept() {
        let info = GameInfo {
            title: "T".to_owned(),
            fg_configured: false,
            sr_configured: false,
        };
        assert!(game_state("g", &info, Some(&json!({ "state": "live" })), None).is_none());

        let info = GameInfo {
            title: "T".to_owned(),
            fg_configured: true,
            sr_configured: true,
        };
        let state = game_state("g", &info, None, None);
        let state = state.unwrap_or_else(|| game("none", None, None));
        assert_eq!(state.fg.map(|s| s.result), Some(LineResult::Waiting));
        assert_eq!(state.sr.map(|s| s.result), Some(LineResult::Waiting));
    }

    #[test]
    fn places_the_window_in_the_bottom_right_corner() {
        let monitor = MonitorRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            scale: 1.0,
        };
        let (x, y) = bottom_right(monitor, WINDOW_WIDTH, 200.0);
        assert_eq!(x, 1920 - 372 - 24);
        assert_eq!(y, 1080 - 200 - 56);
        // a second monitor to the right and a 2x scale
        let monitor = MonitorRect {
            x: 2560,
            y: 0,
            width: 3840,
            height: 2160,
            scale: 2.0,
        };
        let (x, y) = bottom_right(monitor, WINDOW_WIDTH, 200.0);
        assert_eq!(x, 2560 + 3840 - (372 + 24) * 2);
        assert_eq!(y, 2160 - (200 + 56) * 2);
        // never outside a tiny monitor
        let tiny = MonitorRect {
            x: 10,
            y: 20,
            width: 100,
            height: 100,
            scale: 1.0,
        };
        assert_eq!(bottom_right(tiny, WINDOW_WIDTH, 200.0), (10, 20));
    }

    #[test]
    fn window_height_adds_shadow_room_and_stays_bounded() {
        assert_eq!(window_height(100.0), 132.0);
        assert_eq!(window_height(5.0), 96.0);
        assert_eq!(window_height(5000.0), 520.0);
        assert_eq!(window_height(f64::NAN), 160.0);
    }
}
