#![allow(clippy::unwrap_used)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use fgsa_testkit::helixsr::*;
use fgsa_testkit::launchers::*;
use fgsa_testkit::pe::pe_exe;
use fgsa_testkit::steam::*;
use fgsa_testkit::{SNAPSHOT_DIR, TestDir, fake_dll, snapshot, write};

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

// ---- lib / pe ----

#[test]
fn fake_dll_has_mz_and_markers() {
    assert_eq!(
        fake_dll(&["ffxCreateContext", "game"]),
        b"MZ ffxCreateContext game"
    );
}

#[test]
fn pe_starts_with_mz_and_lists_imports() {
    let bytes = pe_exe(
        &["d3d12.dll", "nvngx_dlss.dll"],
        &["amd_fidelityfx_dx12.dll"],
        1000,
    );
    assert_eq!(&bytes[..2], b"MZ");
    let pe_offset = u32_at(&bytes, 0x3C) as usize;
    assert_eq!(&bytes[pe_offset..pe_offset + 4], b"PE\0\0");
    for name in ["d3d12.dll", "nvngx_dlss.dll", "amd_fidelityfx_dx12.dll"] {
        assert!(contains(&bytes, name.as_bytes()), "{name}");
    }
    // The import data directory (index 1) and delay-import directory (13) are filled in.
    let optional = pe_offset + 24;
    assert_eq!(u32_at(&bytes, optional + 120), 0x1000);
    assert_eq!(u32_at(&bytes, optional + 124), 60);
    assert_eq!(u32_at(&bytes, optional + 216), 0x1000 + 60);
    assert_eq!(u32_at(&bytes, optional + 220), 64);
    assert!(bytes.len() >= 0x200 + 1000);
    assert!(pe_exe(&[], &[], 0).len() >= 0x200);
}

#[test]
fn snapshot_detects_one_byte_change() {
    let dir = TestDir::new();
    write(dir.join("a/b.bin"), [1u8, 2, 3]);
    write(dir.join("c.txt"), "x");
    let before = snapshot(dir.path());
    assert_eq!(before[Path::new("a")], SNAPSHOT_DIR);
    assert_eq!(snapshot(dir.path()), before);
    write(dir.join("a/b.bin"), [1u8, 2, 4]);
    assert_ne!(snapshot(dir.path()), before);
}

#[test]
fn snapshot_ignores_permissions_and_marks_symlinks() {
    let one = TestDir::new();
    let two = TestDir::new();
    for dir in [&one, &two] {
        write(dir.join("f"), "same");
        std::os::unix::fs::symlink("f", dir.join("link")).unwrap();
    }
    fs::set_permissions(one.join("f"), fs::Permissions::from_mode(0o600)).unwrap();
    fs::set_permissions(two.join("f"), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(snapshot(one.path()), snapshot(two.path()));
    assert!(snapshot(one.path())[Path::new("link")].starts_with("<symlink>"));
}

// ---- steam ----

#[test]
fn standard_steam_has_expected_files() {
    let dir = TestDir::new();
    let steam = dir.join("Steam");
    FakeSteam::standard(&steam).build();
    let win64 = steam.join("steamapps/common/FsrGame/Game/Binaries/Win64");
    assert!(win64.join("Game-Win64-Shipping.exe").is_file());
    assert!(win64.join("amd_fidelityfx_upscaler_dx12.dll").is_file());
    assert!(
        steam
            .join("steamapps/common/DlssGame/EasyAntiCheat")
            .is_dir()
    );
    assert!(
        steam
            .join("steamapps/common/DlssGame/bin/dxgi.dll")
            .is_file()
    );
    let manifest = fs::read_to_string(steam.join("steamapps/appmanifest_200.acf")).unwrap();
    assert!(manifest.contains("\"installdir\" \"DlssGame\""));
    let local = fs::read_to_string(steam.join("userdata/12345/config/localconfig.vdf")).unwrap();
    assert!(local.contains("\"LaunchOptions\"\t\t\"-dx12 %command% -skipintro\""));
}

#[test]
fn steam_extra_library_users_and_proton() {
    let dir = TestDir::new();
    let steam_root = dir.join("Steam");
    let mut steam = FakeSteam::new(&steam_root);
    let extra = dir.join("games/SteamLibrary");
    let index = steam.add_library(&extra);
    steam
        .add_game(
            GameSpec::new(7, "Far Away")
                .in_library(index)
                .exe("bin/far.exe")
                .imports(&["d3d12.dll", "nvngx_dlss.dll"])
                .delay_imports(&["amd_fidelityfx_dx12.dll"]),
        )
        .add_user(LoginUser {
            steam_id64: STEAM_ID64_BASE + 42,
            account_name: "acct".into(),
            persona_name: "Persona".into(),
            most_recent: true,
        })
        .custom_proton("GE-Proton9-1")
        .official_proton(1, "Proton 9");
    steam.build();
    let folders = fs::read_to_string(steam_root.join("steamapps/libraryfolders.vdf")).unwrap();
    assert!(folders.contains(&extra.to_string_lossy().into_owned()));
    assert!(folders.contains("\"7\""));
    assert!(extra.join("steamapps/appmanifest_7.acf").is_file());
    let exe = fs::read(extra.join("steamapps/common/Far Away/bin/far.exe")).unwrap();
    assert!(contains(&exe, b"nvngx_dlss.dll") && contains(&exe, b"amd_fidelityfx_dx12.dll"));
    let users = fs::read_to_string(steam_root.join("config/loginusers.vdf")).unwrap();
    assert!(users.contains("\"MostRecent\"\t\t\"1\"") && users.contains("Persona"));
    assert_eq!(
        LoginUser {
            steam_id64: STEAM_ID64_BASE + 42,
            account_name: String::new(),
            persona_name: String::new(),
            most_recent: false
        }
        .account_id(),
        42
    );
    assert!(
        steam_root
            .join("compatibilitytools.d/GE-Proton9-1/proton")
            .is_file()
    );
    assert!(
        steam_root
            .join("compatibilitytools.d/GE-Proton9-1/compatibilitytool.vdf")
            .is_file()
    );
    assert!(
        steam_root
            .join("steamapps/common/Proton 9/proton")
            .is_file()
    );
}

#[test]
fn shortcuts_vdf_is_binary_keyvalues() {
    let bytes = shortcuts_bytes(&[Shortcut {
        app_id: 0xFFFF_FF01,
        app_name: "Game".into(),
        exe: "\"/x/game\"".into(),
        start_dir: "\"/x\"".into(),
        launch_options: "-a".into(),
        icon: String::new(),
        tags: vec!["fav".into()],
    }]);
    assert!(bytes.starts_with(b"\0shortcuts\0\0"));
    assert!(bytes.starts_with(b"\0shortcuts\0\x000\0\x02appid\0\x01\xFF\xFF\xFF"));
    assert!(contains(&bytes, b"\x01AppName\0Game\0"));
    assert!(contains(&bytes, b"\x01LaunchOptions\0-a\0"));
    assert!(contains(&bytes, b"\0tags\0\x010\0fav\0\x08"));
    assert!(bytes.ends_with(&[0x08, 0x08, 0x08, 0x08]));
    let dir = TestDir::new();
    let path = write_shortcuts(dir.path(), 5, &[Shortcut::default()]);
    assert!(path.ends_with("userdata/5/config/shortcuts.vdf") && path.is_file());
}

#[test]
fn appinfo_v29_layout() {
    let bytes = appinfo_v29_bytes(&[(1, Kv::map([("common", Kv::map([("name", Kv::str("P"))]))]))]);
    assert_eq!(u32_at(&bytes, 0), 0x0756_4429);
    assert_eq!(u32_at(&bytes, 4), 1);
    let table = i64::from_le_bytes(bytes[8..16].try_into().unwrap()) as usize;
    assert_eq!(u32_at(&bytes, table), 3);
    assert_eq!(&bytes[table + 4..], b"appinfo\0common\0name\0");
    assert_eq!(u32_at(&bytes, 16), 1);
    assert_eq!(
        u32_at(&bytes, 20) as usize,
        60 + 1 + 4 + (1 + 4 + (1 + 4 + 2) + 1) + 1 + 1
    );

    let dir = TestDir::new();
    let path = write_appinfo(
        dir.path(),
        &[
            AppInfoEntry::new(292030, "The Witcher 3", "Game")
                .localized("japanese", "ウィッチャー３")
                .install_dir("Witcher")
                .launch("redprelauncher.exe", Some("windows")),
            AppInfoEntry::new(1, "Proton 9", "Tool"),
        ],
    );
    let data = fs::read(path).unwrap();
    let table = i64::from_le_bytes(data[8..16].try_into().unwrap()) as usize;
    let strings = String::from_utf8_lossy(&data[table + 4..]).into_owned();
    for key in [
        "common",
        "name_localized",
        "installdir",
        "launch",
        "executable",
        "oslist",
    ] {
        assert!(strings.contains(key), "{key}");
    }
    assert!(contains(&data, "ウィッチャー３".as_bytes()));
}

// ---- launchers ----

type Row = (
    i64,
    String,
    String,
    String,
    String,
    i64,
    String,
    Option<String>,
    Option<String>,
);

fn read_json(path: &Path) -> serde_json::Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn heroic_files_for_every_store() {
    let home = TestDir::new();
    let root = heroic_native_root(home.path());
    assert!(root.ends_with(".config/heroic"));
    assert!(
        heroic_flatpak_root(home.path()).ends_with("com.heroicgameslauncher.hgl/config/heroic")
    );
    let games = home.join("Games");
    let mut heroic = FakeHeroic::new(&root);
    heroic
        .add_game(
            HeroicGame::new(
                HeroicStore::Epic,
                "Fortnite",
                "Epic Title",
                &games.join("epic"),
            )
            .prefix(&games.join("pfx"))
            .wine("GE-Proton", "/opt/proton", "proton")
            .env("FOO", "1")
            .wrapper("gamemoderun", "")
            .launcher_args("-dx12"),
        )
        .add_game(HeroicGame::new(
            HeroicStore::Gog,
            "123",
            "Gog Title",
            &games.join("gog"),
        ))
        .add_game(HeroicGame::new(
            HeroicStore::Amazon,
            "amzn1",
            "Amazon Title",
            &games.join("amazon"),
        ))
        .add_game(
            HeroicGame::new(
                HeroicStore::Sideload,
                "side",
                "Side Title",
                &games.join("side"),
            )
            .without_config(),
        );
    heroic.build();

    let epic = read_json(&root.join("legendaryConfig/legendary/installed.json"));
    assert_eq!(epic["Fortnite"]["executable"], "game.exe");
    assert_eq!(epic["Fortnite"]["title"], "Epic Title");
    assert!(
        root.join("legendaryConfig/legendary/metadata/Fortnite.json")
            .is_file()
    );
    assert_eq!(
        read_json(&root.join("store_cache/legendary_library.json"))["library"][0]["title"],
        "Epic Title"
    );

    let gog = read_json(&root.join("gog_store/installed.json"));
    assert_eq!(gog["installed"][0]["appName"], "123");
    assert_eq!(
        read_json(&root.join("store_cache/gog_library.json"))["games"][0]["title"],
        "Gog Title"
    );

    let nile = read_json(&root.join("nile_config/nile/installed.json"));
    assert_eq!(nile[0]["id"], "amzn1");
    assert_eq!(
        read_json(&root.join("nile_config/nile/library.json"))[0]["product"]["title"],
        "Amazon Title"
    );

    let side = read_json(&root.join("sideload_apps/library.json"));
    assert_eq!(side["games"][0]["title"], "Side Title");
    assert_eq!(side["games"][0]["runner"], "sideload");
    assert!(!heroic.game_config_path("side").exists());

    let config = read_json(&heroic.game_config_path("Fortnite"));
    let settings = &config["Fortnite"];
    assert_eq!(
        settings["winePrefix"],
        games.join("pfx").to_string_lossy().as_ref()
    );
    assert_eq!(settings["wineVersion"]["type"], "proton");
    assert_eq!(settings["enviromentOptions"][0]["key"], "FOO");
    assert_eq!(settings["wrapperOptions"][0]["exe"], "gamemoderun");
    assert_eq!(settings["launcherArgs"], "-dx12");
    assert!(games.join("epic/game.exe").is_file());
}

#[test]
fn lutris_database_and_yaml() {
    let home = TestDir::new();
    let games = home.join("Games");
    let mut lutris = FakeLutris::native(home.path(), LutrisLayout::ConfigDir);
    lutris
        .add_game(
            LutrisGame::new(1, "Witcher Three", "wine", &games.join("w3"))
                .service("gog", "1207664643")
                .prefix(&games.join("pfx"))
                .runner_option("version", "wine-ge-8")
                .env("DXVK_HUD", "fps")
                .prefix_command("gamemoderun"),
        )
        .add_game(
            LutrisGame::new(2, "Old", "linux", &games.join("old"))
                .uninstalled()
                .without_config(),
        );
    lutris.build();

    let connection = rusqlite::Connection::open(lutris.db_path()).unwrap();
    let mut statement = connection
        .prepare("SELECT id, name, slug, runner, directory, installed, configpath, service, service_id FROM games ORDER BY id")
        .unwrap();
    let rows: Vec<Row> = statement
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, 1);
    assert_eq!(rows[0].1, "Witcher Three");
    assert_eq!(rows[0].2, "witcher-three");
    assert_eq!(rows[0].3, "wine");
    assert_eq!(rows[0].5, 1);
    assert_eq!(rows[0].7.as_deref(), Some("gog"));
    assert_eq!(rows[0].8.as_deref(), Some("1207664643"));
    assert_eq!(rows[1].5, 0);

    assert!(lutris.config_dir().ends_with(".config/lutris"));
    let yaml = fs::read_to_string(lutris.game_yaml_path(&rows[0].6)).unwrap();
    assert!(yaml.contains(&format!(
        "  exe: \"{}\"",
        games.join("w3/game.exe").display()
    )));
    assert!(yaml.contains("  prefix: "));
    assert!(yaml.contains("wine:\n  version: \"wine-ge-8\""));
    assert!(
        yaml.contains("system:\n  env:\n    DXVK_HUD: \"fps\"\n  prefix_command: \"gamemoderun\"")
    );
    assert!(!lutris.game_yaml_path(&rows[1].6).exists());
}

#[test]
fn lutris_layouts() {
    let home = PathBuf::from("/h");
    let data = FakeLutris::native(&home, LutrisLayout::DataDir);
    assert_eq!(data.config_dir(), data.data_dir());
    assert!(data.data_dir().ends_with(".local/share/lutris"));
    let flat = FakeLutris::flatpak(&home, LutrisLayout::ConfigDir);
    assert!(
        flat.config_dir()
            .ends_with("net.lutris.Lutris/config/lutris")
    );
    assert!(flat.data_dir().ends_with("net.lutris.Lutris/data/lutris"));

    let dir = TestDir::new();
    let mut lutris = FakeLutris::native(dir.path(), LutrisLayout::DataDir);
    lutris.add_game(LutrisGame::new(1, "G", "linux", &dir.join("g")));
    lutris.build();
    assert!(
        dir.join(".local/share/lutris/games/g-1700000000.yml")
            .is_file()
    );
}

// ---- helixsr ----

#[test]
fn helixsr_layouts() {
    let dir = TestDir::new();
    let v1 = make_helixsr(&dir.join("v1"), "1.9.0", true);
    let dll = fs::read(v1.join("amd_fidelityfx_dx12.dll")).unwrap();
    assert!(contains(&dll, b"\0HelixSR 1.9.0\0") && contains(&dll, b"HXSRNET1"));
    assert!(v1.join("dlss-loader/dxgi.dll").is_file());
    let unbuilt = make_helixsr(&dir.join("v1u"), "1.9.0", false);
    assert!(!contains(
        &fs::read(unbuilt.join("amd_fidelityfx_dx12.dll")).unwrap(),
        b"HXSRNET1"
    ));

    let modern = make_helixsr_modern(
        &dir.join("m"),
        &HelixModern {
            fg: true,
            ..HelixModern::default()
        },
    );
    assert!(modern.join("setup/helixsr_bridge.py").is_file());
    assert!(
        modern
            .join("HelixSR-fsrfg/helixsr-fg/hxfg_data.bin")
            .is_file()
    );
    assert!(contains(
        &fs::read(modern.join("helixsr-scaler/OptiScaler.dll")).unwrap(),
        b"HelixSR Scaler v1.1.0"
    ));

    let ngx = make_helixsr_ngx(
        &dir.join("n"),
        &HelixNgx {
            preset_k: true,
            custom: true,
            ..HelixNgx::default()
        },
    );
    assert!(ngx.join("HelixSR/helixsr.dll").is_file());
    assert!(ngx.join("HelixSR/k/helixsr_modelk_weights.bin").is_file());
    assert!(ngx.join("setup/hlxfsr4").is_dir());
    assert!(
        ngx.join(
            "helixsr-scaler/OptiScaler/custom/HLX FSR 4/ffx_vk/amd_fidelityfx_upscaler_vk.dll"
        )
        .is_file()
    );
    assert!(contains(
        &fs::read(ngx.join("HLX-FSR4/amd_fidelityfx_upscaler_dx12.dll")).unwrap(),
        b"HLXFSR4D"
    ));
    let v33 = make_helixsr_ngx(
        &dir.join("n33"),
        &HelixNgx {
            hlx_builder: false,
            ..HelixNgx::default()
        },
    );
    assert!(!v33.join("setup/hlxfsr4").exists());
}

#[test]
fn components_have_manifest_with_hashes() {
    let dir = TestDir::new();
    make_components(dir.path());
    let base = dir.join("optiscaler-0.9.4");
    let manifest = read_json(&base.join(COMPONENT_MANIFEST));
    let hash = manifest["files"]["OptiScaler.dll"].as_str().unwrap();
    assert_eq!(hash, fgsa_testkit::sha256_file(base.join("OptiScaler.dll")));
    assert!(
        fs::read_to_string(base.join("OptiScaler.ini"))
            .unwrap()
            .contains("Fsr4Update=auto")
    );
    assert!(
        dir.join("fsr4-rx7000-dll-2026-11-05/4.1.2l-lossy/WARNING.txt")
            .is_file()
    );
    assert!(dir.join("fsr4-igpu-rdna2-dll-2026-11-05").is_dir());
}

#[test]
fn fake_bridge_runs_when_python_is_available() {
    let python_ok = std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_ok();
    if !python_ok {
        return;
    }
    let dir = TestDir::new();
    let release = make_helixsr_ngx(&dir.join("rel"), &HelixNgx::default());
    let game = dir.join("game");
    write(game.join("bin/game.exe"), b"MZ");
    let scaler = release.join("helixsr-scaler");
    let output = std::process::Command::new("python3")
        .arg(release.join("setup/helixsr_bridge.py"))
        .arg(&release)
        .args(["install", "--game"])
        .arg(&game)
        .args(["--way", "scaler", "--scaler"])
        .arg(&scaler)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("\"ok\": true"));
    assert!(game.join("bin/HelixSR-Scaler.files").is_file());
    assert!(game.join("bin/HelixSR/helixsr.dll").is_file());
    assert!(release.join("bridge-calls.txt").is_file());
}

#[test]
fn fake_helixsr_3_4_release_has_its_own_frame_generation_and_no_setup_for_it() {
    let dir = TestDir::new();
    let hx = make_helixsr_ngx(
        &dir.join("hx34"),
        &HelixNgx {
            version: "3.4.1".into(),
            scaler: "2.3.1".into(),
            hlx_builder: false,
            custom: true,
            frame_gen: true,
            ..HelixNgx::default()
        },
    );
    let package = hx.join("helixsr-scaler");
    for relative in [
        "OptiScaler.ini",
        "OptiScaler/custom/HelixSR-FG/dlssg/nvngx_dlssg.dll",
        "OptiScaler/custom/HelixSR-FG/dlssg/helixsr.ini",
        "OptiScaler/custom/HLX FSR 4 Full/ffx/amd_fidelityfx_upscaler_dx12.dll",
        "OptiScaler/custom/HLX FSR 4 Full/ffx/hlx_fsr4.ini",
    ] {
        assert!(package.join(relative).is_file(), "{relative}");
    }
    // no frame generation setup and no HLX FSR 4 builder, as in the real release
    assert!(!hx.join("setup/fg").exists() && !hx.join("setup/hlxfsr4").exists());
    let full = fs::read(
        package.join("OptiScaler/custom/HLX FSR 4 Full/ffx/amd_fidelityfx_upscaler_dx12.dll"),
    )
    .unwrap();
    assert_eq!(&full[full.len() - 24..full.len() - 16], b"HLXFULL2");
    assert!(!contains(&full, b"HLX FSR 4 ("));
    let ini = fs::read_to_string(package.join("OptiScaler.ini")).unwrap();
    assert_eq!(ini, OPTI_INI_34);
    assert!(ini.contains("[FrameGen]\n") && ini.contains("FGNvngxReplacement=HelixSR-FG\n"));
    assert!(
        fs::read_to_string(package.join("OptiScaler/custom/HelixSR-FG/dlssg/helixsr.ini"))
            .unwrap()
            .contains("MaxGeneratedFrames = 5\r\n")
    );
    assert!(contains(
        &fs::read(package.join("OptiScaler.dll")).unwrap(),
        b"HelixSR Scaler v2.3.1"
    ));
    // without the option the release is the plain 3.x one
    let plain = make_helixsr_ngx(&dir.join("plain"), &HelixNgx::default());
    assert!(!plain.join("helixsr-scaler/OptiScaler/custom").exists());
    assert!(!plain.join("helixsr-scaler/OptiScaler.ini").exists());
}

#[test]
fn fake_bridge_cannot_switch_3_4_frame_generation_like_the_real_one() {
    // the stand-in carries the shipped installer's behaviour: `scaler-fg` fails for the ngx layout
    assert!(FAKE_BRIDGE.contains("frame generation is not set up"));
    assert!(FAKE_BRIDGE.contains("pkg_ini"));
}
