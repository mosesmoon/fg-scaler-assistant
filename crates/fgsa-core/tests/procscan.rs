#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::{Path, PathBuf};

use fgsa_core::hostenv::HostEnv;
use fgsa_core::power::{self, PowerSource};
use fgsa_core::procscan::{self, ProcessInfo};

fn stat_line(pid: u32, comm: &str, ticks: u64) -> String {
    format!("{pid} ({comm}) S {} {ticks} 0\n", ["0"; 18].join(" "))
}

fn add_proc(root: &Path, pid: u32, comm: &str, env: &[u8], maps: &str, exe: Option<&str>) {
    let d = root.join(pid.to_string());
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("comm"), format!("{comm}\n")).unwrap();
    fs::write(d.join("environ"), env).unwrap();
    fs::write(d.join("maps"), maps).unwrap();
    fs::write(d.join("stat"), stat_line(pid, comm, 500)).unwrap();
    fs::write(
        d.join("cmdline"),
        format!("{}\0--flag\0", exe.unwrap_or(comm)),
    )
    .unwrap();
    if let Some(exe) = exe {
        symlink(exe, d.join("exe")).unwrap();
    }
}

fn uid_of(path: &Path) -> u32 {
    fs::metadata(path).unwrap().uid()
}

// ---- hostenv ----

#[test]
fn host_argv_and_xdg_inside_flatpak() {
    let tmp = tempfile::tempdir().unwrap();
    let info = tmp.path().join(".flatpak-info");
    let vars: HashMap<String, String> = [
        ("HOME", "/home/u"),
        ("HOST_XDG_CONFIG_HOME", "/home/u/.cfg"),
        ("XDG_CONFIG_HOME", "/home/u/.var/app/x/config"),
        ("XDG_DATA_HOME", "/home/u/.var/app/x/data"),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .into();

    let outside = HostEnv::detect_with(&info, vars.clone());
    assert!(!outside.in_flatpak);
    assert_eq!(outside.host_argv(&["steam"]), ["steam"]);
    assert_eq!(
        outside.xdg_config_home(),
        Some(PathBuf::from("/home/u/.var/app/x/config"))
    );

    fs::write(&info, "").unwrap();
    let inside = HostEnv::detect_with(&info, vars);
    assert!(inside.in_flatpak);
    assert_eq!(
        inside.host_argv(&["mako-cli", "validate"]),
        ["flatpak-spawn", "--host", "mako-cli", "validate"]
    );
    assert_eq!(
        inside.xdg_config_home(),
        Some(PathBuf::from("/home/u/.cfg"))
    );
    // No HOST_XDG_DATA_HOME: falls back to ~/.local/share.
    assert_eq!(
        inside.xdg_data_home(),
        Some(PathBuf::from("/home/u/.local/share"))
    );
}

#[test]
fn run_which_and_spawn_outside_flatpak() {
    let env = HostEnv {
        in_flatpak: false,
        vars: HashMap::from([("PATH".to_string(), "/usr/bin:/bin".to_string())]),
    };
    let out = env
        .run(
            &["sh", "-c", "echo hi; echo err >&2; exit 3"],
            std::time::Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(
        (out.code, out.stdout.as_str(), out.stderr.as_str()),
        (Some(3), "hi\n", "err\n")
    );
    let slow = env.run(&["sleep", "5"], std::time::Duration::from_millis(50));
    assert!(matches!(slow, Err(fgsa_core::hostenv::HostError::Timeout)));
    let sh = env.which("sh").unwrap();
    assert!(sh.is_absolute() && sh.ends_with("sh"));
    assert_eq!(env.which("definitely-not-a-program"), None);
    env.spawn(&["true"]).unwrap();
    assert!(
        env.run::<&str>(&[], std::time::Duration::from_secs(1))
            .is_err()
    );
}

// ---- procscan ----

#[test]
fn start_ticks_handles_odd_comm() {
    let stat = "12 (my ) game) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 777 19";
    assert_eq!(procscan::start_ticks_from_stat(stat), Some(777));
    assert_eq!(procscan::start_ticks_from_stat("garbage"), None);
    assert_eq!(procscan::start_ticks_from_stat("1 (a) S 1 2"), None);
}

#[test]
fn parse_report() {
    let text = "junk\n@12\nSteamAppId=70\nSDL_AUDIODRIVER=alsa\nOTHER=x\n+libmako-render.so\n\
                =12 (my game) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 777 19\n\
                @oops\n+vkbasalt\n@13\n+vkbasalt\n+vkbasalt\n";
    let found = procscan::parse_process_report(text);
    assert_eq!(found.len(), 2);
    let a = &found[0];
    assert_eq!(a.pid, 12);
    assert_eq!(a.comm, "my game");
    assert_eq!(a.start_ticks, 777);
    assert_eq!(
        a.env,
        HashMap::from([
            ("SteamAppId".to_string(), "70".to_string()),
            ("SDL_AUDIODRIVER".to_string(), "alsa".to_string())
        ])
    );
    assert_eq!(a.libraries, ["libmako-render.so"]);
    assert_eq!(found[1].libraries, ["vkbasalt"]);
}

#[test]
fn scan_reads_this_users_processes_and_maps() {
    let tmp = tempfile::tempdir().unwrap();
    let proc = tmp.path().join("proc");
    fs::create_dir(&proc).unwrap();
    let game = "/mnt/lib/steamapps/common/Game/bin";
    add_proc(
        &proc,
        41,
        "game.exe",
        b"SteamAppId=100\0HOME=/h\0SDL_AUDIODRIVER=alsa\0",
        &format!(
            "7f00-7f01 r--p 00000000 00:00 1 {game}/amd_fidelityfx_upscaler_dx12.dll\n\
             7f02-7f03 r--p 0 0:0 2 [heap]\n\
             7f04-7f05 r--p 0 0:0 3 /with space/lib.so\n\
             7f06-7f07 r--p 0 0:0 3 /with space/lib.so\n"
        ),
        Some(&format!("{game}/game.exe")),
    );
    add_proc(
        &proc,
        42,
        "other",
        b"SteamGameId=0\0SteamAppId=abc\0STEAM_COMPAT_APP_ID=200\0",
        "/x\n",
        None,
    );
    add_proc(
        &proc,
        43,
        "plain",
        b"PATH=/bin\0",
        "7f00 r--p 0 0 1 /usr/lib/libc.so\n",
        None,
    );
    fs::create_dir(proc.join("self")).unwrap();
    fs::write(proc.join("stat"), "cpu 1\n").unwrap();

    let uid = uid_of(&proc);
    let found = procscan::scan_proc(&proc, uid);
    assert_eq!(
        found.iter().map(|p| p.pid).collect::<Vec<_>>(),
        [41, 42, 43]
    );
    let p = &found[0];
    assert_eq!(p.comm, "game.exe");
    assert_eq!(
        p.exe.as_deref(),
        Some(Path::new(&format!("{game}/game.exe")))
    );
    assert_eq!(
        p.cmdline,
        [format!("{game}/game.exe"), "--flag".to_string()]
    );
    assert_eq!(p.start_ticks, 500);
    assert_eq!(p.env.len(), 2);
    assert_eq!(
        p.libraries,
        [
            format!("{game}/amd_fidelityfx_upscaler_dx12.dll"),
            "/with space/lib.so".to_string()
        ]
    );
    assert!(
        found[2].libraries.is_empty(),
        "maps read only for Steam processes"
    );

    // Wrong uid: nothing.
    assert!(procscan::scan_proc(&proc, uid.wrapping_add(1)).is_empty());
    // Missing root: nothing.
    assert!(procscan::scan_proc(&tmp.path().join("none"), uid).is_empty());

    assert_eq!(procscan::steam_app_id(&found[0]), Some(100));
    assert_eq!(procscan::steam_app_id(&found[1]), Some(200));
    assert_eq!(procscan::steam_app_id(&found[2]), None);
    let ids = procscan::running_app_ids(&found);
    assert_eq!(
        ids.into_iter().collect::<Vec<_>>(),
        [(100, vec![41]), (200, vec![42])]
    );
}

#[test]
fn scan_entry_point_outside_flatpak_uses_proc_root() {
    let tmp = tempfile::tempdir().unwrap();
    add_proc(
        tmp.path(),
        7,
        "steam",
        b"",
        "",
        Some("/h/.steam/ubuntu12_32/steam"),
    );
    let env = HostEnv::default();
    let found = procscan::scan(&env, tmp.path());
    assert_eq!(found.len(), 1);
    assert!(procscan::is_steam_process(&found[0]));
    assert!(procscan::steam_running(&env, tmp.path()));
}

#[test]
fn steam_detection_needs_comm_and_exe() {
    let mk = |comm: &str, exe: &str| ProcessInfo {
        comm: comm.into(),
        exe: Some(exe.into()),
        ..ProcessInfo::default()
    };
    assert!(procscan::is_steam_process(&mk(
        "steam",
        "/home/u/.local/share/Steam/ubuntu12_32/steam"
    )));
    assert!(!procscan::is_steam_process(&mk("steam", "/usr/bin/steam")));
    assert!(!procscan::is_steam_process(&mk(
        "steamwebhelper",
        "/x/ubuntu12_32/steam"
    )));
    assert!(!procscan::is_steam_process(&ProcessInfo {
        comm: "steam".into(),
        ..ProcessInfo::default()
    }));

    let tmp = tempfile::tempdir().unwrap();
    add_proc(tmp.path(), 9, "steam", b"", "", Some("/usr/bin/steam"));
    assert!(!procscan::steam_running(&HostEnv::default(), tmp.path()));
}

#[test]
fn filter_by_directory() {
    let dir = Path::new("/games/Heroic/Foo");
    let procs = vec![
        ProcessInfo {
            pid: 1,
            exe: Some("/games/Heroic/Foo/foo.exe".into()),
            ..ProcessInfo::default()
        },
        ProcessInfo {
            pid: 2,
            exe: Some("/usr/bin/wine".into()),
            cmdline: vec!["wine".into(), "/games/Heroic/Foo/bar.exe".into()],
            ..ProcessInfo::default()
        },
        ProcessInfo {
            pid: 3,
            exe: Some("/games/Heroic/FooBar/x".into()),
            ..ProcessInfo::default()
        },
        ProcessInfo {
            pid: 4,
            cmdline: vec!["/other".into()],
            ..ProcessInfo::default()
        },
    ];
    let pids: Vec<u32> = procscan::processes_under(&procs, dir)
        .iter()
        .map(|p| p.pid)
        .collect();
    assert_eq!(pids, [1, 2]);
}

// ---- power ----

#[test]
fn power_source_detection() {
    let tmp = tempfile::tempdir().unwrap();
    let sys = tmp.path();
    let root = sys.join("class/power_supply");
    let supply = |name: &str, files: &[(&str, &str)]| {
        fs::create_dir_all(root.join(name)).unwrap();
        for (k, v) in files {
            fs::write(root.join(name).join(k), format!("{v}\n")).unwrap();
        }
    };
    assert_eq!(power::detect(sys), PowerSource::Base); // desktop: nothing
    fs::create_dir_all(&root).unwrap();
    assert_eq!(power::detect(sys), PowerSource::Base);
    supply("BAT0", &[("type", "Battery"), ("present", "1")]);
    supply("AC", &[("type", "Mains"), ("online", "0")]);
    assert_eq!(power::detect(sys), PowerSource::Handheld);
    supply("AC", &[("type", "Mains"), ("online", "1")]);
    assert_eq!(power::detect(sys), PowerSource::Docked);
    supply(
        "hidpp_battery_0",
        &[("type", "Battery"), ("scope", "Device")],
    ); // a mouse
    assert_eq!(power::detect(sys), PowerSource::Docked);
    supply("AC", &[("type", "Mains"), ("online", "0")]);
    assert_eq!(power::detect(sys), PowerSource::Handheld);
    supply("ucsi", &[("type", "USB"), ("online", "1")]);
    assert_eq!(power::detect(sys), PowerSource::Docked);
}

// ---- extended report, extra dirs ----

#[test]
fn parse_extended_report_old_and_new_line_kinds() {
    let text = "@21\nSteamAppId=9\n>/mnt/lib/steamapps/common/G/game.exe\n:/mnt/lib/steamapps/common/G/game.exe\n\
                :--name=with space\n:\n+/mnt/lib/steamapps/common/G/bin/x.dll\n+/with space/lib.so\n\
                +/with space/lib.so\n+libmako-render.so\n\
                =21 (game.exe) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 99 19\n\
                junk line\n@bad\n>/ignored\n@22\n>\n:only\n";
    let found = procscan::parse_process_report(text);
    assert_eq!(found.len(), 2);
    let a = &found[0];
    assert_eq!(a.pid, 21);
    assert_eq!(
        a.exe.as_deref(),
        Some(Path::new("/mnt/lib/steamapps/common/G/game.exe"))
    );
    assert_eq!(
        a.cmdline,
        [
            "/mnt/lib/steamapps/common/G/game.exe",
            "--name=with space",
            ""
        ]
    );
    assert_eq!(
        a.libraries,
        [
            "/mnt/lib/steamapps/common/G/bin/x.dll",
            "/with space/lib.so",
            "libmako-render.so"
        ]
    );
    assert_eq!(a.comm, "game.exe");
    assert_eq!(a.start_ticks, 99);
    assert_eq!(procscan::steam_app_id(a), Some(9));
    assert_eq!(found[1].exe, None);
    assert_eq!(found[1].cmdline, ["only"]);
}

#[test]
fn normalize_and_under() {
    assert_eq!(
        procscan::normalize_path("Z:\\Home\\U\\Game\\"),
        "/home/u/game"
    );
    assert_eq!(procscan::normalize_path("/Home/U/Game/"), "/home/u/game");
    assert_eq!(procscan::normalize_path("/"), "/");
    assert!(procscan::is_under("/home/u/game", "/home/u/game/bin/x.exe"));
    assert!(procscan::is_under("/home/u/game", "/home/u/game"));
    assert!(!procscan::is_under("/home/u/game", "/home/u/game2/x"));
}

#[test]
fn scan_proc_reads_maps_of_processes_under_extra_dirs() {
    let tmp = tempfile::tempdir().unwrap();
    let proc = tmp.path().join("proc");
    fs::create_dir(&proc).unwrap();
    let game = "/home/u/Games/Lutris Game";
    // 51: exe under the dir. 52: wine preloader, maps and a Z: argument.
    // 53: maps a file under the dir only. 54: unrelated.
    add_proc(
        &proc,
        51,
        "game.exe",
        b"",
        &format!("7f00 r--p 0 0:0 1 {game}/bin/up.dll\n"),
        Some(&format!("{game}/game.exe")),
    );
    add_proc(
        &proc,
        52,
        "wine64-preloader",
        b"",
        &format!("7f00 r--p 0 0:0 1 {game}/Bin/UP.DLL\n"),
        Some("/opt/wine/bin/wine64-preloader"),
    );
    fs::write(
        proc.join("52/cmdline"),
        "Z:\\home\\u\\Games\\Lutris Game\\game.exe\0",
    )
    .unwrap();
    add_proc(
        &proc,
        53,
        "helper",
        b"",
        &format!("7f00 r--p 0 0:0 1 {game}/data/pack.bin\n"),
        Some("/usr/bin/helper"),
    );
    add_proc(
        &proc,
        54,
        "plain",
        b"",
        "7f00 r--p 0 0:0 1 /usr/lib/libc.so\n",
        Some("/usr/bin/plain"),
    );
    let uid = uid_of(&proc);

    let dirs = [PathBuf::from(game)];
    let found = procscan::scan_proc_with(&proc, uid, &dirs);
    assert_eq!(found.len(), 4);
    assert_eq!(found[0].libraries, [format!("{game}/bin/up.dll")]);
    assert_eq!(
        found[0].exe.as_deref(),
        Some(Path::new(&format!("{game}/game.exe")))
    );
    assert_eq!(found[1].libraries, [format!("{game}/Bin/UP.DLL")]);
    assert_eq!(found[2].libraries, [format!("{game}/data/pack.bin")]);
    assert!(found[3].libraries.is_empty());

    // Without directories nothing but Steam processes gets its maps read.
    let plain = procscan::scan_proc_with(&proc, uid, &[]);
    assert!(plain.iter().all(|p| p.libraries.is_empty()));

    // `scan_with` outside Flatpak does the same through the entry point.
    let env = HostEnv::default();
    let via = procscan::scan_with(&env, &proc, &dirs);
    assert_eq!(via[0].libraries.len(), 1);
    assert!(procscan::scan(&env, &proc)[0].libraries.is_empty());
}

#[test]
fn host_script_reports_selected_processes() {
    use fgsa_core::hostenv::PROCESS_SCRIPT;
    use std::process::Command;

    let tmp = tempfile::tempdir().unwrap();
    let proc = tmp.path().join("proc");
    fs::create_dir(&proc).unwrap();
    let game = tmp.path().join("my games/Foo Game");
    let game_s = game.to_str().unwrap();
    add_proc(
        &proc,
        61,
        "steamgame",
        b"SteamAppId=70\0HOME=/h\0",
        "7f00 r--p 0 0:0 1 /usr/lib/libc.so\n7f01 r--p 0 0:0 1 /usr/lib/libc.so\n",
        Some("/x/steamgame"),
    );
    add_proc(
        &proc,
        62,
        "wine64-preloader",
        b"",
        &format!("7f00 r--p 0 0:0 1 {game_s}/bin/up dll.dll\n"),
        Some("/opt/wine"),
    );
    add_proc(
        &proc,
        63,
        "foo.exe",
        b"",
        "",
        Some(&format!("{game_s}/foo.exe")),
    );
    add_proc(
        &proc,
        64,
        "plain",
        b"",
        "7f00 r--p 0 0:0 1 /usr/lib/x.so\n",
        Some("/bin/p"),
    );

    let run = |dirs: &[&str]| {
        let out = Command::new("sh")
            .args(["-c", PROCESS_SCRIPT, "sh"])
            .args(dirs)
            .env("FGSA_PROC_ROOT", &proc)
            .output()
            .unwrap();
        assert!(out.status.success());
        procscan::parse_process_report(&String::from_utf8_lossy(&out.stdout))
    };

    let none = run(&[]);
    assert_eq!(none.iter().map(|p| p.pid).collect::<Vec<_>>(), [61]);
    assert_eq!(none[0].libraries, ["/usr/lib/libc.so"]);
    assert_eq!(none[0].cmdline, ["/x/steamgame", "--flag"]);
    assert_eq!(none[0].exe.as_deref(), Some(Path::new("/x/steamgame")));
    assert_eq!(none[0].start_ticks, 500);

    // A directory with spaces, passed as an argument (no shell quoting involved).
    let with = run(&[game_s]);
    assert_eq!(with.iter().map(|p| p.pid).collect::<Vec<_>>(), [61, 62, 63]);
    assert_eq!(with[1].libraries, [format!("{game_s}/bin/up dll.dll")]);
    assert_eq!(
        with[2].exe.as_deref(),
        Some(Path::new(&format!("{game_s}/foo.exe")))
    );
    // A hostile directory name is just text.
    let odd = run(&["$(touch pwned); '\"x"]);
    assert_eq!(odd.len(), 1);
    assert!(!Path::new("pwned").exists());
}
