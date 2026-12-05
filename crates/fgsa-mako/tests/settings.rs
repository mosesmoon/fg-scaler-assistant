#![allow(clippy::unwrap_used)]

use fgsa_mako::settings::*;

fn v(pairs: &[(&str, SettingValue)]) -> Values {
    pairs
        .iter()
        .map(|(k, val)| (k.to_string(), val.clone()))
        .collect()
}

fn coerce_by(key: &str, raw: impl Into<SettingValue>) -> Result<SettingValue, SettingError> {
    coerce(field(key).unwrap(), &raw.into())
}

#[test]
fn new_field_ranges() {
    assert_eq!(coerce_by("gpu_headroom_percent", 15), Ok(15.into()));
    for bad in [
        SettingValue::Int(7),
        SettingValue::Int(25),
        SettingValue::Int(-5),
        SettingValue::Bool(true),
        SettingValue::from("10"),
    ] {
        assert!(coerce_by("gpu_headroom_percent", bad).is_err());
    }
    assert_eq!(coerce_by("hdr_quality", "quality"), Ok("quality".into()));
    assert!(coerce_by("hdr_quality", "ultra").is_err());
    assert_eq!(
        coerce_by("adaptive_target_refresh_rate", true),
        Ok(true.into())
    );
}

#[test]
fn generations_follow_the_additions() {
    assert_eq!(
        field("gpu_headroom_percent").unwrap().min_generation,
        Generation::V4_5
    );
    assert_eq!(
        field("hdr_quality").unwrap().min_generation,
        Generation::V4_6
    );
    for id in [
        "mako_fg_mode",
        "fg_model",
        "mailbox_presentation_compatibility",
    ] {
        assert_eq!(field(id).unwrap().min_generation, Generation::V5_0, "{id}");
    }
    assert_eq!(
        field("multiplier").unwrap().min_generation,
        Generation::V4_0
    );
}

#[test]
fn target_fps_is_locked_while_matching_refresh() {
    let spec = field("target_fps").unwrap();
    assert!(!spec.is_enabled(&v(&[("adaptive_target_refresh_rate", true.into())])));
    assert!(spec.is_enabled(&v(&[("adaptive_target_refresh_rate", false.into())])));
}

#[test]
fn picker_is_derived_from_two_keys() {
    let lsfg = (
        "frame_generation_model",
        SettingValue::from("lossless-scaling"),
    );
    assert_eq!(fg_model(&Values::new()), FgModel::MakoFg);
    assert_eq!(
        fg_model(&v(std::slice::from_ref(&lsfg))),
        FgModel::LsfgQuality
    );
    assert_eq!(
        fg_model(&v(&[lsfg, ("performance_mode", true.into())])),
        FgModel::LsfgPerformance
    );
    assert_eq!(
        fg_model(&v(&[("performance_mode", true.into())])),
        FgModel::MakoFg
    );
    let values = v(&[("frame_generation_model", "lossless-scaling".into())]);
    assert_eq!(
        shown_value(&values, "fg_model"),
        Some("lsfg-quality".into())
    );
}

#[test]
fn picker_writes() {
    let current = effective_values(&Values::new(), None);
    let edit = |m: &str| v(&[("fg_model", m.into())]);
    // Picking the current model writes nothing.
    assert!(changes_for(&current, &edit("mako-fg")).unwrap().is_empty());
    assert_eq!(
        changes_for(&current, &edit("lsfg-performance")).unwrap(),
        v(&[
            ("frame_generation_model", "lossless-scaling".into()),
            ("performance_mode", true.into())
        ])
    );
    let lsfg = v(&[("frame_generation_model", "lossless-scaling".into())]);
    assert_eq!(
        changes_for(&lsfg, &edit("mako-fg")).unwrap(),
        v(&[("frame_generation_model", "mako-fg".into())])
    );
    assert!(changes_for(&current, &edit("dlss")).is_err());
    assert!(!is_writable("fg_model"));
    assert!(is_writable("frame_generation_model") && is_writable("performance_mode"));
    assert!(is_writable("multiplier") && !is_writable("name") && !is_writable("active_in"));
    // fg_model is never written, whatever the edit.
    let all = changes_for(&current, &v(&[("fg_model", "lsfg-quality".into())])).unwrap();
    assert!(!all.contains_key("fg_model"));
}

#[test]
fn new_fields_and_visibility() {
    assert_eq!(
        coerce_by("mako_fg_mode", "extra-performance"),
        Ok("extra-performance".into())
    );
    assert!(coerce_by("mako_fg_mode", "ultra").is_err());
    assert_eq!(
        coerce_by("mailbox_presentation_compatibility", true),
        Ok(true.into())
    );
    assert!(
        field("mailbox_presentation_compatibility")
            .unwrap()
            .needs_restart
    );
    let mode = field("mako_fg_mode").unwrap();
    assert!(!mode.is_visible(&v(&[("frame_generation_model", "lossless-scaling".into())])));
    assert!(mode.is_visible(&Values::new()));
}

#[test]
fn defaults_follow_5_0() {
    let values = effective_values(&Values::new(), None);
    assert_eq!(values["scaling_method"], "mako".into());
    assert_eq!(values["frame_generation_model"], "mako-fg".into());
    assert_eq!(values["mako_fg_mode"], "balanced".into());
    assert!(!values.contains_key("fg_model"));
}

#[test]
fn ratio_zero_pauses_generation() {
    let current = effective_values(&Values::new(), None);
    assert_eq!(
        changes_for(&current, &v(&[("multiplier", 0.into())])).unwrap(),
        v(&[("frame_generation_enabled", false.into())])
    );
    assert_eq!(
        changes_for(&current, &v(&[("multiplier", 3.into())])).unwrap(),
        v(&[
            ("multiplier", 3.into()),
            ("frame_generation_enabled", true.into())
        ])
    );
    let paused = v(&[("frame_generation_enabled", false.into())]);
    let values = effective_values(&paused, None);
    assert_eq!(ratio_value(&values, "multiplier"), 0);
    assert_eq!(ratio_value(&current, "multiplier"), 2);
    // Resuming at the stored multiplier still writes the resume.
    assert_eq!(
        changes_for(&values, &v(&[("multiplier", 2.into())])).unwrap(),
        v(&[
            ("multiplier", 2.into()),
            ("frame_generation_enabled", true.into())
        ])
    );
}

#[test]
fn invalid_values_are_rejected() {
    let current = effective_values(&Values::new(), None);
    let bad: [(&str, SettingValue); 8] = [
        ("multiplier", 6.into()),
        ("flow_scale", 0.2.into()),
        ("scaling_method", "fsr".into()),
        ("adaptive", "yes".into()),
        ("target_fps", 9.into()),
        ("name", "x".into()),
        ("active_in", "a.exe".into()),
        ("base_fps_cap", 1001.into()),
    ];
    for (key, value) in bad {
        let edit = v(&[(key, value)]);
        assert!(changes_for(&current, &edit).is_err(), "{key}");
    }
    assert_eq!(
        changes_for(&current, &v(&[("name", "x".into())])),
        Err(SettingError::UnknownField("name".into()))
    );
}

#[test]
fn unchanged_values_write_nothing() {
    let current = effective_values(&Values::new(), None);
    assert!(
        changes_for(&current, &v(&[("multiplier", 2.into())]))
            .unwrap()
            .is_empty()
    );
    assert!(
        changes_for(&current, &v(&[("flow_scale", 0.8.into())]))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn settings_apply_with_the_right_types() {
    let current = effective_values(&Values::new(), None);
    let edited = v(&[
        ("adaptive", true.into()),
        ("adaptive_max_multiplier", 4.into()),
        ("target_fps", 120.into()),
        ("flow_scale", 0.6.into()),
        ("scaling_enabled", true.into()),
        ("scaling_method", "ls1-performance".into()),
        ("gamescope_vrr_mode", "off".into()),
    ]);
    let changes = changes_for(&current, &edited).unwrap();
    assert_eq!(changes["adaptive"], true.into());
    assert_eq!(changes["adaptive_max_multiplier"], 4.into());
    assert!(!changes.contains_key("target_fps"), "equal to the default");
    assert_eq!(changes["flow_scale"], SettingValue::Float(0.6));
    assert_eq!(changes["scaling_method"], "ls1-performance".into());
    assert_eq!(changes["gamescope_vrr_mode"], "off".into());
    // Integral floats coerce to integers, fractional ones do not.
    assert_eq!(coerce_by("target_fps", 100.0), Ok(100.into()));
    assert_eq!(
        coerce_by("target_fps", 100.5),
        Err(SettingError::ExpectedWhole("target_fps".into()))
    );
    assert_eq!(coerce_by("base_fps_cap", 0), Ok(0.into()));
    assert_eq!(
        coerce_by("scaling_factor", 1.5),
        Ok(SettingValue::Float(1.5))
    );
    assert_eq!(
        coerce_by("flow_scale", 0.6000001),
        Ok(SettingValue::Float(0.6))
    );
}

#[test]
fn power_sets_layer_their_values() {
    assert_eq!(
        power_sets(true, true),
        vec![PowerSet::Base, PowerSet::Handheld, PowerSet::Docked]
    );
    assert_eq!(power_sets(true, false), vec![PowerSet::Base]);
    assert_eq!(power_sets(false, false), vec![PowerSet::Base]);
    assert_eq!(PowerSet::Docked.key(), "docked");

    let profile = v(&[
        ("multiplier", 2.into()),
        ("adaptive", true.into()),
        ("target_fps", 90.into()),
        ("flow_scale", 0.75.into()),
        ("name", "mako".into()),
    ]);
    let handheld = v(&[("target_fps", 60.into()), ("gpu", "".into())]);
    let docked = v(&[
        ("target_fps", 144.into()),
        ("gpu_headroom_percent", 10.into()),
    ]);
    let shown = effective_values(&profile, Some(&docked));
    assert_eq!(shown["target_fps"], 144.into());
    assert_eq!(shown["gpu_headroom_percent"], 10.into());
    assert!(!shown.contains_key("name") && !shown.contains_key("gpu"));
    let battery = effective_values(&profile, Some(&handheld));
    assert_eq!(
        (
            battery["target_fps"].clone(),
            battery["gpu_headroom_percent"].clone()
        ),
        (60.into(), 0.into())
    );
    assert_eq!(effective_values(&profile, None)["target_fps"], 90.into());
}

#[test]
fn default_profile_sits_between_defaults_and_profile() {
    let default_profile = v(&[("flow_scale", 0.75.into()), ("multiplier", 4.into())]);
    let profile = v(&[("multiplier", 3.into())]);
    let shown = effective_values_over(&default_profile, &profile, None);
    assert_eq!(shown["flow_scale"], 0.75.into());
    assert_eq!(shown["multiplier"], 3.into());
    assert_eq!(shown["gamescope_vrr_mode"], "follow-steam".into());
}

#[test]
fn rules_and_schema_are_data() {
    let adaptive = v(&[("adaptive", true.into())]);
    assert!(
        field("adaptive_max_multiplier")
            .unwrap()
            .is_visible(&adaptive)
    );
    assert!(!field("multiplier").unwrap().is_visible(&adaptive));
    assert!(
        !field("flow_scale")
            .unwrap()
            .is_enabled(&v(&[("frame_generation_provisioned", false.into())]))
    );
    let native = v(&[
        ("scaling_enabled", true.into()),
        ("scaling_method", "native".into()),
    ]);
    assert!(field("scaling_factor").unwrap().is_enabled(&native));
    assert!(!field("scaling_sharpness").unwrap().is_enabled(&native));
    assert_eq!(
        field("flow_scale").unwrap().label_key,
        "setting.flow_scale.label"
    );
    let json = serde_json::to_value(sections()).unwrap();
    assert_eq!(json[0]["fields"][0]["id"], "frame_generation_provisioned");
    // Every default has a field or is a raw writable key.
    for key in defaults().keys() {
        assert!(field(key).is_some() || is_writable(key), "{key}");
    }
}

#[test]
fn overlay_and_anti_lag_arrive_with_5_5() {
    for id in [
        "anti_lag",
        "overlay",
        "overlay_style",
        "overlay_position",
        "overlay_bar_position",
        "overlay_size",
        "overlay_opacity",
    ] {
        assert_eq!(field(id).unwrap().min_generation, Generation::V5_5, "{id}");
        assert!(is_writable(id), "{id}");
    }
    // Anti-Lag is read when the game starts; the overlay applies while playing.
    assert!(field("anti_lag").unwrap().needs_restart);
    assert!(!field("overlay").unwrap().needs_restart);

    // The engine defaults (CONFIGURATION-REFERENCE.md of render-v5.5.0).
    let d = defaults();
    assert_eq!(d["anti_lag"], false.into());
    assert_eq!(d["overlay"], false.into());
    assert_eq!(d["overlay_style"], "rectangle".into());
    assert_eq!(d["overlay_bar_position"], "top".into());
    assert_eq!(d["overlay_position"], "top-left".into());
    assert_eq!(d["overlay_size"], "medium".into());
    assert_eq!(d["overlay_opacity"], 100.into());

    assert_eq!(
        coerce_by("overlay_style", "fps-only"),
        Ok("fps-only".into())
    );
    assert!(coerce_by("overlay_style", "circle").is_err());
    assert_eq!(coerce_by("overlay_position", "center"), Ok("center".into()));
    assert!(coerce_by("overlay_position", "middle").is_err());
    assert_eq!(
        coerce_by("overlay_bar_position", "bottom"),
        Ok("bottom".into())
    );
    assert!(coerce_by("overlay_bar_position", "top-left").is_err());
    assert_eq!(coerce_by("overlay_size", "large"), Ok("large".into()));
    assert!(coerce_by("overlay_size", "huge").is_err());
    assert_eq!(coerce_by("overlay_opacity", 10), Ok(10.into()));
    assert_eq!(coerce_by("overlay_opacity", 100), Ok(100.into()));
    for bad in [0, 9, 101] {
        assert!(coerce_by("overlay_opacity", bad).is_err(), "{bad}");
    }
    assert!(coerce_by("overlay_opacity", 55.5).is_err());
}

#[test]
fn overlay_fields_follow_the_switch_and_the_style() {
    let off = v(&[]);
    let rectangle = v(&[("overlay", true.into())]);
    let bar = v(&[("overlay", true.into()), ("overlay_style", "bar".into())]);

    for id in ["overlay_style", "overlay_size", "overlay_opacity"] {
        let f = field(id).unwrap();
        assert!(f.is_visible(&off) && !f.is_enabled(&off), "{id}");
        assert!(f.is_enabled(&rectangle), "{id}");
    }
    // The rectangle and the FPS counter share a position; the bar has its own.
    let position = field("overlay_position").unwrap();
    let bar_position = field("overlay_bar_position").unwrap();
    assert!(position.is_visible(&rectangle) && !bar_position.is_visible(&rectangle));
    assert!(!position.is_visible(&bar) && bar_position.is_visible(&bar));
    assert!(bar_position.is_enabled(&bar));
    let fps_only = v(&[
        ("overlay", true.into()),
        ("overlay_style", "fps-only".into()),
    ]);
    assert!(position.is_visible(&fps_only));
}
