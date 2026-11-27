#![allow(clippy::unwrap_used)]
//! Tests for PE import parsing, executable detection and GPU detection.

use std::fs;
use std::path::{Path, PathBuf};

use fgsa_core::executables::{
    LaunchEntry, detect_executables, is_junk_exe, is_matchable, process_names,
};
use fgsa_core::gpu::{
    Fsr4Pack, Gfx, Gpu, GpuFamily, LegacyFsr4Setting, Vendor, detect, fsr4_pack, fsr4_supported,
    legacy_fsr4_pack, main_gpu,
};
use fgsa_core::pe::{GraphicsApi, PeError, graphics_api, imported_dlls};

// ---------------------------------------------------------------- PE helpers

/// A minimal PE whose import directory (index 1) or delay-load directory (index 13) names
/// these DLLs. `plus` selects PE32+ (true) or PE32 (false).
fn pe_with(plus: bool, imports: &[&str], delay: &[&str]) -> Vec<u8> {
    let (magic, count_at, dirs_at, opt_len) = if plus {
        (0x20Bu16, 108, 112, 240)
    } else {
        (0x10B, 92, 96, 224)
    };
    let section_va = 0x1000u32;
    let mut names = Vec::new();
    let normal_size = 20 * (imports.len() + 1);
    let delay_size = 32 * (delay.len() + 1);
    let names_at = section_va as usize + normal_size + delay_size;
    let mut normal = Vec::new();
    for name in imports {
        let rva = (names_at + names.len()) as u32;
        let mut d = [0u8; 20];
        d[12..16].copy_from_slice(&rva.to_le_bytes());
        normal.extend_from_slice(&d);
        names.extend_from_slice(name.as_bytes());
        names.push(0);
    }
    normal.extend_from_slice(&[0u8; 20]);
    let mut delayed = Vec::new();
    for name in delay {
        let rva = (names_at + names.len()) as u32;
        let mut d = [0u8; 32];
        d[0..4].copy_from_slice(&1u32.to_le_bytes());
        d[4..8].copy_from_slice(&rva.to_le_bytes());
        delayed.extend_from_slice(&d);
        names.extend_from_slice(name.as_bytes());
        names.push(0);
    }
    delayed.extend_from_slice(&[0u8; 32]);
    let mut section = [normal.clone(), delayed.clone(), names].concat();
    section.resize(0x200, 0);

    let mut optional = vec![0u8; opt_len];
    optional[0..2].copy_from_slice(&magic.to_le_bytes());
    optional[count_at..count_at + 4].copy_from_slice(&16u32.to_le_bytes());
    let mut put_dir = |index: usize, rva: u32, size: usize| {
        let at = dirs_at + 8 * index;
        optional[at..at + 4].copy_from_slice(&rva.to_le_bytes());
        optional[at + 4..at + 8].copy_from_slice(&(size as u32).to_le_bytes());
    };
    if !imports.is_empty() {
        put_dir(1, section_va, normal_size);
    }
    if !delay.is_empty() {
        put_dir(13, section_va + normal_size as u32, delay_size);
    }

    let mut coff = Vec::new();
    coff.extend_from_slice(&0x8664u16.to_le_bytes());
    coff.extend_from_slice(&1u16.to_le_bytes());
    coff.extend_from_slice(&[0u8; 12]);
    coff.extend_from_slice(&(opt_len as u16).to_le_bytes());
    coff.extend_from_slice(&0x22u16.to_le_bytes());
    let mut header = Vec::new();
    header.extend_from_slice(b".idata\0\0");
    header.extend_from_slice(&(section.len() as u32).to_le_bytes());
    header.extend_from_slice(&section_va.to_le_bytes());
    header.extend_from_slice(&(section.len() as u32).to_le_bytes());
    header.extend_from_slice(&0x200u32.to_le_bytes());
    header.extend_from_slice(&[0u8; 12]);
    header.extend_from_slice(&0x4000_0040u32.to_le_bytes());

    let mut mz = vec![0u8; 0x40];
    mz[..2].copy_from_slice(b"MZ");
    mz[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
    let mut out = [mz, b"PE\0\0".to_vec(), coff, optional, header].concat();
    out.resize(0x200, 0);
    out.extend_from_slice(&section);
    out
}

fn pe_exe(imports: &[&str]) -> Vec<u8> {
    pe_with(true, imports, &[])
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

// ---------------------------------------------------------------------- PE

#[test]
fn graphics_api_from_imports() {
    let tmp = tempfile::tempdir().unwrap();
    let exe = tmp.path().join("game.exe");
    fs::write(&exe, pe_exe(&["KERNEL32.dll", "d3d11.dll", "d3d12.dll"])).unwrap();
    let dlls = imported_dlls(&exe).unwrap();
    assert_eq!(dlls, names(&["kernel32.dll", "d3d11.dll", "d3d12.dll"]));
    assert_eq!(graphics_api(&dlls), Some(GraphicsApi::Dx12));

    fs::write(&exe, pe_exe(&["KERNEL32.dll", "vulkan-1.dll"])).unwrap();
    assert_eq!(
        graphics_api(&imported_dlls(&exe).unwrap()),
        Some(GraphicsApi::Vulkan)
    );

    fs::write(&exe, pe_exe(&["d3d11.dll", "vulkan-1.dll"])).unwrap();
    assert_eq!(
        graphics_api(&imported_dlls(&exe).unwrap()),
        Some(GraphicsApi::Dx11)
    );

    fs::write(&exe, b"MZ not really").unwrap();
    assert!(imported_dlls(&exe).is_err());
    assert_eq!(graphics_api(&[]), None);
}

#[test]
fn pe32_and_delay_load_imports() {
    let tmp = tempfile::tempdir().unwrap();
    let exe = tmp.path().join("game.exe");
    fs::write(
        &exe,
        pe_with(false, &["KERNEL32.dll"], &["D3D12.dll", "kernel32.dll"]),
    )
    .unwrap();
    assert_eq!(
        imported_dlls(&exe).unwrap(),
        names(&["kernel32.dll", "d3d12.dll"])
    );
    fs::write(&exe, pe_with(true, &[], &["vulkan-1.dll"])).unwrap();
    assert_eq!(imported_dlls(&exe).unwrap(), names(&["vulkan-1.dll"]));
}

#[test]
fn malformed_pe_files_error_without_panicking() {
    let tmp = tempfile::tempdir().unwrap();
    let exe = tmp.path().join("bad.exe");
    let good = pe_exe(&["d3d12.dll"]);
    assert!(matches!(
        imported_dlls(&tmp.path().join("missing.exe")),
        Err(PeError::Io(_))
    ));
    fs::write(&exe, b"").unwrap();
    assert!(matches!(imported_dlls(&exe), Err(PeError::NotMz)));
    fs::write(&exe, b"ELF not a pe").unwrap();
    assert!(matches!(imported_dlls(&exe), Err(PeError::NotMz)));
    // Every truncation of a valid file is either an error or a (possibly shorter) list.
    for len in 0..good.len() {
        fs::write(&exe, &good[..len]).unwrap();
        let _ = imported_dlls(&exe);
    }
    for len in [0x41usize, 0x50, 0x80, 0x130] {
        fs::write(&exe, &good[..len]).unwrap();
        assert!(imported_dlls(&exe).is_err(), "len {len}");
    }
    // PE offset beyond the file, bad signature, unknown optional header.
    let mut bad = good.clone();
    bad[0x3C..0x40].copy_from_slice(&0xFFFF_FF00u32.to_le_bytes());
    fs::write(&exe, &bad).unwrap();
    assert!(imported_dlls(&exe).is_err());
    let mut bad = good.clone();
    bad[0x40] = b'X';
    fs::write(&exe, &bad).unwrap();
    assert!(matches!(imported_dlls(&exe), Err(PeError::NoPeSignature)));
    let mut bad = good.clone();
    bad[0x58] = 0;
    bad[0x59] = 0;
    fs::write(&exe, &bad).unwrap();
    assert!(matches!(
        imported_dlls(&exe),
        Err(PeError::UnknownOptionalHeader)
    ));
    // Name RVA outside every section: the entry is skipped.
    let mut bad = good.clone();
    let name_field = 0x200 + 12;
    bad[name_field..name_field + 4].copy_from_slice(&0x9000_0000u32.to_le_bytes());
    fs::write(&exe, &bad).unwrap();
    assert_eq!(imported_dlls(&exe).unwrap(), Vec::<String>::new());
}

// -------------------------------------------------------------- executables

fn write_file(path: &Path, size: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = fs::File::create(path).unwrap();
    file.set_len(size).unwrap();
}

fn entry(executable: &str) -> LaunchEntry {
    LaunchEntry {
        executable: executable.into(),
        ..LaunchEntry::default()
    }
}

#[test]
fn launcher_entry_falls_back_to_the_largest_binary() {
    // Witcher 3: redprelauncher.exe is only a launcher, the game is witcher3.exe.
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("Witcher");
    write_file(&game.join("redprelauncher.exe"), 2);
    write_file(&game.join("bin/x64_dx12/witcher3.exe"), 10_000_000);
    let launch = [LaunchEntry {
        oslist: Some("windows".into()),
        ..entry("redprelauncher.exe")
    }];
    let paths = detect_executables(&game, &launch);
    assert_eq!(paths, vec![game.join("bin/x64_dx12/witcher3.exe")]);
    assert_eq!(process_names(&paths), names(&["witcher3.exe"]));
}

#[test]
fn launch_entries_come_first_with_case_insensitive_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("Game");
    write_file(&game.join("Bin/Game.exe"), 100);
    write_file(
        &game.join("Game/Binaries/Win64/Game-Win64-Shipping.exe"),
        100,
    );
    write_file(
        &game.join("Game/Binaries/WinGDK/Other-WinGDK-Shipping.exe"),
        100,
    );
    let paths = detect_executables(&game, &[entry("bin\\GAME.EXE")]);
    assert_eq!(
        paths,
        vec![
            game.join("Bin/Game.exe"),
            game.join("Game/Binaries/Win64/Game-Win64-Shipping.exe"),
            game.join("Game/Binaries/WinGDK/Other-WinGDK-Shipping.exe"),
        ]
    );
}

#[test]
fn unreal_shipping_binaries_without_a_usable_launch_entry() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("FsrGame");
    write_file(&game.join("FsrGame.exe"), 2);
    write_file(
        &game.join("Game/Binaries/Win64/Game-Win64-Shipping.exe"),
        1000,
    );
    let paths = detect_executables(&game, &[entry("FsrGame.exe")]);
    assert_eq!(
        paths,
        vec![
            game.join("FsrGame.exe"),
            game.join("Game/Binaries/Win64/Game-Win64-Shipping.exe")
        ]
    );
    // The launch stub is the only launch entry and counts as a launcher here.
    let paths = detect_executables(&game, &[entry("FsrGame.exe"), entry("bootstrap.exe")]);
    assert_eq!(paths.len(), 2);
}

#[test]
fn non_game_launch_entries_are_skipped() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("G");
    for name in ["editor.exe", "server.exe", "beta.exe", "main.exe", "vr.exe"] {
        write_file(&game.join(name), 100);
    }
    let launch = [
        LaunchEntry {
            launch_type: Some("Editor".into()),
            ..entry("editor.exe")
        },
        LaunchEntry {
            launch_type: Some("server".into()),
            ..entry("server.exe")
        },
        LaunchEntry {
            beta_key: Some("beta".into()),
            ..entry("beta.exe")
        },
        LaunchEntry {
            launch_type: Some("vr".into()),
            ..entry("vr.exe")
        },
        entry("steam://run/1"),
        LaunchEntry {
            launch_type: Some("default".into()),
            beta_key: Some(String::new()),
            ..entry("main.exe")
        },
    ];
    assert_eq!(
        detect_executables(&game, &launch),
        vec![game.join("main.exe")]
    );
}

#[test]
fn only_launchers_left_returns_them_when_nothing_is_large() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("G");
    write_file(&game.join("gamelauncher.exe"), 100);
    // A launcher name is not matchable? It is (only helpers are not), so it is the last resort.
    assert_eq!(
        detect_executables(&game, &[entry("gamelauncher.exe")]),
        vec![game.join("gamelauncher.exe")]
    );
    assert!(detect_executables(&tmp.path().join("missing"), &[]).is_empty());
}

#[test]
fn largest_binaries_keep_near_equal_siblings_and_skip_junk() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("G");
    let mib = 1024 * 1024;
    write_file(&game.join("a/big.exe"), 100 * mib);
    write_file(&game.join("b/near.exe"), 70 * mib);
    write_file(&game.join("c/small.exe"), 50 * mib); // below 60% of the biggest
    write_file(&game.join("d/tiny.exe"), mib); // below 8 MiB
    write_file(&game.join("e/crashreporter.exe"), 200 * mib); // junk name
    write_file(&game.join("redist/vc.exe"), 300 * mib); // skipped folder
    write_file(&game.join("EasyAntiCheat/eac.exe"), 300 * mib);
    let paths = detect_executables(&game, &[]);
    assert_eq!(paths, vec![game.join("a/big.exe"), game.join("b/near.exe")]);
    // At most four.
    for i in 0..6 {
        write_file(&game.join(format!("m/g{i}.exe")), 100 * mib);
    }
    assert_eq!(detect_executables(&game, &[]).len(), 4);
}

#[test]
fn scan_depth_is_limited() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("G");
    let mib = 1024 * 1024;
    write_file(&game.join("1/2/3/4/5/deep.exe"), 10 * mib); // depth 5: found
    assert_eq!(
        detect_executables(&game, &[]),
        vec![game.join("1/2/3/4/5/deep.exe")]
    );
    fs::remove_dir_all(game.join("1")).unwrap();
    write_file(&game.join("1/2/3/4/5/6/deeper.exe"), 10 * mib);
    assert!(detect_executables(&game, &[]).is_empty());
}

#[test]
fn native_linux_games_use_elf_binaries() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("G");
    fs::create_dir_all(&game).unwrap();
    let mut elf = b"\x7fELF".to_vec();
    elf.resize(9 * 1024 * 1024, 0);
    fs::write(game.join("game"), &elf).unwrap();
    fs::write(game.join("notelf"), vec![0u8; 9 * 1024 * 1024]).unwrap();
    fs::write(game.join("lib.so"), &elf).unwrap();
    for name in ["game", "notelf", "lib.so"] {
        fs::set_permissions(game.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert_eq!(detect_executables(&game, &[]), vec![game.join("game")]);
}

#[test]
fn matchable_names_and_junk() {
    for name in [
        "",
        "proton",
        "Steam.exe",
        "mako-run",
        "wineserver",
        "python3",
        "python3.11",
        "libfoo.so",
        "a.dll",
        "run.sh",
        "x.TXT",
        ".hidden",
        "pressure-vessel-foo",
        "steam-runtime-bar",
        "SVCHOST.EXE",
    ] {
        assert!(!is_matchable(name), "{name}");
    }
    for name in [
        "witcher3.exe",
        "Game-Win64-Shipping.exe",
        "pythonista",
        "game",
    ] {
        assert!(is_matchable(name), "{name}");
    }
    assert!(is_junk_exe("UnityCrashHandler64.exe") && is_junk_exe("vc_redist.x64.exe"));
    assert!(!is_junk_exe("witcher3.exe"));
}

#[test]
fn process_names_dedupe_case_insensitively() {
    let paths: Vec<PathBuf> = ["a/Game.exe", "b/game.EXE", "c/steam.exe", "d/Other.exe"]
        .iter()
        .map(PathBuf::from)
        .collect();
    assert_eq!(process_names(&paths), names(&["Game.exe", "Other.exe"]));
}

// ---------------------------------------------------------------------- GPU

fn card(sys: &Path, name: &str, vendor: &str, device: &str, uevent: &str) {
    let d = sys.join("class/drm").join(name).join("device");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("vendor"), format!("{vendor}\n")).unwrap();
    fs::write(d.join("device"), format!("{device}\n")).unwrap();
    fs::write(d.join("uevent"), uevent).unwrap();
}

fn amd(device: u32, gfx: (u32, u32, u32)) -> Gpu {
    Gpu::new(Vendor::Amd, device, Some(Gfx::new(gfx.0, gfx.1, gfx.2)))
}

fn apu(device: u32, gfx: (u32, u32, u32)) -> Gpu {
    Gpu {
        apu: true,
        ..amd(device, gfx)
    }
}

#[test]
fn generations() {
    let tmp = tempfile::tempdir().unwrap();
    let sys = tmp.path();
    card(sys, "card0", "0x1002", "0x744c", "PCI_SLOT_NAME=card0\n");
    card(sys, "card1", "0x1002", "0x163f", "PCI_SLOT_NAME=card1\n");
    card(sys, "card2", "0x10de", "0x2684", "PCI_SLOT_NAME=card2\n");
    fs::create_dir_all(sys.join("class/drm/card0-DP-1")).unwrap();
    let node = sys.join("class/kfd/kfd/topology/nodes/1");
    fs::create_dir_all(&node).unwrap();
    fs::write(
        node.join("properties"),
        "gfx_target_version 110000\ndevice_id 29772\n",
    )
    .unwrap();
    let ip = sys.join("class/drm/card1/device/ip_discovery/die/0/GC/0");
    fs::create_dir_all(&ip).unwrap();
    for (name, value) in [("major", "10"), ("minor", "3"), ("revision", "3")] {
        fs::write(ip.join(name), value).unwrap();
    }

    let found = detect(sys);
    assert_eq!(found.len(), 3);
    assert_eq!(found[0].gfx_name(), "gfx1100");
    assert_eq!(found[0].family(), Some(GpuFamily::Rdna3));
    assert_eq!(found[1].gfx_name(), "gfx1033");
    assert_eq!(found[1].family(), Some(GpuFamily::Rdna2));
    assert!(found[1].apu); // the Steam Deck's graphics
    assert_eq!(
        (found[2].vendor, found[2].device_id),
        (Vendor::Nvidia, 0x2684)
    );
    assert_eq!(found[2].family(), None);
    assert!(found[0].rdna3_or_newer());
    assert!(!found[1].rdna3_or_newer());
    assert_eq!(found[2].supported(), None);
    assert_eq!(main_gpu(&found), Some(&found[0]));
    let packs: Vec<_> = found.iter().map(|g| fsr4_pack(Some(g))).collect();
    assert_eq!(
        packs,
        [
            Some(Fsr4Pack::Rx7000),
            Some(Fsr4Pack::IgpuRdna2),
            Some(Fsr4Pack::IgpuRdna3)
        ]
    );
    assert_eq!(fsr4_pack(Some(&amd(0x7550, (12, 0, 1)))), None);
    assert!(detect(&tmp.path().join("nothing")).is_empty());
}

#[test]
fn kfd_apu_flag_duplicates_and_intel() {
    let tmp = tempfile::tempdir().unwrap();
    let sys = tmp.path();
    card(
        sys,
        "card0",
        "0x1002",
        "0x15bf",
        "PCI_SLOT_NAME=0000:c5:00.0\n",
    );
    card(
        sys,
        "card1",
        "0x1002",
        "0x15bf",
        "PCI_SLOT_NAME=0000:c5:00.0\n",
    ); // same device twice
    card(
        sys,
        "card2",
        "0x8086",
        "0xe20b",
        "PCI_SLOT_NAME=0000:03:00.0\n",
    );
    card(
        sys,
        "card3",
        "0x8086",
        "0x9a49",
        "PCI_SLOT_NAME=0000:00:02.0\n",
    );
    card(sys, "card4", "0x1234", "0x0001", "");
    let node = sys.join("class/kfd/kfd/topology/nodes/0");
    fs::create_dir_all(&node).unwrap();
    fs::write(
        node.join("properties"),
        "cpu_cores_count 8\ngfx_target_version 110003\ndevice_id 5567\n",
    )
    .unwrap();
    let found = detect(sys);
    assert_eq!(found.len(), 3);
    assert!(found[0].apu && found[0].gfx == Some(Gfx::new(11, 0, 3)));
    assert!(!found[1].apu && found[1].vendor == Vendor::Intel);
    assert!(found[2].apu);
    // A graphics card wins over built-in graphics; AMD wins among cards.
    assert_eq!(main_gpu(&found), Some(&found[1]));
    assert_eq!(main_gpu(&[]), None);
}

#[test]
fn families_and_names() {
    let cases = [
        ((9, 0, 6), GpuFamily::Vega, "gfx906"),
        ((10, 1, 0), GpuFamily::Rdna1, "gfx1010"),
        ((10, 3, 0), GpuFamily::Rdna2, "gfx1030"),
        ((11, 0, 0), GpuFamily::Rdna3, "gfx1100"),
        ((11, 5, 1), GpuFamily::Rdna35, "gfx1151"),
        ((12, 0, 1), GpuFamily::Rdna4, "gfx1201"),
        ((8, 0, 3), GpuFamily::Other, "gfx803"),
    ];
    for (gfx, family, name) in cases {
        let gpu = amd(1, gfx);
        assert_eq!(
            (gpu.family(), gpu.gfx_name().as_str()),
            (Some(family), name)
        );
    }
    assert!(amd(1, (12, 0, 0)).rdna4() && !amd(1, (11, 0, 0)).rdna4());
    assert_eq!(amd(1, (9, 0, 6)).supported(), Some(false));
    assert_eq!(amd(1, (10, 1, 0)).supported(), Some(true));
}

#[test]
fn fsr4_builds() {
    let cases = [
        (amd(0x744c, (11, 0, 0)), Some(Fsr4Pack::Rx7000)), // RX 7900 XTX
        (amd(0x7480, (11, 0, 2)), Some(Fsr4Pack::Rx7000)), // RX 7600
        (amd(0x73bf, (10, 3, 0)), Some(Fsr4Pack::Rx6000)), // RX 6800
        (amd(0x73ff, (10, 3, 2)), Some(Fsr4Pack::Rx6000)), // RX 6600
        (apu(0x163f, (10, 3, 3)), Some(Fsr4Pack::IgpuRdna2)), // Steam Deck
        (apu(0x1681, (10, 3, 5)), Some(Fsr4Pack::IgpuRdna2)), // Radeon 680M
        (apu(0x164e, (10, 3, 6)), Some(Fsr4Pack::IgpuRdna2)), // Ryzen 7000 desktop
        (apu(0x15bf, (11, 0, 3)), Some(Fsr4Pack::IgpuRdna3)), // Radeon 780M
        (apu(0x150e, (11, 5, 0)), Some(Fsr4Pack::IgpuRdna3)), // Radeon 890M
        (amd(0x731f, (10, 1, 0)), Some(Fsr4Pack::IgpuRdna3)), // RX 5700: another card
        (
            Gpu::new(Vendor::Nvidia, 0x2684, None),
            Some(Fsr4Pack::IgpuRdna3),
        ),
        (
            Gpu::new(Vendor::Intel, 0xe20b, None),
            Some(Fsr4Pack::IgpuRdna3),
        ),
        (amd(0x7550, (12, 0, 1)), None), // RX 9070: AMD's own
    ];
    for (gpu, want) in &cases {
        assert_eq!(fsr4_pack(Some(gpu)), *want, "{gpu:?}");
    }
    assert_eq!(fsr4_pack(None), Some(Fsr4Pack::IgpuRdna3));
    assert_eq!(Fsr4Pack::Rx7000.as_str(), "rx7000");
    assert_eq!(Fsr4Pack::IgpuRdna2.as_str(), "igpu_rdna2");
}

#[test]
fn fsr4_not_on_rdna1() {
    assert!(!fsr4_supported(Some(&amd(0x731f, (10, 1, 0))))); // RX 5700 XT
    assert!(!fsr4_supported(Some(&amd(0x7340, (10, 1, 2))))); // RX 5500 XT
    for gpu in [
        amd(0x73bf, (10, 3, 0)),
        apu(0x163f, (10, 3, 3)),
        amd(0x744c, (11, 0, 0)),
        amd(0x7550, (12, 0, 1)),
        amd(0x66af, (9, 0, 6)),
        Gpu::new(Vendor::Nvidia, 0x2684, None),
    ] {
        assert!(fsr4_supported(Some(&gpu)), "{gpu:?}");
    }
    assert!(fsr4_supported(None));
}

#[test]
fn builds_chosen_before_four_builds_are_carried_over() {
    let rx7900 = amd(0x744c, (11, 0, 0));
    let rx6800 = amd(0x73bf, (10, 3, 0));
    let deck = apu(0x163f, (10, 3, 3));
    let rx9070 = amd(0x7550, (12, 0, 1));
    use LegacyFsr4Setting::{Dgpu, Igpu};
    assert_eq!(legacy_fsr4_pack(Dgpu, Some(&rx7900)), Fsr4Pack::Rx7000);
    assert_eq!(legacy_fsr4_pack(Dgpu, Some(&rx6800)), Fsr4Pack::Rx6000);
    assert_eq!(legacy_fsr4_pack(Dgpu, Some(&deck)), Fsr4Pack::Rx6000);
    assert_eq!(legacy_fsr4_pack(Igpu, Some(&rx7900)), Fsr4Pack::IgpuRdna3);
    assert_eq!(legacy_fsr4_pack(Igpu, Some(&deck)), Fsr4Pack::IgpuRdna2);
    assert_eq!(legacy_fsr4_pack(Dgpu, Some(&rx9070)), Fsr4Pack::Rx6000);
    assert_eq!(legacy_fsr4_pack(Igpu, None), Fsr4Pack::IgpuRdna3);
}
