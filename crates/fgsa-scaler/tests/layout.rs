#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;

use fgsa_scaler::anticheat::{AntiCheat, anti_cheat_of};
use fgsa_scaler::layout::{
    Api, GameLayout, LAYOUT_VERSION, Platform, Upscaler, Way, detect_layout,
};
use fgsa_testkit::pe::pe_exe;
use fgsa_testkit::{TestDir, fake_dll, write};

fn exe(imports: &[&str]) -> Vec<u8> {
    pe_exe(imports, &[], 4096)
}

fn scan(dir: &Path) -> GameLayout {
    detect_layout(dir, &[])
}

/// A game with `imports`, an optional mention blob after the exe, and `files` next to it.
fn api_of(imports: &[&str], files: &[&str], mention: &[u8]) -> Option<Api> {
    let tmp = TestDir::new();
    let game = tmp.join("Game");
    let mut bytes = pe_exe(&[&["KERNEL32.dll"], imports].concat(), &[], 0);
    bytes.extend_from_slice(mention);
    bytes.extend_from_slice(&[0; 64]);
    write(game.join("bin/game.exe"), bytes);
    for name in files {
        write(game.join("bin").join(name), fake_dll(&[name]));
    }
    scan(&game).api
}

#[test]
fn detects_upscalers_ways_and_exe_folder() {
    let tmp = TestDir::new();
    let fsr = tmp.join("FsrGame");
    let win64 = fsr.join("Game/Binaries/Win64");
    write(
        win64.join("FsrGame-Win64-Shipping.exe"),
        exe(&["d3d12.dll"]),
    );
    write(win64.join("nvngx_dlss.dll"), fake_dll(&["dlss"]));
    write(
        win64.join("amd_fidelityfx_upscaler_dx12.dll"),
        fake_dll(&[]),
    );
    write(fsr.join("FsrGame.exe"), exe(&["d3d12.dll"]));
    let layout = scan(&fsr);
    assert_eq!(layout.inputs, [Upscaler::Dlss]);
    assert_eq!(
        layout.fsr_targets,
        [win64.join("amd_fidelityfx_upscaler_dx12.dll")]
    );
    assert_eq!(layout.exe_dir.as_deref(), Some(win64.as_path()));
    assert_eq!(layout.api, Some(Api::Dx12));
    assert_eq!(
        layout.ways(true, false),
        [Way::Direct, Way::Optiscaler, Way::Dlss]
    );
    assert_eq!(layout.ways(false, false), [Way::Direct, Way::Optiscaler]);
    assert_eq!(layout.upscalers(), [Upscaler::Dlss, Upscaler::Fsr31]);
    assert_eq!(layout.ways(true, true), [Way::Hscaler, Way::Direct]);

    let dlss = tmp.join("DlssGame");
    write(dlss.join("bin/game.exe"), exe(&["d3d12.dll"]));
    write(dlss.join("bin/nvngx_dlss.dll"), fake_dll(&[]));
    write(dlss.join("EasyAntiCheat/eac.dll"), fake_dll(&[]));
    let layout = scan(&dlss);
    assert_eq!(layout.ways(true, false), [Way::Optiscaler, Way::Dlss]);
    assert_eq!(layout.exe_dir.as_deref(), Some(dlss.join("bin").as_path()));
    assert_eq!(layout.anti_cheat, [AntiCheat::EasyAntiCheat]);

    let plain = tmp.join("Plain");
    write(plain.join("plain.exe"), exe(&["d3d12.dll"]));
    let layout = scan(&plain);
    assert!(layout.ways(true, false).is_empty());
    assert!(!layout.optiscaler_possible());
    assert_eq!(layout.exe_dir, None);
    assert_eq!(layout.api, None);
}

#[test]
fn modern_ways_put_direct_first_with_anti_cheat() {
    let tmp = TestDir::new();
    let game = tmp.join("G");
    write(game.join("g.exe"), exe(&["d3d12.dll"]));
    write(game.join("amd_fidelityfx_upscaler_dx12.dll"), fake_dll(&[]));
    write(game.join("BattlEye/x.dll"), fake_dll(&[]));
    assert_eq!(scan(&game).ways(true, true), [Way::Direct, Way::Hscaler]);
}

#[test]
fn combined_dll_only_when_no_upscaler_dll() {
    let tmp = TestDir::new();
    let game = tmp.join("G");
    write(game.join("g.exe"), exe(&[]));
    write(game.join("amd_fidelityfx_dx12.dll"), fake_dll(&[]));
    write(game.join("amd_fidelityfx_upscaler_dx12.dll"), fake_dll(&[]));
    assert_eq!(
        scan(&game).fsr_targets,
        [game.join("amd_fidelityfx_upscaler_dx12.dll")]
    );
    fs::remove_file(game.join("amd_fidelityfx_upscaler_dx12.dll")).unwrap();
    assert_eq!(
        scan(&game).fsr_targets,
        [game.join("amd_fidelityfx_dx12.dll")]
    );
}

#[test]
fn inputs_table_and_frame_generation() {
    let tmp = TestDir::new();
    let game = tmp.join("G");
    write(game.join("g.exe"), exe(&[]));
    for name in [
        "libxess.dll",
        "FFX_FSR2_API_DX12_X64.dll",
        "ffx_fsr2_api_x64.dll",
        "ffx_fsr3upscaler_x64.dll",
        "sl.dlss_g.dll",
    ] {
        write(game.join(name), fake_dll(&[]));
    }
    let layout = scan(&game);
    assert_eq!(
        layout.inputs,
        [Upscaler::Xess, Upscaler::Fsr2, Upscaler::Fsr3]
    );
    assert!(layout.dlss_fg);
    assert!(layout.fsr_targets.is_empty());
    assert!(!layout.has_fsr31());
}

#[test]
fn helixsr_only_for_dx12() {
    let tmp = TestDir::new();
    let game = tmp.join("VkGame");
    write(game.join("VkGame.exe"), exe(&["vulkan-1.dll"]));
    write(game.join("nvngx_dlss.dll"), fake_dll(&["NVIDIA DLSS"]));
    let layout = scan(&game);
    assert_eq!(layout.api, Some(Api::Vulkan));
    assert!(layout.ways(true, false).is_empty());
    assert!(layout.optiscaler_possible());
    assert!(!layout.helixsr_possible());
}

#[test]
fn existing_install_folder_decides_the_exe() {
    let tmp = TestDir::new();
    let game = tmp.join("G");
    write(game.join("big.exe"), exe(&["d3d12.dll"]).repeat(50));
    write(game.join("sub/small.exe"), exe(&["d3d12.dll"]));
    write(game.join("sub/OptiScaler.ini"), "[x]");
    write(game.join("nvngx_dlss.dll"), fake_dll(&[]));
    let layout = scan(&game);
    assert_eq!(layout.exe_dir.as_deref(), Some(game.join("sub").as_path()));
    assert_eq!(
        layout.exe.as_deref(),
        Some(game.join("sub/small.exe").as_path())
    );
}

#[test]
fn own_folders_are_not_the_games() {
    let tmp = TestDir::new();
    let game = tmp.join("G");
    write(game.join("g.exe"), exe(&[]));
    write(game.join("HelixSR/nvngx_dlss.dll"), fake_dll(&[]));
    write(game.join("ScalerAssistant/libxess.dll"), fake_dll(&[]));
    assert!(scan(&game).inputs.is_empty());
}

#[test]
fn anti_cheat_vendors() {
    let tmp = TestDir::new();
    let game = tmp.join("Sora");
    write(game.join("bin/equ8_conf/x"), "x");
    write(game.join("bin/game.exe"), "MZ");
    write(game.join("bin/nvngx_dlss.dll"), "MZ");
    write(game.join("bin/Game_BE.exe"), "MZ");
    let expected = [AntiCheat::BattlEye, AntiCheat::Equ8];
    assert_eq!(scan(&game).anti_cheat, expected);
    assert_eq!(anti_cheat_of(&game), expected);

    let many = tmp.join("Many");
    for name in [
        "start_protected_game.exe",
        "GameGuard.des",
        "xigncode3.xem",
        "anticheatexpert",
        "ace-base.dll",
        "EAAntiCheat.GameService.exe",
        "PnkBstrA.exe",
        "denuvo-anti-cheat.sys",
        "mhyprot2.sys",
        "NEAC_x.dll",
    ] {
        write(many.join(name), "x");
    }
    assert_eq!(
        anti_cheat_of(&many),
        [
            AntiCheat::EasyAntiCheat,
            AntiCheat::GameGuard,
            AntiCheat::Xigncode3,
            AntiCheat::AntiCheatExpert,
            AntiCheat::EaJavelin,
            AntiCheat::PunkBuster,
            AntiCheat::DenuvoAntiCheat,
            AntiCheat::Mhyprot,
            AntiCheat::NetEase,
        ]
    );
}

#[test]
fn anti_cheat_search_is_five_levels_deep() {
    let tmp = TestDir::new();
    let game = tmp.join("G");
    write(game.join("a/b/c/d/BattlEye"), "x");
    assert_eq!(anti_cheat_of(&game), [AntiCheat::BattlEye]);
    let deep = tmp.join("D");
    write(deep.join("a/b/c/d/e/BattlEye"), "x");
    assert!(anti_cheat_of(&deep).is_empty());
}

#[test]
fn dx12_renderer_wins_over_static_d3d11_or_vulkan_imports() {
    assert_eq!(
        api_of(
            &["d3d11.dll"],
            &["nvngx_dlss.dll", "amd_fidelityfx_upscaler_dx12.dll"],
            b""
        ),
        Some(Api::Dx12)
    );
    assert_eq!(
        api_of(
            &["d3d11.dll"],
            &["nvngx_dlss.dll"],
            b"LoadLibrary D3D12.DLL"
        ),
        Some(Api::Dx12)
    );
    assert_eq!(
        api_of(&["d3d11.dll"], &["nvngx_dlss.dll"], b""),
        Some(Api::Dx11)
    );
    assert_eq!(
        api_of(&["vulkan-1.dll"], &["nvngx_dlss.dll", "libxess.dll"], b""),
        Some(Api::Vulkan)
    );
    assert_eq!(
        api_of(&["vulkan-1.dll"], &["amd_fidelityfx_dx12.dll"], b""),
        Some(Api::Dx12)
    );
}

#[test]
fn api_fallbacks() {
    assert_eq!(api_of(&[], &["libxess.dll"], b""), Some(Api::Dx12));
    assert_eq!(
        api_of(&[], &["nvngx_dlss.dll", "libxess_dx11.dll"], b""),
        Some(Api::Dx11)
    );
    assert_eq!(api_of(&[], &["nvngx_dlss.dll"], b""), None);

    let tmp = TestDir::new();
    let game = tmp.join("G");
    write(game.join("bin/game.exe"), exe(&["d3d11.dll"]));
    write(game.join("bin/nvngx_dlss.dll"), fake_dll(&[]));
    write(game.join("bin/D3D12/D3D12Core.dll"), fake_dll(&[]));
    assert_eq!(scan(&game).api, Some(Api::Dx12));
}

#[test]
fn native_linux_directory_has_no_ways() {
    let tmp = TestDir::new();
    let game = tmp.join("Native");
    write(game.join("run.sh"), "#!/bin/sh");
    write(game.join("lib/libxess.dll.so"), "x");
    write(game.join("nvngx_dlss.dll"), fake_dll(&[]));
    write(game.join("BattlEye/x"), "x");
    let layout = scan(&game);
    assert_eq!(layout.platform, Platform::NativeLinux);
    assert!(layout.ways(true, false).is_empty());
    assert!(layout.ways(true, true).is_empty());
    assert!(layout.inputs.is_empty() && layout.exe_dir.is_none() && layout.exe.is_none());
    assert_eq!(layout.anti_cheat, [AntiCheat::BattlEye]);
    // A folder that does not exist is treated the same way.
    assert_eq!(scan(&tmp.join("missing")).platform, Platform::NativeLinux);
}

#[test]
fn json_round_trip_and_version_mismatch() {
    let tmp = TestDir::new();
    let game = tmp.join("G");
    write(game.join("g.exe"), exe(&["d3d12.dll"]));
    write(game.join("nvngx_dlss.dll"), fake_dll(&[]));
    let layout = scan(&game);
    assert_eq!(layout.version, LAYOUT_VERSION);
    let json = layout.to_json();
    assert_eq!(GameLayout::from_json(&json), Some(layout));

    let mut old = json.clone();
    old["version"] = serde_json::json!(LAYOUT_VERSION - 1);
    assert_eq!(GameLayout::from_json(&old), None);
    let mut missing = json;
    missing.as_object_mut().unwrap().remove("version");
    assert_eq!(GameLayout::from_json(&missing), None);
    assert_eq!(GameLayout::from_json(&serde_json::json!(null)), None);
}

#[test]
fn symlinks_are_not_followed() {
    let tmp = TestDir::new();
    let game = tmp.join("G");
    write(game.join("g.exe"), exe(&[]));
    write(tmp.join("outside/nvngx_dlss.dll"), fake_dll(&[]));
    std::os::unix::fs::symlink(tmp.join("outside"), game.join("link")).unwrap();
    assert!(scan(&game).inputs.is_empty());
}

#[test]
fn tree_over_the_directory_limit_terminates() {
    let tmp = TestDir::new();
    let game = tmp.join("Huge");
    write(game.join("g.exe"), exe(&[]));
    write(game.join("nvngx_dlss.dll"), fake_dll(&[]));
    for i in 0..20_500 {
        fs::create_dir_all(game.join("d").join(format!("{i:05}"))).unwrap();
    }
    let layout = scan(&game);
    assert_eq!(layout.inputs, [Upscaler::Dlss]);
    assert!(anti_cheat_of(&game).is_empty());
}

#[test]
fn backup_and_staging_folders_do_not_decide_the_exe_folder() {
    let tmp = TestDir::new();
    let game = tmp.join("G");
    write(
        game.join("bin/Cool-Win64-Shipping.exe"),
        exe(&["d3d12.dll"]),
    );
    write(game.join("bin/nvngx_dlss.dll"), fake_dll(&[]));
    write(game.join("bin/fgsa-takeover-backup/OptiScaler.ini"), "[x]");
    write(game.join("bin/.fgsa-txn-abc/OptiScaler.ini"), "[x]");
    let layout = scan(&game);
    assert_eq!(layout.exe_dir.as_deref(), Some(game.join("bin").as_path()));
    assert_eq!(
        layout.exe.as_deref(),
        Some(game.join("bin/Cool-Win64-Shipping.exe").as_path())
    );
}
