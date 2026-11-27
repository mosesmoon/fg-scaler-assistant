#![allow(clippy::unwrap_used)]
//! Tests for the vkBasalt shader catalogue, installation, enablement and parameters.

use std::collections::{BTreeMap, HashSet};
use std::fs;

use fgsa_core::fsx;
use fgsa_mako::config::MakoConfig;
use fgsa_mako::shader_params::{
    self, ParamError, ParamKind, find_param, format_g9, param_key, profile_conf_file_name,
    profile_conf_path, read_params, write_params,
};
use fgsa_mako::shaders::{self, ASSETS, ShaderError, catalogue, install_shader_files};
use tempfile::TempDir;

fn change(key: &str, v: Option<f64>) -> BTreeMap<String, Option<f64>> {
    BTreeMap::from([(key.to_string(), v)])
}

#[test]
fn catalogue_ids_are_unique_and_files_embedded() {
    let cat = catalogue();
    assert_eq!(cat.len(), 20);
    let ids: HashSet<_> = cat.iter().map(|s| s.id).collect();
    let aliases: HashSet<_> = cat.iter().map(|s| s.effect_name).collect();
    assert_eq!(ids.len(), cat.len());
    assert_eq!(aliases.len(), cat.len());
    for s in cat {
        assert_eq!(s.label_key, format!("shader.{}.label", s.id));
        assert!(s.effect_name.starts_with("mako"));
        match s.file_name {
            Some(f) => {
                assert!(!s.built_in, "{}", s.id);
                assert!(shaders::asset(f).is_some_and(|c| !c.is_empty()), "{f}");
                assert!(!s.parameters.is_empty(), "{} has no parameters", s.id);
            }
            None => assert!(s.built_in),
        }
    }
    for name in [
        "ReShade.fxh",
        "LICENSE-SweetFX",
        "LICENSE-Colourfulness",
        "SOURCE.md",
    ] {
        assert!(shaders::asset(name).is_some(), "{name}");
    }
}

#[test]
fn built_ins_have_no_file() {
    let deband = shaders::by_id("deband").unwrap();
    assert!(deband.built_in);
    assert_eq!(deband.file_name, None);
    assert_eq!(deband.effect_name, "makoDeband");
    assert!(deband.parameters.is_empty());
    assert!(catalogue().iter().filter(|s| s.built_in).count() == 1);
}

#[test]
fn parameter_specs_are_sane() {
    // Every `uniform` declared outside comments was understood.
    for s in catalogue().iter().filter(|s| s.file_name.is_some()) {
        let src = shaders::asset(s.file_name.unwrap()).unwrap();
        let mut declared = 0;
        let mut in_comment = false;
        for line in src.lines() {
            if line.contains("/*") {
                in_comment = true;
            }
            // Source-bound uniforms (`source = "timer"`) are not user parameters.
            if !in_comment && line.starts_with("uniform ") && !line.contains("source =") {
                declared += 1;
            }
            if line.contains("*/") {
                in_comment = false;
            }
        }
        let mut names: Vec<_> = s.parameters.iter().map(|p| p.name.as_str()).collect();
        names.dedup();
        assert_eq!(names.len(), declared, "{}", s.id);
        let keys: HashSet<_> = s.parameters.iter().map(|p| p.key(s.effect_name)).collect();
        assert_eq!(keys.len(), s.parameters.len(), "{}", s.id);
        for p in &s.parameters {
            assert_eq!(
                p.label_key,
                format!("shader.{}.param.{}.label", s.id, p.name)
            );
            match &p.kind {
                ParamKind::Float { min, max, .. } => {
                    assert!(
                        *min <= p.default && p.default <= *max,
                        "{} {}",
                        s.id,
                        p.name
                    )
                }
                ParamKind::Int { min, max } => {
                    assert!(
                        *min as f64 <= p.default && p.default <= *max as f64,
                        "{}",
                        p.name
                    )
                }
                ParamKind::Choice(items) => assert!((p.default as usize) < items.len()),
                ParamKind::Bool => assert!(p.default == 0.0 || p.default == 1.0),
            }
        }
    }
    let vibrance = shaders::by_id("vibrance").unwrap();
    let v = &vibrance.parameters[0];
    assert_eq!(v.name, "Vibrance");
    assert_eq!(
        v.kind,
        ParamKind::Float {
            min: -1.0,
            max: 1.0,
            step: 0.01
        }
    );
    assert_eq!(v.default, 0.15);
    // float3 expands to three components.
    assert_eq!(
        vibrance
            .parameters
            .iter()
            .filter(|p| p.name == "VibranceRGBBalance")
            .count(),
        3
    );
    let curves = shaders::by_id("curves").unwrap();
    assert!(matches!(&curves.parameters[0].kind, ParamKind::Choice(i) if i.len() == 3));
    assert_eq!(curves.parameters[1].default, 4.0);
}

#[test]
fn install_writes_files_and_is_idempotent() {
    let dir = TempDir::new().unwrap();
    let dest = dir.path().join("share/vkbasalt-shaders");
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("MyOwn.fx"), "user file").unwrap();

    let first = install_shader_files(&dest).unwrap();
    assert_eq!(first.written.len(), ASSETS.len());
    assert!(first.unchanged.is_empty());
    for (name, contents) in ASSETS {
        assert_eq!(fs::read_to_string(dest.join(name)).unwrap(), *contents);
    }
    assert_eq!(
        fs::read_to_string(dest.join("MyOwn.fx")).unwrap(),
        "user file"
    );

    let second = install_shader_files(&dest).unwrap();
    assert!(second.written.is_empty());
    assert_eq!(second.unchanged.len(), ASSETS.len());

    fs::write(dest.join("Sepia.fx"), "edited").unwrap();
    let third = install_shader_files(&dest).unwrap();
    assert_eq!(third.written, vec!["Sepia.fx".to_string()]);
    assert_eq!(
        fs::read_to_string(dest.join("MyOwn.fx")).unwrap(),
        "user file"
    );
}

const HAND_CONF: &str = "# my vkBasalt\r\neffects = fxaa:myFancy:cas # chain\r\nmyFancy = \"/home/u/fancy.fx\"\r\ncasSharpness = 0.50\r\n\r\nreshadeIncludePath = \"/x\"\r\n";

#[test]
fn enable_reorder_disable_round_trip_keeps_hand_entries() {
    let dir = TempDir::new().unwrap();
    let conf = dir.path().join("steam-1.conf");
    let sdir = dir.path().join("shaders");
    fs::write(&conf, HAND_CONF).unwrap();

    assert!(shaders::enabled(&conf).unwrap().is_empty());

    shaders::set_enabled(&conf, &sdir, &["vibrance", "deband", "curves"]).unwrap();
    assert_eq!(
        shaders::enabled(&conf).unwrap(),
        ["vibrance", "deband", "curves"]
    );
    let text = fs::read_to_string(&conf).unwrap();
    assert!(
        text.contains("effects = fxaa:myFancy:makoVibrance:makoDeband:makoCurves:cas # chain\r\n")
    );
    assert!(text.contains("# my vkBasalt\r\n"));
    assert!(text.contains("myFancy = \"/home/u/fancy.fx\"\r\n"));
    assert!(text.contains("reshadeIncludePath = \"/x\"\r\n"));
    assert!(text.contains(&format!(
        "makoVibrance = \"{}\"\r\n",
        sdir.join("Vibrance.fx").display()
    )));
    // No path line for the built-in.
    assert!(!text.contains("makoDeband ="));
    assert!(!text.replace("\r\n", "").contains('\n'));
    assert!(fsx::backup_path(&conf).exists());

    // Reorder.
    shaders::set_enabled(&conf, &sdir, &["curves", "vibrance", "deband"]).unwrap();
    assert_eq!(
        shaders::enabled(&conf).unwrap(),
        ["curves", "vibrance", "deband"]
    );

    // Disable all: hand entries stay, order of the rest unchanged.
    shaders::set_enabled(&conf, &sdir, &[] as &[&str]).unwrap();
    assert!(shaders::enabled(&conf).unwrap().is_empty());
    let text = fs::read_to_string(&conf).unwrap();
    assert!(text.contains("effects = fxaa:myFancy:cas # chain\r\n"));
    assert!(text.contains("casSharpness = 0.50\r\n"));

    // Idempotent: same call does not rewrite the file.
    let before = fs::metadata(&conf).unwrap().modified().unwrap();
    shaders::set_enabled(&conf, &sdir, &[] as &[&str]).unwrap();
    assert_eq!(fs::metadata(&conf).unwrap().modified().unwrap(), before);
}

#[test]
fn enable_creates_config_and_validates_ids() {
    let dir = TempDir::new().unwrap();
    let conf = dir.path().join("vkbasalt/profile.conf");
    let sdir = dir.path().join("s");
    shaders::set_enabled(&conf, &sdir, &[] as &[&str]).unwrap();
    assert!(!conf.exists());

    assert!(matches!(
        shaders::set_enabled(&conf, &sdir, &["vibrance", "nope"]),
        Err(ShaderError::UnknownShader(id)) if id == "nope"
    ));
    assert!(matches!(
        shaders::set_enabled(&conf, &sdir, &["sepia", "sepia"]),
        Err(ShaderError::DuplicateShader(_))
    ));
    assert!(!conf.exists());

    shaders::set_enabled(&conf, &sdir, &["sepia"]).unwrap();
    let text = fs::read_to_string(&conf).unwrap();
    assert!(text.starts_with("# MAKO Decky merges"));
    assert!(text.contains("effects = makoSepia\n"));
    assert!(text.contains("enableOnLaunch = True\n"));
    assert_eq!(shaders::enabled(&conf).unwrap(), ["sepia"]);
}

#[test]
fn parameter_file_round_trip_preserves_comments_and_unknown_keys() {
    let dir = TempDir::new().unwrap();
    let conf = dir.path().join("p.conf");
    let key = param_key("makoVibrance", "Vibrance", 0);
    let key_b = param_key("makoVibrance", "VibranceRGBBalance", 2);
    let original =
        format!("# header\nfoo = \"bar baz\" # note\n{key} = 0.15   # mine\n\nunknown_thing = 7\n");
    fs::write(&conf, &original).unwrap();

    let mut changes = change(&key, Some(0.5));
    changes.insert(key_b.clone(), Some(2.25));
    let written = write_params(&conf, &changes).unwrap();
    assert_eq!(written.len(), 2);
    let text = fs::read_to_string(&conf).unwrap();
    assert!(text.starts_with("# header\nfoo = \"bar baz\" # note\n"));
    assert!(text.contains(&format!("{key} = 0.5   # mine\n")));
    assert!(text.contains("unknown_thing = 7\n"));
    assert!(text.ends_with(&format!("{key_b} = 2.25\n")));
    assert_eq!(
        fs::read_to_string(fsx::backup_path(&conf)).unwrap(),
        original
    );

    let read = read_params(&conf).unwrap();
    assert_eq!(read.get("foo").map(String::as_str), Some("bar baz"));
    assert_eq!(read.get(&key).map(String::as_str), Some("0.5"));
    assert_eq!(read.get("unknown_thing").map(String::as_str), Some("7"));

    // Reset to default.
    write_params(&conf, &change(&key, None)).unwrap();
    assert_eq!(read_params(&conf).unwrap()[&key], "default");
    // A missing file reads as empty.
    assert!(
        read_params(&dir.path().join("none.conf"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn parameter_ranges_are_validated() {
    let dir = TempDir::new().unwrap();
    let conf = dir.path().join("p.conf");
    let vib = param_key("makoVibrance", "Vibrance", 0);
    let curves_mode = param_key("makoCurves", "Mode", 0);

    for (k, v) in [(&vib, 1.5), (&vib, -1.01)] {
        assert!(matches!(
            write_params(&conf, &change(k, Some(v))),
            Err(ParamError::OutOfRange { .. })
        ));
    }
    assert!(matches!(
        write_params(&conf, &change(&vib, Some(f64::NAN))),
        Err(ParamError::NotFinite { .. })
    ));
    assert!(matches!(
        write_params(&conf, &change(&curves_mode, Some(3.0))),
        Err(ParamError::BadChoice { count: 3, .. })
    ));
    assert!(matches!(
        write_params(&conf, &change(&curves_mode, Some(1.5))),
        Err(ParamError::NotWhole { .. })
    ));
    assert!(matches!(
        write_params(&conf, &change("makoShader_zz", Some(1.0))),
        Err(ParamError::UnknownKey(_))
    ));
    let too_many: BTreeMap<_, _> = (0..1025).map(|i| (format!("k{i}"), Some(0.0))).collect();
    assert!(matches!(
        write_params(&conf, &too_many),
        Err(ParamError::TooManyChanges(1025))
    ));
    assert!(!conf.exists(), "nothing is written on a validation error");

    // Boundaries are accepted; a choice index is written as an integer.
    write_params(&conf, &change(&vib, Some(1.0))).unwrap();
    write_params(&conf, &change(&curves_mode, Some(2.0))).unwrap();
    let read = read_params(&conf).unwrap();
    assert_eq!(read[&vib], "1");
    assert_eq!(read[&curves_mode], "2");

    // Bool parameters accept only 0 and 1.
    let (shader, spec) = catalogue()
        .iter()
        .flat_map(|s| s.parameters.iter().map(move |p| (s, p)))
        .find(|(_, p)| p.kind == ParamKind::Bool)
        .unwrap();
    let bk = spec.key(shader.effect_name);
    assert!(find_param(&bk).is_some());
    assert!(matches!(
        write_params(&conf, &change(&bk, Some(2.0))),
        Err(ParamError::NotBool { .. })
    ));
    write_params(&conf, &change(&bk, Some(1.0))).unwrap();
}

#[test]
fn param_key_and_number_format() {
    assert_eq!(
        param_key("makoSepia", "A", 1),
        "makoShader_6d616b6f536570696 1_41_1".replace(' ', "")
    );
    assert_eq!(format_g9(0.5), "0.5");
    assert_eq!(format_g9(0.1), "0.1");
    assert_eq!(format_g9(-1.0), "-1");
    assert_eq!(format_g9(1234.5678), "1234.5678");
    assert_eq!(format_g9(1.0e-5), "1e-05");
    assert_eq!(format_g9(1.0e10), "1e+10");
    assert_eq!(format_g9(0.0), "0");
}

#[test]
fn conf_editing_handles_edge_cases() {
    let pairs = vec![("a".to_string(), "1".to_string())];
    assert_eq!(shader_params::set_conf_values("", &pairs), "a = 1\n");
    assert_eq!(
        shader_params::set_conf_values("x = 1", &pairs),
        "x = 1\na = 1\n"
    );
    assert_eq!(
        shader_params::set_conf_values("a=9\r\nb = 2", &pairs),
        "a=1\r\nb = 2"
    );
    // `#` inside quotes or without preceding space is not a comment.
    let parsed = shader_params::parse_conf("p = \"/a#b\" # c\nq = x#y\n");
    assert_eq!(parsed["p"], "/a#b");
    assert_eq!(parsed["q"], "x#y");
}

#[test]
fn profile_conf_paths() {
    let dir = TempDir::new().unwrap();
    let cfg_dir = dir.path().join("mako-render");
    fs::create_dir_all(&cfg_dir).unwrap();
    fs::write(
        cfg_dir.join("conf.toml"),
        "version = 2\n\n[[profile]]\nname = \"mako\"\n\n[[profile]]\nname = \"Game\"\nactive_in = \"g.exe\"\n\n[[profile]]\nname = \"Other\"\nactive_in = \"o.exe\"\n",
    )
    .unwrap();
    fs::write(
        cfg_dir.join("profile-metadata.json"),
        r#"{"version":1,"profiles":{"Game":{"kind":"game","steam_app_id":"292030"}}}"#,
    )
    .unwrap();
    let config = MakoConfig::open(&cfg_dir).unwrap();
    let xdg = dir.path();
    assert_eq!(
        profile_conf_path(&config, "mako", xdg),
        xdg.join("vkBasalt/vkBasalt.conf")
    );
    assert_eq!(
        profile_conf_path(&config, "Game", xdg),
        cfg_dir.join("vkbasalt/steam-292030.conf")
    );
    let other = profile_conf_path(&config, "Other", xdg);
    assert_eq!(
        other,
        cfg_dir
            .join("vkbasalt")
            .join(profile_conf_file_name("Other", None))
    );
    let name = other.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("profile-") && name.ends_with(".conf") && name.len() == 8 + 12 + 5);
    assert_eq!(
        shader_params::current_profile_conf_path(&config),
        cfg_dir.join("vkbasalt/current-profile.conf")
    );
}
