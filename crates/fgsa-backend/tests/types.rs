#![allow(clippy::unwrap_used)]
//! The hand-written TypeScript of `packages/ui/src/api/runtime-types.ts` follows what the
//! serialize-only structures of `fgsa-mako` and `fgsa-scaler` actually produce, and the wrappers
//! of this crate round-trip.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use fgsa_backend::types::{LaunchChangeParam, SettingsPatch};
use fgsa_mako::runtime::{
    FgMode, FgModelKind, FrameGenerationSummary, LiveSummary, OtherLayers, Phase, RuntimeSummary,
    ScalingMethod, ScalingSummary,
};
use fgsa_mako::settings;
use fgsa_scaler::issues::InstallState;
use fgsa_scaler::status;
use fgsa_service::launch_apply::LaunchChange;
use serde_json::{Value, json};

fn runtime_types() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/ui/src/api/runtime-types.ts");
    fs::read_to_string(path).unwrap()
}

/// The string literals of `export type <name> = ... ;`.
fn ts_literals(source: &str, name: &str) -> BTreeSet<String> {
    let start = source.find(&format!("export type {name} =")).unwrap();
    let rest = &source[start..];
    let end = rest.find(";\n").unwrap();
    ts_literals_in(&rest[..end])
}

/// The property names of `export interface <name> { ... }`.
fn ts_keys(source: &str, name: &str) -> BTreeSet<String> {
    let start = source.find(&format!("export interface {name} {{")).unwrap();
    let rest = &source[start..];
    let end = rest.find("\n}").unwrap();
    rest[..end]
        .lines()
        .skip(1)
        .filter_map(|line| {
            let line = line.trim();
            if line.starts_with("//") || line.starts_with("/**") || line.starts_with('*') {
                return None;
            }
            let (key, _) = line.split_once(':')?;
            Some(key.trim_end_matches('?').to_owned())
        })
        .collect()
}

fn keys_of(value: &Value) -> BTreeSet<String> {
    value.as_object().unwrap().keys().cloned().collect()
}

#[test]
fn the_settings_schema_matches_the_typescript() {
    let source = runtime_types();
    let schema = serde_json::to_value(settings::sections()).unwrap();
    let sections = schema.as_array().unwrap();
    assert!(!sections.is_empty());

    let mut rules = BTreeSet::new();
    let mut units = BTreeSet::new();
    let mut generations = BTreeSet::new();
    let mut kinds = BTreeSet::new();
    for section in sections {
        assert_eq!(keys_of(section), ts_keys(&source, "MakoSection"));
        rules.insert(section["visible"].as_str().unwrap().to_owned());
        for field in section["fields"].as_array().unwrap() {
            assert_eq!(keys_of(field), ts_keys(&source, "MakoField"), "{field}");
            for key in ["visible", "enabled"] {
                rules.insert(field[key].as_str().unwrap().to_owned());
            }
            units.insert(field["unit"].as_str().unwrap().to_owned());
            generations.insert(field["min_generation"].as_str().unwrap().to_owned());
            kinds.insert(field["kind"]["type"].as_str().unwrap().to_owned());
            if field["kind"]["type"] == "choice" {
                for option in field["kind"]["options"].as_array().unwrap() {
                    assert_eq!(keys_of(option), ts_keys(&source, "MakoChoiceOption"));
                }
            }
        }
    }
    // Every value the schema uses is in the TypeScript union (and the union has no extras
    // beyond rules that no section uses yet).
    assert!(
        rules.is_subset(&ts_literals(&source, "MakoRule")),
        "{rules:?}"
    );
    assert!(
        units.is_subset(&ts_literals(&source, "MakoUnit")),
        "{units:?}"
    );
    assert_eq!(generations, ts_literals(&source, "MakoFieldGeneration"));
    assert!(kinds.contains("toggle") && kinds.contains("choice"));
    assert_eq!(
        ts_literals(&source, "MakoFieldKind"),
        BTreeSet::from(["toggle", "choice", "ratio", "int", "float"].map(str::to_owned))
    );
}

fn ts_literals_in(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut parts = text.split('"');
    parts.next();
    while let Some(literal) = parts.next() {
        found.insert(literal.to_owned());
        parts.next();
    }
    found
}

#[test]
fn the_runtime_summary_matches_the_typescript() {
    let source = runtime_types();
    let live = LiveSummary {
        phase: Phase::SwapchainRecreation,
        profile: Some("game".into()),
        frame_generation: FrameGenerationSummary::Active {
            mode: FgMode::Adaptive {
                target_fps: Some(60.0),
                max_multiplier: Some(3),
            },
            model: Some(FgModelKind::MakoFg),
            flow_scale: Some(0.5),
            performance_mode: false,
            ultra_performance: false,
            gpu_headroom_percent: None,
        },
        scaling: Some(ScalingSummary::Active {
            method: Some(ScalingMethod::Ls1Performance),
            factor: Some(1.5),
            source: Some((1280, 720)),
            presentation: None,
            supersampling: false,
        }),
        layers: OtherLayers::default(),
        pending: Vec::new(),
        error: None,
    };
    let value = serde_json::to_value(RuntimeSummary::Live(Box::new(live))).unwrap();
    assert_eq!(value["state"], "live");
    let mut expected = ts_keys(&source, "MakoLiveSummary");
    expected.insert("state".into());
    assert_eq!(keys_of(&value), expected);
    assert_eq!(value["phase"], "swapchain_recreation");
    assert!(ts_literals(&source, "MakoPhase").contains("swapchain_recreation"));
    assert_eq!(value["frame_generation"]["state"], "active");
    assert_eq!(value["frame_generation"]["mode"]["mode"], "adaptive");
    assert_eq!(value["frame_generation"]["model"], "mako_fg");
    assert_eq!(value["scaling"]["method"], "ls1_performance");
    assert_eq!(value["scaling"]["source"], json!([1280, 720]));
    assert!(ts_literals(&source, "MakoScalingMethod").contains("ls1_performance"));
    assert_eq!(
        keys_of(&value["layers"]),
        ts_keys(&source, "MakoOtherLayers")
    );

    // An unknown phase arrives as `{ "other": text }`, the shape the TypeScript declares.
    assert_eq!(
        serde_json::to_value(Phase::Other("weird".into())).unwrap(),
        json!({ "other": "weird" })
    );
    assert_eq!(
        serde_json::to_value(RuntimeSummary::NotLoaded).unwrap(),
        json!({ "state": "not_loaded" })
    );
    assert_eq!(
        serde_json::to_value(RuntimeSummary::WaitingForState).unwrap(),
        json!({ "state": "waiting_for_state" })
    );
}

#[test]
fn the_card_status_matches_the_typescript() {
    let source = runtime_types();
    let card = status::describe(&InstallState::NotInstalled, &[], None, None, None);
    let value = serde_json::to_value(&card).unwrap();
    assert_eq!(keys_of(&value), ts_keys(&source, "ScalerCardStatus"));
    assert_eq!(value["headline"], json!({ "kind": "not_installed" }));
    assert_eq!(value["tone"], "info");
    assert!(ts_literals(&source, "ScalerTone").contains("info"));
    assert!(ts_literals(&source, "ScalerIssue").contains("files_replaced"));
    assert_eq!(
        serde_json::to_value(fgsa_scaler::records::ScalerChoice::Fsr4(
            fgsa_scaler::records::Fsr4Variant::LiteLossy
        ))
        .unwrap(),
        json!({ "Fsr4": "lite_lossy" })
    );
    assert!(ts_literals(&source, "ScalerFsr4Variant").contains("lite_lossy"));
    assert_eq!(
        serde_json::to_value(fgsa_scaler::records::ScalerChoice::Fsr3).unwrap(),
        json!("Fsr3")
    );
}

#[test]
fn the_launch_change_wire_form_maps_to_the_service_type() {
    let change: LaunchChangeParam =
        serde_json::from_value(json!({ "kind": "add_dll_override", "dll": "dxgi.dll" })).unwrap();
    assert_eq!(
        LaunchChange::from(change),
        LaunchChange::AddDllOverride {
            dll: "dxgi.dll".into()
        }
    );
    let wrapper: LaunchChangeParam = serde_json::from_value(
        json!({ "kind": "add_mako_wrapper", "launcher_path": "/home/u/.local/bin/mako-launch" }),
    )
    .unwrap();
    assert_eq!(
        LaunchChange::from(wrapper),
        LaunchChange::AddMakoWrapper {
            launcher_path: "/home/u/.local/bin/mako-launch".into()
        }
    );
    assert!(serde_json::from_value::<LaunchChangeParam>(json!({ "kind": "format_disk" })).is_err());
}

#[test]
fn a_settings_patch_keeps_absent_keys_absent() {
    let patch: SettingsPatch = serde_json::from_value(json!({ "overlay": false })).unwrap();
    assert_eq!(patch.overlay, Some(false));
    assert!(patch.language.is_none() && patch.theme.is_none() && patch.fsr4_pack.is_none());
    assert!(serde_json::from_value::<SettingsPatch>(json!({ "theme": "purple" })).is_err());
}
