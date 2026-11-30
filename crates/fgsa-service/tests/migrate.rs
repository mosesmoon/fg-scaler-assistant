#![allow(clippy::unwrap_used)]
//! Import of MAKO Assistant's and Scaler Assistant's state (fixtures in the old shapes).

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use fgsa_scaler::dlloverride::OverrideRecord;
use fgsa_service::games::GameId;
use fgsa_service::migrate::{
    ImportItem, LegacyTool, MigrationReport, SkipReason, SourceStatus, import_legacy,
    mako_state_path, scaler_state_path,
};
use fgsa_service::{
    AppState, Fsr4PackSetting, RecordKind, Service, ServiceEnv, Theme, WARN_FSR4_LITE_LOSSY,
    WARN_FSR4_LOSSY, WarningKey,
};
use fgsa_testkit::{TestDir, mkdir, snapshot, write};
use serde_json::{Value, json};

struct Fixture {
    _dir: TestDir,
    env: ServiceEnv,
}

impl Fixture {
    fn new() -> Self {
        let dir = TestDir::new();
        let env = ServiceEnv::under(dir.path());
        mkdir(&env.home);
        Self { _dir: dir, env }
    }

    fn config(&self) -> &Path {
        &self.env.dirs.config_home
    }
}

fn set_mtime(path: &Path, seconds_ago: u64) {
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(seconds_ago))
        .unwrap();
}

/// MAKO Assistant 1.3's `state.json`.
fn mako_state(fx: &Fixture) -> Value {
    json!({
        "managed": {
            "292030": {
                "name": "The Witcher 3",
                "install_dir": "/games/steamapps/common/Witcher",
                "executables": ["/games/steamapps/common/Witcher/bin/x64/witcher3.exe"],
                "profile": "the-witcher-3"
            },
            "1091500": {
                "name": "Cyberpunk 2077",
                "install_dir": "/games/steamapps/common/Cyberpunk 2077",
                "executables": [],
                "profile": null
            },
            "not-a-number": {"name": "?"}
        },
        "games": [{"app_id": 292030, "name": "The Witcher 3", "names": {}, "install_dir": "/x"}],
        "scanned": true,
        "language": "zh_TW",
        "overlay": false,
        "theme": "dark",
        "home": fx.env.home.to_string_lossy(),
    })
}

/// Scaler Assistant 1.0.8's `state.json`.
fn scaler_state(helixsr: &Path) -> Value {
    json!({
        "games": [],
        "scanned": true,
        "layout_version": 5,
        "language": "en",
        "theme": "light",
        "overlay": true,
        "helixsr_folder": helixsr.to_string_lossy(),
        "helixsr_searched": true,
        "offered_folders": [],
        "fsr4_build": "igpu",
        "opti_names": {"100": "winmm.dll", "200": "not-a-dll.exe"},
        "launch": {
            "100": {"dll": "winmm", "kind": "assignment", "text": "WINEDLLOVERRIDES=\"winmm=n,b\" ",
                    "before": "%command%", "after": "WINEDLLOVERRIDES=\"winmm=n,b\" %command%"},
            "300": {"oops": true}
        },
        "lossy_r2_accepted": true,
        "lite_lossy_accepted": false,
        "lossy_accepted": true
    })
}

fn write_mako(fx: &Fixture) -> PathBuf {
    let path = mako_state_path(&fx.env);
    write(&path, serde_json::to_vec_pretty(&mako_state(fx)).unwrap());
    path
}

fn write_scaler(fx: &Fixture) -> PathBuf {
    let helixsr = fx.env.home.join("HelixSR-3.3.0");
    mkdir(&helixsr);
    let path = scaler_state_path(&fx.env);
    write(
        &path,
        serde_json::to_vec_pretty(&scaler_state(&helixsr)).unwrap(),
    );
    path
}

fn has_imported(report: &MigrationReport, tool: LegacyTool, item: &ImportItem) -> bool {
    report
        .imported
        .iter()
        .any(|i| i.tool == tool && &i.item == item)
}

fn skip_reason(
    report: &MigrationReport,
    tool: LegacyTool,
    item: &ImportItem,
) -> Option<SkipReason> {
    report
        .skipped
        .iter()
        .find(|s| s.tool == tool && &s.item == item)
        .map(|s| s.reason.clone())
}

#[test]
fn import_from_mako_assistant_alone() {
    let fx = Fixture::new();
    write_mako(&fx);
    let mut state = AppState::default();
    let report = import_legacy(&fx.env, &mut state);

    assert!(!report.already_done);
    let statuses: Vec<(LegacyTool, SourceStatus)> =
        report.sources.iter().map(|s| (s.tool, s.status)).collect();
    assert_eq!(
        statuses,
        [
            (LegacyTool::MakoAssistant, SourceStatus::Read),
            (LegacyTool::ScalerAssistant, SourceStatus::Missing),
        ]
    );
    let mako = LegacyTool::MakoAssistant;
    let witcher = GameId::steam(292030);
    let record = state.record(&witcher).unwrap();
    let managed = record.mako.as_ref().unwrap();
    assert_eq!(managed.profile.as_deref(), Some("the-witcher-3"));
    assert_eq!(
        managed.executables,
        [PathBuf::from(
            "/games/steamapps/common/Witcher/bin/x64/witcher3.exe"
        )]
    );
    assert_eq!(record.title.as_deref(), Some("The Witcher 3"));
    assert_eq!(
        record.install_dir.as_deref(),
        Some(Path::new("/games/steamapps/common/Witcher"))
    );
    let cyberpunk = state.record(&GameId::steam(1091500)).unwrap();
    assert_eq!(cyberpunk.mako.as_ref().unwrap().profile, None);
    assert!(has_imported(
        &report,
        mako,
        &ImportItem::MakoGame { game: witcher }
    ));

    assert_eq!(state.settings.language.as_deref(), Some("zh_TW"));
    assert_eq!(state.settings.theme, Theme::Dark);
    assert!(!state.settings.overlay);
    for item in [ImportItem::Language, ImportItem::Theme, ImportItem::Overlay] {
        assert!(has_imported(&report, mako, &item), "{item:?}");
    }
    assert_eq!(
        skip_reason(
            &report,
            mako,
            &ImportItem::Field {
                name: "managed.not-a-number".into()
            }
        ),
        Some(SkipReason::InvalidValue)
    );
    assert_eq!(
        skip_reason(
            &report,
            mako,
            &ImportItem::Field {
                name: "games".into()
            }
        ),
        Some(SkipReason::NotNeeded)
    );
    assert_eq!(
        skip_reason(
            &report,
            mako,
            &ImportItem::Field {
                name: "home".into()
            }
        ),
        Some(SkipReason::UnknownField)
    );
    let flag = state.legacy_import.as_ref().unwrap();
    assert!(flag.mako_assistant && !flag.scaler_assistant);
}

#[test]
fn import_from_scaler_assistant_alone() {
    let fx = Fixture::new();
    write_scaler(&fx);
    let components = fx.env.dirs.data_home.join("scaler-assistant/components");
    let helixsr_downloads = fx.env.dirs.data_home.join("scaler-assistant/helixsr");
    mkdir(&components);
    mkdir(&helixsr_downloads);
    let mut state = AppState::default();
    let report = import_legacy(&fx.env, &mut state);
    let scaler = LegacyTool::ScalerAssistant;

    assert_eq!(state.settings.language.as_deref(), Some("en"));
    assert_eq!(state.settings.theme, Theme::Light);
    assert!(state.settings.overlay);
    assert_eq!(
        state.settings.helixsr_folder.as_deref(),
        Some(fx.env.home.join("HelixSR-3.3.0").as_path())
    );
    assert_eq!(
        state.settings.fsr4_pack,
        Fsr4PackSetting::parse("igpu").unwrap()
    );
    assert!(
        state
            .settings
            .accepted_warnings
            .contains(&WarningKey::new(WARN_FSR4_LOSSY))
    );
    assert!(
        !state
            .settings
            .accepted_warnings
            .contains(&WarningKey::new(WARN_FSR4_LITE_LOSSY))
    );

    let game = GameId::steam(100);
    let record = state.record(&game).unwrap();
    assert_eq!(record.optiscaler_name.as_deref(), Some("winmm.dll"));
    let stored = record
        .launch_for(&game)
        .unwrap()
        .dll_override
        .as_ref()
        .unwrap();
    assert_eq!(stored.kind, RecordKind::SteamOverride);
    let override_record: OverrideRecord = stored.decode().unwrap();
    assert_eq!(override_record.dll, "winmm");
    assert!(has_imported(
        &report,
        scaler,
        &ImportItem::LaunchRecord { game: game.clone() }
    ));
    assert!(has_imported(
        &report,
        scaler,
        &ImportItem::OptiScalerName { game }
    ));

    assert_eq!(
        skip_reason(
            &report,
            scaler,
            &ImportItem::OptiScalerName {
                game: GameId::steam(200)
            }
        ),
        Some(SkipReason::InvalidValue)
    );
    assert_eq!(
        skip_reason(
            &report,
            scaler,
            &ImportItem::LaunchRecord {
                game: GameId::steam(300)
            }
        ),
        Some(SkipReason::InvalidValue)
    );
    assert!(state.record(&GameId::steam(200)).is_none());
    assert!(state.record(&GameId::steam(300)).is_none());
    for cache in ["layout_version", "helixsr_searched", "lossy_accepted"] {
        assert_eq!(
            skip_reason(&report, scaler, &ImportItem::Field { name: cache.into() }),
            Some(SkipReason::NotNeeded),
            "{cache}"
        );
    }
    // The old download folders are registered, not moved.
    assert_eq!(
        state.search_roots.components,
        std::slice::from_ref(&components)
    );
    assert_eq!(
        state.search_roots.helixsr,
        std::slice::from_ref(&helixsr_downloads)
    );
    assert!(has_imported(
        &report,
        scaler,
        &ImportItem::ComponentRoot { path: components }
    ));
    assert!(has_imported(
        &report,
        scaler,
        &ImportItem::HelixSrRoot {
            path: helixsr_downloads
        }
    ));
}

#[test]
fn import_from_both_prefers_the_newer_file_and_is_idempotent() {
    let fx = Fixture::new();
    let mako = write_mako(&fx);
    let scaler = write_scaler(&fx);
    // Scaler Assistant's file is the newer one.
    set_mtime(&mako, 3600);
    set_mtime(&scaler, 60);
    let before = snapshot(fx.config());

    let service = Service::open(fx.env.clone()).unwrap();
    let report = service.migration_report().unwrap().clone();
    assert_eq!(service.state().settings.language.as_deref(), Some("en"));
    assert_eq!(service.state().settings.theme, Theme::Light);
    assert!(service.state().settings.overlay);
    for item in [ImportItem::Language, ImportItem::Theme, ImportItem::Overlay] {
        assert!(
            has_imported(&report, LegacyTool::ScalerAssistant, &item),
            "{item:?}"
        );
        assert_eq!(
            skip_reason(&report, LegacyTool::MakoAssistant, &item),
            Some(SkipReason::Superseded {
                by: LegacyTool::ScalerAssistant
            }),
            "{item:?}"
        );
    }
    // Both tools' per-game data land in the same records.
    assert!(
        service
            .state()
            .record(&GameId::steam(292030))
            .unwrap()
            .mako
            .is_some()
    );
    assert!(
        service
            .state()
            .record(&GameId::steam(100))
            .unwrap()
            .optiscaler_name
            .is_some()
    );

    // The old files are untouched (the new state lives in its own folder).
    let mut after = snapshot(fx.config());
    after.retain(|path, _| !path.starts_with("fg-scaler-assistant"));
    assert_eq!(after, before);

    // Reopening does not import again.
    let saved = service.state().clone();
    drop(service);
    let service = Service::open(fx.env.clone()).unwrap();
    assert!(service.migration_report().is_none());
    assert_eq!(service.state(), &saved);
    // Calling the import directly on an imported state does nothing.
    let mut state = saved.clone();
    let second = import_legacy(&fx.env, &mut state);
    assert!(second.already_done);
    assert!(second.nothing_imported() && second.skipped.is_empty());
    assert_eq!(state, saved);

    // The other way round: MAKO Assistant's file newer.
    let fx = Fixture::new();
    let mako = write_mako(&fx);
    let scaler = write_scaler(&fx);
    set_mtime(&mako, 60);
    set_mtime(&scaler, 3600);
    let mut state = AppState::default();
    let report = import_legacy(&fx.env, &mut state);
    assert_eq!(state.settings.language.as_deref(), Some("zh_TW"));
    assert_eq!(state.settings.theme, Theme::Dark);
    assert!(!state.settings.overlay);
    assert_eq!(
        skip_reason(&report, LegacyTool::ScalerAssistant, &ImportItem::Theme),
        Some(SkipReason::Superseded {
            by: LegacyTool::MakoAssistant
        })
    );
}

#[test]
fn existing_values_are_kept_and_bad_files_reported() {
    let fx = Fixture::new();
    write_scaler(&fx);
    write(mako_state_path(&fx.env), b"[1, 2, 3]");
    let mut state = AppState::default();
    state.settings.language = Some("ja".into());
    state.record_mut(&GameId::steam(100)).optiscaler_name = Some("dxgi.dll".into());
    let report = import_legacy(&fx.env, &mut state);
    assert_eq!(report.sources[0].status, SourceStatus::Malformed);
    assert_eq!(state.settings.language.as_deref(), Some("ja"));
    assert_eq!(
        skip_reason(&report, LegacyTool::ScalerAssistant, &ImportItem::Language),
        Some(SkipReason::AlreadySet)
    );
    assert_eq!(
        state
            .record(&GameId::steam(100))
            .unwrap()
            .optiscaler_name
            .as_deref(),
        Some("dxgi.dll")
    );
    assert_eq!(
        skip_reason(
            &report,
            LegacyTool::ScalerAssistant,
            &ImportItem::OptiScalerName {
                game: GameId::steam(100)
            }
        ),
        Some(SkipReason::AlreadySet)
    );
}

#[test]
fn helixsr_assistant_state_is_used_when_scaler_state_is_missing() {
    let fx = Fixture::new();
    let old = fx.config().join("helixsr-assistant/state.json");
    write(
        &old,
        json!({"theme": "light", "helixsr_folder": "/does/not/exist"}).to_string(),
    );
    assert_eq!(scaler_state_path(&fx.env), old);
    let mut state = AppState::default();
    let report = import_legacy(&fx.env, &mut state);
    assert_eq!(report.sources[1].path, old);
    assert_eq!(state.settings.theme, Theme::Light);
    assert_eq!(state.settings.helixsr_folder, None);
    assert_eq!(
        skip_reason(
            &report,
            LegacyTool::ScalerAssistant,
            &ImportItem::HelixSrFolder
        ),
        Some(SkipReason::PathMissing)
    );
}

#[test]
fn nothing_to_import_still_marks_the_import_done() {
    let fx = Fixture::new();
    let service = Service::open(fx.env.clone()).unwrap();
    let report = service.migration_report().unwrap();
    assert!(report.nothing_imported());
    assert!(service.state().legacy_import.is_some());
    assert!(fx.env.state_path().is_file());
}

// ---------------------------------------------------------------------------------------------
// First-run flag
// ---------------------------------------------------------------------------------------------

/// A state file in the shape before `settings.first_run_done` existed, with the legacy import
/// marked as done so the old tools' folders are not read.
fn old_state(fx: &Fixture, games: Value) -> PathBuf {
    let path = fx.env.state_path();
    write(
        &path,
        serde_json::to_string(&json!({
            "schema": 1,
            "settings": { "theme": "dark" },
            "games": games,
            "legacy_import": { "at": 1 },
        }))
        .unwrap(),
    );
    path
}

#[test]
fn a_new_state_is_a_first_run_and_the_flag_is_settable() {
    let fx = Fixture::new();
    let mut service = Service::open(fx.env.clone()).unwrap();
    assert!(!service.settings().first_run_done);
    let after = service
        .update_settings(fgsa_service::dto::SettingsUpdate {
            first_run_done: Some(true),
            ..Default::default()
        })
        .unwrap();
    assert!(after.first_run_done);
    assert!(
        Service::open(fx.env.clone())
            .unwrap()
            .settings()
            .first_run_done
    );
    // Other settings changes leave it alone.
    service
        .update_settings(fgsa_service::dto::SettingsUpdate {
            overlay: Some(false),
            ..Default::default()
        })
        .unwrap();
    assert!(service.settings().first_run_done);
}

#[test]
fn an_older_state_with_a_game_record_counts_as_done() {
    for games in [
        json!({ "steam:1": { "optiscaler_name": "winmm.dll" } }),
        json!({ "steam:2": { "manual_folder": "/games/two" } }),
    ] {
        let fx = Fixture::new();
        old_state(&fx, games);
        let service = Service::open(fx.env.clone()).unwrap();
        assert!(service.settings().first_run_done);
        // And it is stored, so the answer does not depend on the records later.
        let stored: Value =
            serde_json::from_slice(&std::fs::read(fx.env.state_path()).unwrap()).unwrap();
        assert_eq!(stored["settings"]["first_run_done"], true);
    }
}

#[test]
fn an_older_state_without_games_is_still_a_first_run() {
    let fx = Fixture::new();
    old_state(&fx, json!({}));
    let service = Service::open(fx.env.clone()).unwrap();
    assert!(!service.settings().first_run_done);
    // A record that only caches a title is not use of the tool.
    let fx2 = Fixture::new();
    old_state(&fx2, json!({ "steam:1": { "title": "Game" } }));
    assert!(
        !Service::open(fx2.env.clone())
            .unwrap()
            .settings()
            .first_run_done
    );
    // The theme of the old state is kept.
    assert_eq!(service.state().settings.theme, Theme::Dark);
}

#[test]
fn an_explicit_false_is_kept_even_with_records() {
    let fx = Fixture::new();
    let path = fx.env.state_path();
    write(
        &path,
        serde_json::to_string(&json!({
            "schema": 1,
            "settings": { "first_run_done": false },
            "games": { "steam:1": { "title": "Game" } },
            "legacy_import": { "at": 1 },
        }))
        .unwrap(),
    );
    let service = Service::open(fx.env.clone()).unwrap();
    assert!(!service.settings().first_run_done);
}
