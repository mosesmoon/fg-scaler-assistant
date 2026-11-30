#![allow(clippy::unwrap_used)]
//! HelixSR download and build (`hxsetup`, `toolchain`) with stand-in releases: no network, no
//! real Python builds. The fake runner plays HelixSR's setup program (it edits the release
//! folder the way the real one does) and records every command line.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use fgsa_core::hostenv::HostEnv;
use fgsa_scaler::helixsr::{self, Layout, SearchRoot};
use fgsa_scaler::hxsetup::{
    self, BuildOptions, BuildOutcome, BuildReport, HelixRelease, Progress, SetupError, Stage,
};
use fgsa_scaler::toolchain::{
    self, BuildTools, HostRunner, RunError, RunOutput, RunSpec, Runner, Timeouts, ToolDirs,
    ToolchainError, Tools,
};
use fgsa_testkit::helixsr::{helixsr_dll, hlx_dll};
use fgsa_testkit::{TestDir, mkdir, write};
use fgsa_updater::fetch::{FetchError, Opener};
use fgsa_updater::manifest::{ArchiveKind, Asset};
use sha2::{Digest, Sha256};

// ---- a zip writer (stored entries) ---------------------------------------------------------

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A zip of `(name, contents, unix mode)` entries, names written exactly as given.
fn make_zip(entries: &[(&str, &[u8], u32)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data, mode) in entries {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let (size, len) = (data.len() as u32, name.len() as u16);
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0]); // flags, method, time, date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&((3u16 << 8) | 20).to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0]);
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&[0; 8]); // extra, comment, disk, internal attributes
        central.extend_from_slice(&((0o100000 | mode) << 16).to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let start = out.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn sha_hex(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

// ---- stand-in releases ---------------------------------------------------------------------

const SCRIPT: &[u8] = b"# stand-in for HelixSR's build program\n";

/// HelixSR 2.0: `HelixSR-fsrfg`, frame generation (a `fg-ok` file makes that step work).
fn release_zip_v2(version: &str, fg_ok: bool) -> Vec<u8> {
    let top = format!("HelixSR-{version}/");
    let dll = helixsr_dll(version, false, b"");
    let mut files: Vec<(String, Vec<u8>, u32)> = vec![
        (
            format!("{top}helixsr-setup.sh"),
            b"#!/bin/sh\n".to_vec(),
            0o755,
        ),
        (
            format!("{top}HelixSR-fsrfg/amd_fidelityfx_dx12.dll"),
            dll,
            0o644,
        ),
        (
            format!("{top}helixsr-scaler/OptiScaler.dll"),
            b"MZ OptiScaler HelixSR Scaler v1.1.0".to_vec(),
            0o644,
        ),
        (
            format!("{top}setup/helixsr_setup.py"),
            SCRIPT.to_vec(),
            0o755,
        ),
        (format!("{top}setup/helixsr_bridge.py"), Vec::new(), 0o644),
        (format!("{top}setup/fg/fg_setup.py"), Vec::new(), 0o644),
    ];
    if fg_ok {
        files.push((format!("{top}fg-ok"), Vec::new(), 0o644));
    }
    zip_of(&files)
}

/// HelixSR 3.0: `HelixSR/helixsr.dll`, HLX FSR 4 built by the setup (`hlx-ok`), no frame
/// generation.
fn release_zip_v3(version: &str, hlx_ok: bool) -> Vec<u8> {
    let top = format!("HelixSR-{version}/");
    let mut files: Vec<(String, Vec<u8>, u32)> = vec![
        (
            format!("{top}helixsr-setup.sh"),
            b"#!/bin/sh\n".to_vec(),
            0o755,
        ),
        (
            format!("{top}HelixSR/helixsr.dll"),
            helixsr_dll(version, false, b""),
            0o644,
        ),
        (
            format!("{top}HLX-FSR4/amd_fidelityfx_upscaler_dx12.dll"),
            hlx_dll(false),
            0o644,
        ),
        (
            format!("{top}helixsr-scaler/OptiScaler.dll"),
            b"MZ OptiScaler HelixSR Scaler v2.0.0".to_vec(),
            0o644,
        ),
        (
            format!("{top}setup/helixsr_setup.py"),
            SCRIPT.to_vec(),
            0o755,
        ),
        (format!("{top}setup/helixsr_bridge.py"), Vec::new(), 0o644),
        (
            format!("{top}setup/hlxfsr4/hlx/__init__.py"),
            Vec::new(),
            0o644,
        ),
    ];
    if hlx_ok {
        files.push((format!("{top}hlx-ok"), Vec::new(), 0o644));
    }
    zip_of(&files)
}

/// HelixSR 3.3 (and 3.2.x): HLX FSR 4 comes built, the release has no builder for it;
/// optionally the Vulkan step and Preset K.
fn release_zip_v33(version: &str, vulkan: bool, preset_k: bool) -> Vec<u8> {
    let top = format!("HelixSR-{version}/");
    let mut files: Vec<(String, Vec<u8>, u32)> = vec![
        (
            format!("{top}helixsr-setup.sh"),
            b"#!/bin/sh\n".to_vec(),
            0o755,
        ),
        (
            format!("{top}HelixSR/helixsr.dll"),
            helixsr_dll(version, false, b""),
            0o644,
        ),
        (
            format!("{top}HLX-FSR4/amd_fidelityfx_upscaler_dx12.dll"),
            hlx_dll(true),
            0o644,
        ),
        (
            format!("{top}helixsr-scaler/OptiScaler.dll"),
            b"MZ OptiScaler HelixSR Scaler v2.3.0".to_vec(),
            0o644,
        ),
        (
            format!("{top}setup/helixsr_setup.py"),
            SCRIPT.to_vec(),
            0o755,
        ),
        (format!("{top}setup/helixsr_bridge.py"), Vec::new(), 0o644),
    ];
    if vulkan {
        files.push((
            format!("{top}setup/lib/setup_vk_shaders.py"),
            Vec::new(),
            0o644,
        ));
    }
    if preset_k {
        files.push((
            format!("{top}setup/preset-k/helixsr.dll"),
            b"MZ preset K".to_vec(),
            0o644,
        ));
    }
    zip_of(&files)
}

fn zip_of(files: &[(String, Vec<u8>, u32)]) -> Vec<u8> {
    let entries: Vec<(&str, &[u8], u32)> = files
        .iter()
        .map(|(n, d, m)| (n.as_str(), d.as_slice(), *m))
        .collect();
    make_zip(&entries)
}

// ---- the stand-in GitHub ------------------------------------------------------------------

const API: &str = "https://api.github.com/repos/lonewolf0622/HelixSR/releases?per_page=10";

struct FilesOpener(HashMap<String, Vec<u8>>);

impl Opener for FilesOpener {
    fn open(&self, url: &str) -> Result<Box<dyn Read>, FetchError> {
        let name = url.rsplit('/').next().unwrap_or_default();
        match self.0.get(name) {
            Some(body) => Ok(Box::new(Cursor::new(body.clone()))),
            None => Err(FetchError::Http(format!("404 {url}"))),
        }
    }
}

#[derive(Default)]
struct World {
    files: HashMap<String, Vec<u8>>,
    /// Release entries of the API listing, newest first.
    listing: Vec<serde_json::Value>,
}

impl World {
    fn publish(&mut self, version: &str, zip: Vec<u8>, prerelease: bool) {
        let name = format!("HelixSR-{version}.zip");
        let entry = serde_json::json!({
            "tag_name": format!("v{version}"),
            "draft": false,
            "prerelease": prerelease,
            "assets": [{
                "name": name,
                "digest": format!("sha256:{}", sha_hex(&zip)),
                "size": zip.len(),
                "browser_download_url": format!("https://example.invalid/{name}"),
            }],
        });
        self.files.insert(name, zip);
        self.listing.insert(0, entry);
    }

    fn fetcher(&self) -> impl Fn(&str) -> Result<String, FetchError> + '_ {
        move |url| {
            if url == API {
                Ok(serde_json::Value::Array(self.listing.clone()).to_string())
            } else {
                Err(FetchError::Http(format!("404 {url}")))
            }
        }
    }

    fn opener(&self) -> FilesOpener {
        FilesOpener(self.files.clone())
    }

    fn latest(&self) -> HelixRelease {
        hxsetup::latest_release(&self.fetcher(), None).unwrap()
    }
}

// ---- the stand-in for HelixSR's build program -----------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// HelixSR 2.0's build program.
    V2,
    /// HelixSR 3.0's: HLX FSR 4 built with the compilers passed, no frame generation.
    V3,
    /// HelixSR 3.3's: HLX FSR 4 comes built; `--vulkan`, `--preset-k`.
    V33,
    /// A setup that builds nothing and exits 1.
    Broken,
}

fn footer_network() -> Vec<u8> {
    let mut data = vec![b'W'; 16];
    data.extend_from_slice(b"HXSRNET1");
    for field in [8u64, 8, 1] {
        data.extend_from_slice(&field.to_le_bytes());
    }
    data
}

fn footer_hlx() -> Vec<u8> {
    let mut data = vec![b'D'; 8];
    data.extend_from_slice(b"HLXFSR4D");
    for field in [8u64, 1] {
        data.extend_from_slice(&field.to_le_bytes());
    }
    data
}

fn append(path: &Path, data: &[u8]) {
    let mut all = fs::read(path).unwrap();
    all.extend_from_slice(data);
    fs::write(path, all).unwrap();
}

/// What the scripted probes (`python -c ...`) and `pip` answer.
#[derive(Default)]
struct Scripted {
    /// Pythons whose probe succeeds.
    good_pythons: Vec<String>,
    /// A successful `pip install` makes this Python pass its probe.
    pip_fixes: Option<String>,
    pip_fails: bool,
}

struct FakeRunner {
    kind: Kind,
    scripted: RefCell<Scripted>,
    /// Every command line run.
    argvs: RefCell<Vec<Vec<String>>>,
    /// The arguments (after the python) of every build run.
    builds: RefCell<Vec<String>>,
    cwds: RefCell<Vec<Option<PathBuf>>>,
}

fn out(code: i32, stdout: &str) -> RunOutput {
    RunOutput {
        code: Some(code),
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

impl FakeRunner {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            scripted: RefCell::default(),
            argvs: RefCell::default(),
            builds: RefCell::default(),
            cwds: RefCell::default(),
        }
    }

    fn builds(&self) -> Vec<String> {
        self.builds.borrow().clone()
    }

    fn status_text(&self, folder: &Path, target: &Path) -> String {
        match self.kind {
            Kind::V2 => {
                let net = helixsr::has_network(&target.join("amd_fidelityfx_dx12.dll"));
                let fg = target.join("fg-built").exists();
                format!("network={} fg={}\n", u8::from(net), u8::from(fg))
            }
            Kind::V3 | Kind::V33 => {
                let net = helixsr::has_network(&folder.join("HelixSR/helixsr.dll"));
                let hlx =
                    helixsr::hlx_built(&folder.join("HLX-FSR4/amd_fidelityfx_upscaler_dx12.dll"));
                format!("network={} fg=0 hlx={} k=0\n", u8::from(net), u8::from(hlx))
            }
            Kind::Broken => "no idea\n".to_string(),
        }
    }

    fn build(&self, target: &Path, flags: &[String], on_line: &mut dyn FnMut(&str)) -> i32 {
        let has = |flag: &str| flags.iter().any(|f| f == flag);
        assert!(has("--yes") && has("--dxc"), "{flags:?}");
        if self.kind == Kind::Broken {
            on_line("[helixsr-setup] the DLSS download failed");
            return 1;
        }
        let progress = |on_line: &mut dyn FnMut(&str)| {
            for p in [0usize, 50, 100] {
                on_line(&format!(
                    "[helixsr-setup] [{}{}] {p:4}%  0:01  network kernels",
                    "#".repeat(p / 5),
                    "-".repeat(20 - p / 5)
                ));
            }
        };
        match self.kind {
            Kind::V2 => {
                let folder = target.parent().unwrap();
                let dll = target.join("amd_fidelityfx_dx12.dll");
                progress(on_line);
                if !has("--fg-only") {
                    append(&dll, &footer_network());
                }
                if folder.join("fg-ok").exists() {
                    fs::write(target.join("fg-built"), "1").unwrap();
                    return 0;
                }
                on_line(
                    "[helixsr-setup] frame generation: NVIDIA's NGX core could not be unpacked",
                );
                3
            }
            Kind::V3 => {
                for key in ["--dxc-dir", "--dxc2609-dir", "--wine", "--wineprefix"] {
                    assert!(has(key), "{key} missing: {flags:?}");
                }
                let dll = target.join("HelixSR/helixsr.dll");
                let hlx = target.join("HLX-FSR4/amd_fidelityfx_upscaler_dx12.dll");
                if !has("--fg-only") {
                    append(&dll, &footer_network());
                }
                if target.join("hlx-ok").exists() {
                    append(&hlx, &footer_hlx());
                    return 0;
                }
                on_line(
                    "[helixsr-setup] HLX FSR 4 was not built: AMD's driver package could not be read",
                );
                4
            }
            Kind::V33 => {
                assert!(!(has("--fg-only") && has("--vulkan")), "{flags:?}");
                let dll = target.join("HelixSR/helixsr.dll");
                if !has("--fg-only") {
                    let mut data = fs::read(&dll).unwrap();
                    if helixsr::has_network(&dll) {
                        data.truncate(data.len() - 48); // an earlier network is replaced
                    }
                    data.extend_from_slice(&footer_network());
                    fs::write(&dll, data).unwrap();
                    let vulkan = has("--vulkan");
                    if vulkan && target.join("vk-fail").exists() {
                        on_line("[helixsr-setup] Vulkan shaders: the compiler ran out of memory");
                        return 1;
                    }
                    let record = format!("{{\"shaders\": 2, \"vulkan\": {vulkan}}}");
                    fs::write(target.join("helixsr_setup.json"), record).unwrap();
                }
                if has("--preset-k") {
                    if target.join("k-fail").exists() {
                        on_line("[helixsr-setup] Preset K: not built, its kernels did not compile");
                        return 5;
                    }
                    for name in [
                        "helixsr.dll",
                        "helixsr_modelk_kernels.pak",
                        "helixsr_modelk_weights.bin",
                        "helixsr.ini",
                    ] {
                        write(target.join("HelixSR/k").join(name), b"k");
                    }
                }
                0
            }
            Kind::Broken => 1,
        }
    }
}

impl Runner for FakeRunner {
    fn run(&self, spec: &RunSpec, on_line: &mut dyn FnMut(&str)) -> Result<RunOutput, RunError> {
        self.argvs.borrow_mut().push(spec.argv.clone());
        self.cwds.borrow_mut().push(spec.cwd.clone());
        let argv = &spec.argv;
        if let Some(at) = argv
            .iter()
            .position(|a| a.ends_with("setup/helixsr_setup.py"))
        {
            let target = PathBuf::from(&argv[at + 1]);
            let flags = argv[at + 2..].to_vec();
            let folder = PathBuf::from(&argv[at])
                .parent()
                .and_then(Path::parent)
                .unwrap()
                .to_path_buf();
            if flags.iter().any(|f| f == "--status") {
                return Ok(out(0, &self.status_text(&folder, &target)));
            }
            self.builds.borrow_mut().push(argv[at + 1..].join(" "));
            let code = self.build(&target, &flags, on_line);
            return Ok(out(code, ""));
        }
        let python = argv[0].clone();
        let mut scripted = self.scripted.borrow_mut();
        if argv.get(1).map(String::as_str) == Some("-c") {
            let ok = scripted.good_pythons.contains(&python);
            return Ok(out(i32::from(!ok), ""));
        }
        if argv.get(1..4) == Some(&["-m".to_string(), "pip".to_string(), "install".to_string()]) {
            if scripted.pip_fails {
                return Ok(RunOutput {
                    code: Some(1),
                    stdout: String::new(),
                    stderr: "ERROR: no matching distribution for numpy".to_string(),
                });
            }
            if let Some(fixed) = scripted.pip_fixes.clone() {
                scripted.good_pythons.push(fixed);
            }
            return Ok(out(0, ""));
        }
        Ok(out(127, ""))
    }
}

// ---- the flow the app runs: release, tools, build, old versions ---------------------------

struct Setup {
    tmp: TestDir,
    world: World,
}

impl Setup {
    fn new() -> Self {
        Self {
            tmp: TestDir::new(),
            world: World::default(),
        }
    }

    fn root(&self) -> PathBuf {
        self.tmp.join("data/fg-scaler-assistant/helixsr")
    }

    fn tools(&self, with_2609: bool) -> Tools {
        Tools::new(ToolDirs::new(self.tmp.join("tools")), "python3").with_build(BuildTools {
            wine: "/bin/true".to_string(),
            dxc: PathBuf::from("/bin/true"),
            dxc_dir: self.tmp.join("dxc/bin/x64"),
            dxc2609_dir: with_2609.then(|| self.tmp.join("dxc2609")),
        })
    }

    /// What the Python's `install()` did: the release (the newest, or `version`), the build,
    /// the older versions removed.
    fn run(
        &self,
        runner: &FakeRunner,
        version: Option<&str>,
        options: &BuildOptions,
        progress: &mut dyn FnMut(&Progress),
    ) -> Result<(PathBuf, BuildReport), SetupError> {
        self.run_with(&self.tools(true), runner, version, options, progress)
    }

    fn run_with(
        &self,
        tools: &Tools,
        runner: &FakeRunner,
        version: Option<&str>,
        options: &BuildOptions,
        progress: &mut dyn FnMut(&Progress),
    ) -> Result<(PathBuf, BuildReport), SetupError> {
        let fetcher = self.world.fetcher();
        let release = match version {
            Some(v) => hxsetup::find_release(&fetcher, v, None)?,
            None => hxsetup::latest_release(&fetcher, None)?,
        };
        let folder = hxsetup::install(&release, &self.root(), &self.world.opener(), progress)?;
        let report = hxsetup::build(&folder, options, tools, runner, progress)?;
        hxsetup::prune_older(&self.root(), &folder);
        Ok((folder, report))
    }
}

fn consent() -> BuildOptions {
    BuildOptions {
        consent_third_party_downloads: true,
        ..BuildOptions::default()
    }
}

fn quiet() -> impl FnMut(&Progress) {
    |_: &Progress| {}
}

// ---- release selection ---------------------------------------------------------------------

#[test]
fn newest_stable_release_2_or_newer() {
    let mut world = World::default();
    world.publish("1.9.3", release_zip_v2("1.9.3", true), false);
    world.publish("2.0.0", release_zip_v2("2.0.0", true), false);
    world.publish("2.1.0", release_zip_v2("2.1.0", true), true);
    // no digest: skipped
    world.listing.push(serde_json::json!({
        "draft": false, "prerelease": false, "tag_name": "v2.5.0",
        "assets": [{"name": "HelixSR-2.5.0.zip", "size": 1, "browser_download_url": "x"}],
    }));
    // a draft is skipped as well
    world.listing.push(serde_json::json!({
        "draft": true, "prerelease": false, "tag_name": "v2.6.0",
        "assets": [{"name": "HelixSR-2.6.0.zip", "size": 1, "browser_download_url": "x",
                    "digest": format!("sha256:{}", "a".repeat(64))}],
    }));
    assert_eq!(world.latest().version, "2.0.0");
    let listed = hxsetup::list_releases(&world.fetcher(), None).unwrap();
    assert_eq!(
        listed
            .iter()
            .map(|r| r.version.as_str())
            .collect::<Vec<_>>(),
        ["2.0.0"]
    );

    let mut only_old = World::default();
    only_old.publish("1.9.3", release_zip_v2("1.9.3", true), false);
    assert!(matches!(
        hxsetup::latest_release(&only_old.fetcher(), None),
        Err(SetupError::NoRelease)
    ));
}

#[test]
fn release_fields_and_other_assets() {
    let mut world = World::default();
    let zip = release_zip_v2("2.0.0", true);
    world.publish("2.0.0", zip.clone(), false);
    // other assets of the release are not HelixSR-X.Y.Z.zip
    let mut extra = world.listing[0].clone();
    extra["assets"] = serde_json::json!([
        {"name": "HelixSR-Scaler-1.0.6.zip", "size": 5, "browser_download_url": "y",
         "digest": format!("sha256:{}", "b".repeat(64))},
        {"name": "HelixSR-2.0.zip", "size": 5, "browser_download_url": "y",
         "digest": format!("sha256:{}", "b".repeat(64))},
    ]);
    world.listing.insert(0, extra);
    let listed = hxsetup::list_releases(&world.fetcher(), None).unwrap();
    assert_eq!(listed.len(), 1);
    let release = &listed[0];
    assert_eq!(release.url, "https://example.invalid/HelixSR-2.0.0.zip");
    assert_eq!(release.sha256, sha_hex(&zip));
    assert_eq!(release.size, zip.len() as u64);
}

#[test]
fn unverified_releases_are_flagged_not_hidden() {
    let mut world = World::default();
    world.publish("2.0.0", release_zip_v2("2.0.0", true), false);
    world.publish("3.3.0", release_zip_v33("3.3.0", true, true), false);
    world.publish("3.4.1", release_zip_v33("3.4.1", true, true), false);
    let flags = |recommended: Option<&str>| {
        hxsetup::list_releases(&world.fetcher(), recommended)
            .unwrap()
            .into_iter()
            .map(|r| (r.version, r.unverified))
            .collect::<Vec<_>>()
    };
    let pair = |v: &str, f: bool| (v.to_string(), f);
    assert_eq!(
        flags(Some("3.3.0")),
        [
            pair("3.4.1", true),
            pair("3.3.0", false),
            pair("2.0.0", false)
        ]
    );
    assert_eq!(
        flags(Some("2.0.0")),
        [
            pair("3.4.1", true),
            pair("3.3.0", true),
            pair("2.0.0", false)
        ]
    );
    assert!(flags(None).iter().all(|(_, unverified)| !unverified));
    assert!(
        flags(Some("junk"))
            .iter()
            .all(|(_, unverified)| !unverified)
    );
    assert!(
        hxsetup::find_release(&world.fetcher(), "3.4.1", Some("3.3.0"))
            .unwrap()
            .unverified
    );
}

#[test]
fn version_can_be_picked() {
    let mut setup = Setup::new();
    setup
        .world
        .publish("2.0.0", release_zip_v2("2.0.0", true), false);
    setup
        .world
        .publish("3.3.0", release_zip_v33("3.3.0", true, true), false);
    let releases = hxsetup::list_releases(&setup.world.fetcher(), None).unwrap();
    assert_eq!(
        releases
            .iter()
            .map(|r| r.version.as_str())
            .collect::<Vec<_>>(),
        ["3.3.0", "2.0.0"]
    );
    assert_eq!(
        (releases[0].offers_preset_k(), releases[0].offers_vulkan()),
        (true, true)
    );
    assert_eq!(
        (releases[1].offers_preset_k(), releases[1].offers_vulkan()),
        (false, false)
    );

    let runner = FakeRunner::new(Kind::V2);
    let (folder, _) = setup
        .run(&runner, Some("2.0.0"), &consent(), &mut quiet())
        .unwrap();
    assert_eq!(
        helixsr::inspect(&folder).unwrap().version.as_deref(),
        Some("2.0.0")
    );
    assert!(matches!(
        setup.run(&runner, Some("9.9.9"), &consent(), &mut quiet()),
        Err(SetupError::UnknownVersion(v)) if v == "9.9.9"
    ));
}

// ---- download and unpack -------------------------------------------------------------------

#[test]
fn install_builds_and_uses_it() {
    let mut setup = Setup::new();
    setup
        .world
        .publish("2.0.0", release_zip_v2("2.0.0", true), false);
    let runner = FakeRunner::new(Kind::V2);
    let mut seen: Vec<Progress> = Vec::new();
    let (folder, report) = setup
        .run(&runner, None, &consent(), &mut |p| seen.push(p.clone()))
        .unwrap();
    let inspected = helixsr::inspect(&folder).unwrap();
    assert!(inspected.ready() && inspected.modern());
    assert_eq!(inspected.layout, Layout::Modern);
    assert_eq!(folder, setup.root().join("HelixSR-2.0.0"));
    assert_eq!(report.outcome, BuildOutcome::Built);
    assert!(report.status.network && report.status.fg && report.fg_offered);
    assert_eq!(report.status.hlx, None);
    assert_eq!((report.vulkan, report.preset_k), (None, None));

    // progress: the download, then the build's percent lines (HelixSR's own words kept)
    assert_eq!(seen[0].stage, Stage::Release);
    let size = seen[0].total;
    assert!(
        seen.iter()
            .any(|p| p.stage == Stage::Release && p.done == Some(size))
    );
    assert!(seen.contains(&Progress {
        stage: Stage::Build,
        done: Some(50),
        total: 100,
        text: "network kernels".to_string(),
    }));
    assert_eq!(seen.last().map(|p| p.stage), Some(Stage::Done));

    // the setup is run unchanged, with the Python's arguments, in the release folder
    let builds = runner.builds();
    assert_eq!(builds.len(), 1);
    let target = folder.join("HelixSR-fsrfg");
    assert_eq!(
        builds[0],
        format!("{} --dxc /bin/true --yes", target.display())
    );
    assert!(!builds[0].contains("--fg-only"));
    let build_argv = runner
        .argvs
        .borrow()
        .iter()
        .find(|a| a.iter().any(|x| x == "--yes"))
        .unwrap()
        .clone();
    let tmp = setup.tmp.join("tools/tmp");
    assert_eq!(
        build_argv[..build_argv.len() - 4],
        [
            "env",
            "-u",
            "PYTHONHOME",
            "-u",
            "PYTHONPATH",
            "-u",
            "LD_LIBRARY_PATH",
            "-u",
            "LD_PRELOAD",
            "PYTHONDONTWRITEBYTECODE=1",
            &format!("TMPDIR={}", tmp.display()),
            "python3",
            &folder.join("setup/helixsr_setup.py").display().to_string(),
        ][..]
    );
    assert!(
        runner
            .cwds
            .borrow()
            .iter()
            .all(|c| c.as_deref() == Some(folder.as_path()))
    );
    // the build's wine prefix and temp folder are removed afterwards
    assert!(!setup.tmp.join("tools/tmp").exists() && !setup.tmp.join("tools/wineprefix").exists());

    // again: nothing to download or build
    let (again, report) = setup.run(&runner, None, &consent(), &mut quiet()).unwrap();
    assert_eq!(again, folder);
    assert_eq!(report.outcome, BuildOutcome::UpToDate);
    assert_eq!(runner.builds().len(), 1);

    // found again by the search for HelixSR folders
    let roots = [SearchRoot {
        path: setup.root(),
        depth: 1,
    }];
    let found = helixsr::find_candidates(&roots);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, folder.canonicalize().unwrap());
}

#[test]
fn install_keeps_execute_bits_and_an_existing_release() {
    let mut setup = Setup::new();
    setup
        .world
        .publish("2.0.0", release_zip_v2("2.0.0", true), false);
    let release = setup.world.latest();
    let folder =
        hxsetup::install(&release, &setup.root(), &setup.world.opener(), &mut quiet()).unwrap();
    let mode = |name: &str| {
        fs::metadata(folder.join(name))
            .unwrap()
            .permissions()
            .mode()
    };
    assert_ne!(mode("helixsr-setup.sh") & 0o111, 0);
    assert_ne!(mode("setup/helixsr_setup.py") & 0o111, 0);
    assert_eq!(mode("setup/helixsr_bridge.py") & 0o111, 0);
    assert!(hxsetup::is_release(&folder));
    // no staging folder is left behind
    let names: Vec<String> = fs::read_dir(setup.root())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["HelixSR-2.0.0"]);
    // an existing release is kept: nothing is downloaded
    let nothing = FilesOpener(HashMap::new());
    let kept = hxsetup::install(&release, &setup.root(), &nothing, &mut quiet()).unwrap();
    assert_eq!(kept, folder);
}

#[test]
fn checksum_and_unsafe_paths() {
    let mut setup = Setup::new();
    setup
        .world
        .publish("2.0.0", release_zip_v2("2.0.0", true), false);
    let release = setup.world.latest();

    // longer than listed: refused
    let mut longer = setup.world.files.clone();
    longer.get_mut("HelixSR-2.0.0.zip").unwrap().push(b'x');
    assert!(matches!(
        hxsetup::install(&release, &setup.root(), &FilesOpener(longer), &mut quiet()),
        Err(SetupError::Download(FetchError::SizeMismatch { .. }))
    ));
    // same size, other bytes: the SHA-256 differs
    let mut flipped = setup.world.files.clone();
    flipped.get_mut("HelixSR-2.0.0.zip").unwrap()[100] ^= 0xFF;
    assert!(matches!(
        hxsetup::install(&release, &setup.root(), &FilesOpener(flipped), &mut quiet()),
        Err(SetupError::Download(FetchError::HashMismatch { .. }))
    ));
    // nothing is left behind, no folder was made
    assert!(!hxsetup::release_dir(&setup.root(), "2.0.0").exists());
    let leftovers: Vec<_> = fs::read_dir(setup.root()).unwrap().collect();
    assert!(leftovers.is_empty());

    // an unsafe path inside a correctly checksummed zip
    let evil = make_zip(&[
        ("HelixSR-2.0.0/setup/helixsr_setup.py", SCRIPT, 0o644),
        ("HelixSR-2.0.0/../../evil", b"x", 0o644),
    ]);
    let mut world = World::default();
    world.publish("2.0.0", evil, false);
    let release = world.latest();
    let result = hxsetup::install(&release, &setup.root(), &world.opener(), &mut quiet());
    assert!(matches!(result, Err(SetupError::Extract(_))), "{result:?}");
    assert!(!setup.tmp.join("data/fg-scaler-assistant/evil").exists());
    assert!(!hxsetup::release_dir(&setup.root(), "2.0.0").exists());
    assert!(fs::read_dir(setup.root()).unwrap().next().is_none());

    // an absolute path too
    let absolute = make_zip(&[("/tmp/evil", b"x", 0o644)]);
    let mut world = World::default();
    world.publish("2.0.0", absolute, false);
    let release = world.latest();
    assert!(matches!(
        hxsetup::install(&release, &setup.root(), &world.opener(), &mut quiet()),
        Err(SetupError::Extract(_))
    ));
}

#[test]
fn not_a_helixsr_release() {
    let mut setup = Setup::new();
    let zip = make_zip(&[("HelixSR-2.0.0/readme.txt", b"hello", 0o644)]);
    setup.world.publish("2.0.0", zip, false);
    let release = setup.world.latest();
    assert!(matches!(
        hxsetup::install(&release, &setup.root(), &setup.world.opener(), &mut quiet()),
        Err(SetupError::NotARelease(v)) if v == "2.0.0"
    ));
    assert!(!hxsetup::release_dir(&setup.root(), "2.0.0").exists());
    // a version that is not a folder-safe X.Y.Z never reaches the disk
    let bad = HelixRelease {
        version: "../../x".to_string(),
        url: String::new(),
        sha256: String::new(),
        size: 1,
        unverified: false,
    };
    assert!(matches!(
        hxsetup::install(&bad, &setup.root(), &setup.world.opener(), &mut quiet()),
        Err(SetupError::NotARelease(_))
    ));
}

// ---- rebuild conditions --------------------------------------------------------------------

#[test]
fn frame_generation_retried_alone_and_old_version_removed() {
    let mut setup = Setup::new();
    setup
        .world
        .publish("2.0.0", release_zip_v2("2.0.0", false), false);
    let runner = FakeRunner::new(Kind::V2);
    let mut seen = Vec::new();
    let (first, report) = setup
        .run(&runner, None, &consent(), &mut |p| seen.push(p.clone()))
        .unwrap();
    // the network is built, frame generation is not: said so, with HelixSR's last lines
    assert_eq!(report.outcome, BuildOutcome::Incomplete(Some(3)));
    assert!(report.status.network && !report.status.fg && report.fg_offered);
    assert!(
        report
            .lines
            .iter()
            .any(|l| l.contains("NGX core could not be unpacked"))
    );
    assert!(seen.iter().any(|p| p.done.is_none()
        && p.stage == Stage::Build
        && p.text == "frame generation: NVIDIA's NGX core could not be unpacked"));
    assert!(helixsr::inspect(&first).unwrap().ready());

    fs::write(first.join("fg-ok"), "").unwrap();
    let (_, report) = setup.run(&runner, None, &consent(), &mut quiet()).unwrap();
    assert_eq!(report.outcome, BuildOutcome::Built);
    assert!(runner.builds().last().unwrap().contains("--fg-only"));
    assert_eq!(runner.builds().len(), 2);

    // a newer release: built, and the older download removed
    setup
        .world
        .publish("2.0.1", release_zip_v2("2.0.1", true), false);
    let (second, _) = setup.run(&runner, None, &consent(), &mut quiet()).unwrap();
    assert_eq!(
        helixsr::inspect(&second).unwrap().version.as_deref(),
        Some("2.0.1")
    );
    assert!(!first.exists());
    assert!(second.exists());
}

#[test]
fn helixsr_3_builds_hlx_fsr4_without_frame_generation() {
    let mut setup = Setup::new();
    setup
        .world
        .publish("2.0.0", release_zip_v2("2.0.0", true), false);
    setup
        .world
        .publish("3.0.0", release_zip_v3("3.0.0", false), false);
    let runner = FakeRunner::new(Kind::V3);
    let (folder, report) = setup.run(&runner, None, &consent(), &mut quiet()).unwrap();
    let inspected = helixsr::inspect(&folder).unwrap();
    assert_eq!(inspected.version.as_deref(), Some("3.0.0"));
    assert_eq!(inspected.layout, Layout::Ngx);
    assert!(inspected.network_built && !inspected.hlx_built);
    assert_eq!(report.outcome, BuildOutcome::HlxNotBuilt);
    assert!(!report.fg_offered); // 3.0 has no frame generation
    assert_eq!(report.status.hlx, Some(false));
    assert!(
        report
            .lines
            .iter()
            .any(|l| l.contains("AMD's driver package could not be read"))
    );
    // the 3.x setup gets the release root, the compilers and Wine as helixsr-setup.sh passes them
    let call = &runner.builds()[0];
    assert!(call.starts_with(&folder.display().to_string()));
    assert!(call.contains(&format!(
        "--dxc-dir {}",
        setup.tmp.join("dxc/bin/x64").display()
    )));
    assert!(call.contains(&format!(
        "--dxc2609-dir {}",
        setup.tmp.join("dxc2609").display()
    )));
    assert!(call.contains("--wine /bin/true"));
    assert!(call.contains(&format!(
        "--wineprefix {}",
        setup.tmp.join("tools/wineprefix").display()
    )));
    assert!(call.ends_with("/tools/wineprefix") || call.contains("--wineprefix"));
    assert!(!call.contains("--vulkan")); // only 3.3 and newer build them
    // the older 2.0.0 was never downloaded: 3.0.0 is the newest

    // again: only HLX FSR 4 is retried
    fs::write(folder.join("hlx-ok"), "").unwrap();
    let (_, report) = setup.run(&runner, None, &consent(), &mut quiet()).unwrap();
    assert!(runner.builds().last().unwrap().contains("--fg-only"));
    assert_eq!(report.outcome, BuildOutcome::Built);
    assert_eq!(report.status.hlx, Some(true));
    assert!(helixsr::inspect(&folder).unwrap().hlx_built);

    // built: nothing more to do
    let (_, report) = setup.run(&runner, None, &consent(), &mut quiet()).unwrap();
    assert_eq!(report.outcome, BuildOutcome::UpToDate);
    assert_eq!(runner.builds().len(), 2);
}

#[test]
fn helixsr_3_3_hlx_fsr4_comes_built() {
    // no HLX FSR 4 builder in the release: only the network is built, without DXC 1.9.2609
    // (the tools carry none) and without the compiler options for HLX FSR 4
    let mut setup = Setup::new();
    setup
        .world
        .publish("3.3.0", release_zip_v33("3.3.0", false, false), false);
    let runner = FakeRunner::new(Kind::V33);
    let tools = setup.tools(false);
    let (folder, report) = setup
        .run_with(&tools, &runner, None, &consent(), &mut quiet())
        .unwrap();
    let inspected = helixsr::inspect(&folder).unwrap();
    assert_eq!(inspected.version.as_deref(), Some("3.3.0"));
    assert!(inspected.network_built && inspected.hlx_built && inspected.ready());
    assert!(!hxsetup::has_hlx(&folder));
    assert_eq!(report.outcome, BuildOutcome::Built);
    assert_eq!(report.status.hlx, None);
    assert_eq!(runner.builds().len(), 1);
    assert!(!runner.builds()[0].contains("--dxc2609-dir"));
    assert!(!runner.builds()[0].contains("--wine"));
    let (_, report) = setup
        .run_with(&tools, &runner, None, &consent(), &mut quiet())
        .unwrap();
    assert_eq!(report.outcome, BuildOutcome::UpToDate);
    assert_eq!(runner.builds().len(), 1);
}

#[test]
fn helixsr_3_3_builds_vulkan_kernels_when_ticked() {
    let mut setup = Setup::new();
    setup
        .world
        .publish("3.3.0", release_zip_v33("3.3.0", true, true), false);
    let runner = FakeRunner::new(Kind::V33);
    let (folder, report) = setup.run(&runner, None, &consent(), &mut quiet()).unwrap();
    assert!(!runner.builds()[0].contains("--vulkan"));
    assert_eq!(report.vulkan, None);
    assert!(!hxsetup::vulkan_built(&folder));

    let vulkan = BuildOptions {
        vulkan: true,
        ..consent()
    };
    let (_, report) = setup.run(&runner, None, &vulkan, &mut quiet()).unwrap();
    let inspected = helixsr::inspect(&folder).unwrap();
    assert!(inspected.ready() && inspected.network_built);
    assert_eq!(report.outcome, BuildOutcome::Built);
    assert_eq!(report.vulkan, Some(true));
    assert_eq!(runner.builds().len(), 2);
    assert!(runner.builds()[1].contains("--vulkan"));
    assert!(!runner.builds()[1].contains("--fg-only"));
    assert!(hxsetup::vulkan_built(&folder) && inspected.vulkan_option);

    // built with them: nothing to do; not ticked: what is built stays
    setup.run(&runner, None, &vulkan, &mut quiet()).unwrap();
    setup.run(&runner, None, &consent(), &mut quiet()).unwrap();
    assert_eq!(runner.builds().len(), 2);
    assert!(hxsetup::vulkan_built(&folder));
}

#[test]
fn helixsr_3_3_network_without_vulkan_is_built_again() {
    // built earlier without the Vulkan kernels: built again with them, not only the parts
    // after the network (--fg-only)
    let mut setup = Setup::new();
    setup
        .world
        .publish("3.3.0", release_zip_v33("3.3.0", true, true), false);
    let runner = FakeRunner::new(Kind::V33);
    let release = setup.world.latest();
    let folder =
        hxsetup::install(&release, &setup.root(), &setup.world.opener(), &mut quiet()).unwrap();
    fs::write(folder.join("vk-fail"), "").unwrap();
    hxsetup::build(
        &folder,
        &consent(),
        &setup.tools(true),
        &runner,
        &mut quiet(),
    )
    .unwrap(); // no --vulkan
    assert!(!hxsetup::vulkan_built(&folder));

    let vulkan = BuildOptions {
        vulkan: true,
        ..consent()
    };
    let (_, report) = setup.run(&runner, None, &vulkan, &mut quiet()).unwrap();
    // the Vulkan step failed: said so, and the earlier network still works
    assert_eq!(report.outcome, BuildOutcome::Incomplete(Some(1)));
    assert_eq!(report.vulkan, Some(false));
    assert!(report.lines.iter().any(|l| l.contains("ran out of memory")));
    assert!(helixsr::inspect(&folder).unwrap().ready());

    fs::remove_file(folder.join("vk-fail")).unwrap();
    let (_, report) = setup.run(&runner, None, &vulkan, &mut quiet()).unwrap();
    assert_eq!(report.vulkan, Some(true));
    let calls = runner.builds();
    assert_eq!(calls.len(), 3);
    assert!(!calls[0].contains("--vulkan"));
    assert!(
        calls[1..]
            .iter()
            .all(|c| c.contains("--vulkan") && !c.contains("--fg-only"))
    );
}

#[test]
fn preset_k_only_when_ticked() {
    // a full build gets --preset-k, a network built before gets Preset K alone (--fg-only);
    // a failure (exit code 5) is reported
    let mut setup = Setup::new();
    setup
        .world
        .publish("3.3.0", release_zip_v33("3.3.0", true, true), false);
    let runner = FakeRunner::new(Kind::V33);
    let (folder, report) = setup.run(&runner, None, &consent(), &mut quiet()).unwrap();
    assert!(!runner.builds()[0].contains("--preset-k"));
    assert_eq!(report.preset_k, None);

    let preset_k = BuildOptions {
        preset_k: true,
        ..consent()
    };
    fs::write(folder.join("k-fail"), "").unwrap();
    let (_, report) = setup.run(&runner, None, &preset_k, &mut quiet()).unwrap();
    assert_eq!(report.outcome, BuildOutcome::PresetKNotBuilt);
    assert_eq!(report.preset_k, Some(false));
    assert!(report.lines.iter().any(|l| l.contains("did not compile")));
    assert!(report.status.network);

    fs::remove_file(folder.join("k-fail")).unwrap();
    let (_, report) = setup.run(&runner, None, &preset_k, &mut quiet()).unwrap();
    assert_eq!(report.outcome, BuildOutcome::Built);
    assert_eq!(report.preset_k, Some(true));
    assert!(hxsetup::preset_k_built(&folder));
    assert!(helixsr::inspect(&folder).unwrap().preset_k.built);
    let calls = runner.builds();
    assert_eq!(calls.len(), 3);
    assert!(
        calls[1..]
            .iter()
            .all(|c| c.contains("--fg-only") && c.contains("--preset-k"))
    );
    // built: nothing to do
    let (_, report) = setup.run(&runner, None, &preset_k, &mut quiet()).unwrap();
    assert_eq!(report.outcome, BuildOutcome::UpToDate);
    assert_eq!(runner.builds().len(), 3);
}

#[test]
fn both_options_in_one_full_build() {
    let mut setup = Setup::new();
    setup
        .world
        .publish("3.3.0", release_zip_v33("3.3.0", true, true), false);
    let runner = FakeRunner::new(Kind::V33);
    let both = BuildOptions {
        preset_k: true,
        vulkan: true,
        consent_third_party_downloads: true,
    };
    let (_, report) = setup.run(&runner, None, &both, &mut quiet()).unwrap();
    let calls = runner.builds();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].contains("--vulkan") && calls[0].contains("--preset-k"));
    assert!(!calls[0].contains("--fg-only"));
    assert_eq!((report.vulkan, report.preset_k), (Some(true), Some(true)));
}

#[test]
fn options_ignored_where_the_release_cannot() {
    // 3.3.0 without the Vulkan step and without Preset K (as 3.2.0): nothing extra is asked
    let mut setup = Setup::new();
    setup
        .world
        .publish("3.3.0", release_zip_v33("3.3.0", false, false), false);
    let runner = FakeRunner::new(Kind::V33);
    let both = BuildOptions {
        preset_k: true,
        vulkan: true,
        consent_third_party_downloads: true,
    };
    let (_, report) = setup.run(&runner, None, &both, &mut quiet()).unwrap();
    let call = &runner.builds()[0];
    assert!(!call.contains("--vulkan") && !call.contains("--preset-k"));
    assert_eq!((report.vulkan, report.preset_k), (None, None));
    assert_eq!(report.outcome, BuildOutcome::Built);
}

#[test]
fn plan_follows_the_rebuild_conditions() {
    let tmp = TestDir::new();
    let status = |network, fg, hlx| hxsetup::Status { network, fg, hlx };
    let options = BuildOptions::default();
    // 2.0 with frame generation
    let v2 = tmp.join("v2");
    write(v2.join("setup/fg/fg_setup.py"), "");
    assert!(hxsetup::plan_build(&v2, &options, &status(true, true, None)).is_none());
    let plan = hxsetup::plan_build(&v2, &options, &status(true, false, None)).unwrap();
    assert!(plan.fg_only && !plan.hlx_compilers);
    let plan = hxsetup::plan_build(&v2, &options, &status(false, false, None)).unwrap();
    assert!(!plan.fg_only);
    // 3.0 with HLX FSR 4
    let v3 = tmp.join("v3");
    mkdir(v3.join("setup/hlxfsr4"));
    assert!(hxsetup::plan_build(&v3, &options, &status(true, false, Some(true))).is_none());
    let plan = hxsetup::plan_build(&v3, &options, &status(true, false, Some(false))).unwrap();
    assert!(plan.fg_only && plan.hlx_compilers);
    // 3.3: Vulkan and Preset K, asked for
    let v33 = tmp.join("v33");
    write(v33.join("setup/lib/setup_vk_shaders.py"), "");
    write(v33.join("setup/preset-k/helixsr.dll"), "");
    let both = BuildOptions {
        vulkan: true,
        preset_k: true,
        consent_third_party_downloads: true,
    };
    let plan = hxsetup::plan_build(&v33, &both, &status(true, false, None)).unwrap();
    assert!(!plan.fg_only && plan.vulkan && plan.preset_k && !plan.hlx_compilers);
    assert!(hxsetup::plan_build(&v33, &options, &status(true, false, None)).is_none());
    // a record that says "vulkan": true, and Preset K's files, satisfy the options
    write(v33.join("helixsr_setup.json"), "{\"vulkan\": true}");
    for name in [
        "helixsr.dll",
        "helixsr_modelk_kernels.pak",
        "helixsr_modelk_weights.bin",
    ] {
        write(v33.join("HelixSR/k").join(name), "k");
    }
    assert!(hxsetup::plan_build(&v33, &both, &status(true, false, None)).is_none());
    // a damaged record counts as not built
    write(v33.join("helixsr_setup.json"), "{not json");
    assert!(!hxsetup::vulkan_built(&v33));
}

// ---- consent, tools, failures --------------------------------------------------------------

#[test]
fn nothing_is_built_without_consent_or_tools() {
    let mut setup = Setup::new();
    setup
        .world
        .publish("3.0.0", release_zip_v3("3.0.0", true), false);
    let runner = FakeRunner::new(Kind::V3);
    let release = setup.world.latest();
    let folder =
        hxsetup::install(&release, &setup.root(), &setup.world.opener(), &mut quiet()).unwrap();

    // no consent flag: refused before the setup is started (only --status ran)
    let result = hxsetup::build(
        &folder,
        &BuildOptions::default(),
        &setup.tools(true),
        &runner,
        &mut quiet(),
    );
    assert!(matches!(result, Err(SetupError::ConsentRequired)));
    assert!(runner.builds().is_empty());
    assert!(!helixsr::inspect(&folder).unwrap().network_built);

    // no Wine / compilers prepared
    let bare = Tools::new(ToolDirs::new(setup.tmp.join("tools")), "python3");
    let result = hxsetup::build(&folder, &consent(), &bare, &runner, &mut quiet());
    assert!(matches!(result, Err(SetupError::BuildToolsMissing)));
    // a release that builds HLX FSR 4 needs DXC 1.9.2609 as well
    let result = hxsetup::build(
        &folder,
        &consent(),
        &setup.tools(false),
        &runner,
        &mut quiet(),
    );
    assert!(matches!(result, Err(SetupError::BuildToolsMissing)));
    assert!(runner.builds().is_empty());

    // with both: built; afterwards nothing is due, so neither consent nor tools are asked for
    hxsetup::build(
        &folder,
        &consent(),
        &setup.tools(true),
        &runner,
        &mut quiet(),
    )
    .unwrap();
    fs::write(folder.join("hlx-ok"), "").unwrap();
    hxsetup::build(
        &folder,
        &consent(),
        &setup.tools(true),
        &runner,
        &mut quiet(),
    )
    .unwrap();
    let report = hxsetup::build(
        &folder,
        &BuildOptions::default(),
        &bare,
        &runner,
        &mut quiet(),
    )
    .unwrap();
    assert_eq!(report.outcome, BuildOutcome::UpToDate);
}

#[test]
fn a_setup_that_builds_nothing_is_an_error() {
    let mut setup = Setup::new();
    setup
        .world
        .publish("3.3.0", release_zip_v33("3.3.0", true, true), false);
    let runner = FakeRunner::new(Kind::Broken);
    let result = setup.run(&runner, None, &consent(), &mut quiet());
    match result {
        Err(SetupError::NetworkNotBuilt { code, lines }) => {
            assert_eq!(code, Some(1));
            assert_eq!(lines, ["[helixsr-setup] the DLSS download failed"]);
        }
        other => panic!("{other:?}"),
    }
    // the build's temporary folders are gone even so
    assert!(!setup.tmp.join("tools/tmp").exists());
    // an unreadable --status counts as nothing built
    let folder = hxsetup::release_dir(&setup.root(), "3.3.0");
    let status = hxsetup::status(&folder, &setup.tools(true), &runner);
    assert_eq!(status, hxsetup::Status::default());
}

#[test]
fn a_run_that_times_out_is_an_error() {
    struct Slow;
    impl Runner for Slow {
        fn run(&self, spec: &RunSpec, _: &mut dyn FnMut(&str)) -> Result<RunOutput, RunError> {
            if spec.argv.iter().any(|a| a == "--status") {
                Ok(out(0, "network=0 fg=0 hlx=0\n"))
            } else {
                Err(RunError::Timeout)
            }
        }
    }
    let mut setup = Setup::new();
    setup
        .world
        .publish("3.3.0", release_zip_v33("3.3.0", false, false), false);
    let release = setup.world.latest();
    let folder =
        hxsetup::install(&release, &setup.root(), &setup.world.opener(), &mut quiet()).unwrap();
    let result = hxsetup::build(&folder, &consent(), &setup.tools(true), &Slow, &mut quiet());
    assert!(matches!(result, Err(SetupError::Run(RunError::Timeout))));
}

#[test]
fn status_parsing() {
    let mut setup = Setup::new();
    setup
        .world
        .publish("2.0.0", release_zip_v2("2.0.0", true), false);
    setup
        .world
        .publish("3.0.0", release_zip_v3("3.0.0", true), false);
    setup
        .world
        .publish("3.3.0", release_zip_v33("3.3.0", false, false), false);
    let v2 = hxsetup::install(
        &hxsetup::find_release(&setup.world.fetcher(), "2.0.0", None).unwrap(),
        &setup.root(),
        &setup.world.opener(),
        &mut quiet(),
    )
    .unwrap();
    let v3 = hxsetup::install(
        &hxsetup::find_release(&setup.world.fetcher(), "3.0.0", None).unwrap(),
        &setup.root(),
        &setup.world.opener(),
        &mut quiet(),
    )
    .unwrap();
    let v33 = hxsetup::install(
        &hxsetup::find_release(&setup.world.fetcher(), "3.3.0", None).unwrap(),
        &setup.root(),
        &setup.world.opener(),
        &mut quiet(),
    )
    .unwrap();
    struct Says(&'static str);
    impl Runner for Says {
        fn run(&self, _: &RunSpec, _: &mut dyn FnMut(&str)) -> Result<RunOutput, RunError> {
            Ok(out(0, self.0))
        }
    }
    let tools = setup.tools(true);
    let s = |folder: &Path, text| hxsetup::status(folder, &tools, &Says(text));
    let flags = |network, fg, hlx| hxsetup::Status { network, fg, hlx };
    assert_eq!(s(&v2, "network=1 fg=0\n"), flags(true, false, None));
    assert_eq!(
        s(&v2, "[note]\nnetwork=1 fg=1 hlx=1 k=0\n"),
        flags(true, true, None)
    );
    // hlx counts for releases that build HLX FSR 4 only
    assert_eq!(
        s(&v3, "network=1 fg=0 hlx=0 k=0\n"),
        flags(true, false, Some(false))
    );
    assert_eq!(
        s(&v3, "network=1 fg=0 hlx=1\n"),
        flags(true, false, Some(true))
    );
    assert_eq!(s(&v3, "network=1 fg=0\n"), flags(true, false, None));
    assert_eq!(
        s(&v33, "network=0 fg=0 hlx=1 k=0\n"),
        flags(false, false, None)
    );
    // not understood: nothing built
    assert_eq!(s(&v3, "network=maybe fg=1\n"), flags(false, false, None));
    assert_eq!(s(&v3, ""), flags(false, false, None));
    struct Fails;
    impl Runner for Fails {
        fn run(&self, _: &RunSpec, _: &mut dyn FnMut(&str)) -> Result<RunOutput, RunError> {
            Err(RunError::Timeout)
        }
    }
    assert_eq!(
        hxsetup::status(&v3, &tools, &Fails),
        flags(false, false, None)
    );
}

#[test]
fn only_helixsr_downloads_are_pruned() {
    let tmp = TestDir::new();
    let root = tmp.join("root");
    for name in [
        "HelixSR-1.0.0",
        "HelixSR-2.0.1",
        "HelixSR-3.3.0",
        "HelixSR-notes",
        "other",
    ] {
        write(root.join(name).join("file"), "x");
    }
    write(root.join("HelixSR-9.9.9"), "a file, not a folder");
    let removed = hxsetup::prune_older(&root, &root.join("HelixSR-3.3.0"));
    assert_eq!(
        removed,
        [root.join("HelixSR-1.0.0"), root.join("HelixSR-2.0.1")]
    );
    assert!(root.join("HelixSR-3.3.0").exists());
    assert!(root.join("HelixSR-notes").exists() && root.join("other").exists());
    assert!(root.join("HelixSR-9.9.9").exists());
    assert!(hxsetup::prune_older(&root.join("missing"), &root).is_empty());

    assert!(hxsetup::is_managed(&root.join("HelixSR-3.3.0"), &root));
    assert!(!hxsetup::is_managed(&root, &root));
    assert!(!hxsetup::is_managed(&tmp.join("elsewhere"), &root));
    assert!(!hxsetup::is_managed(
        &root.join("other"),
        &tmp.join("nothing")
    ));
}

// ---- toolchain: DXC ------------------------------------------------------------------------

fn dxc_asset(names: &[(&str, &[u8])]) -> (Asset, Vec<u8>) {
    let entries: Vec<(&str, &[u8], u32)> = names.iter().map(|(n, d)| (*n, *d, 0o644)).collect();
    let blob = make_zip(&entries);
    let asset = Asset {
        name: "dxc.zip".to_string(),
        url: "https://example.invalid/dxc.zip".to_string(),
        sha256: sha_hex(&blob),
        size: blob.len() as u64,
        archive: ArchiveKind::Zip,
        members: Vec::new(),
        when: None,
    };
    (asset, blob)
}

fn blob_opener(blob: &[u8]) -> FilesOpener {
    FilesOpener(HashMap::from([("dxc.zip".to_string(), blob.to_vec())]))
}

#[test]
fn dxc_wrapper_turns_paths_into_drive_z() {
    let tmp = TestDir::new();
    let dirs = ToolDirs::new(tmp.join("tools"));
    // Windows-style member names, as Microsoft's zip has them in the stand-in
    let (asset, blob) = dxc_asset(&[
        ("bin\\x64\\dxc.exe", b"MZ dxc"),
        ("bin\\x64\\dxcompiler.dll", b"MZ"),
        ("bin\\arm64\\dxc.exe", b"MZ arm"),
        ("lib/x64/dxc.lib", b"lib"),
    ]);
    let fake_wine = tmp.join("wine");
    write(
        &fake_wine,
        "#!/bin/sh\nshift\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done\n",
    );
    fs::set_permissions(&fake_wine, fs::Permissions::from_mode(0o755)).unwrap();
    let mut seen = Vec::new();
    let wrapper = toolchain::ensure_dxc(
        &dirs,
        &asset,
        fake_wine.to_str().unwrap(),
        &blob_opener(&blob),
        &mut |p| seen.push(p.clone()),
    )
    .unwrap();
    assert_eq!(wrapper, dirs.wrapper());
    assert_eq!(
        fs::metadata(&wrapper).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert!(seen.iter().all(|p| p.stage == Stage::Dxc) && !seen.is_empty());
    // only bin/x64 is kept
    assert_eq!(fs::read(dirs.dxc_bin().join("dxc.exe")).unwrap(), b"MZ dxc");
    assert!(dirs.dxc_bin().join("dxcompiler.dll").is_file());
    assert!(!dirs.dxc_dir().join("bin/arm64").exists() && !dirs.dxc_dir().join("lib").exists());

    let text = fs::read_to_string(&wrapper).unwrap();
    assert!(text.starts_with("#!/bin/sh\n# Microsoft's DXC through Proton / Wine: absolute Linux paths become Z:\\ paths\n"));
    assert!(
        text.contains("case \"$a\" in /*) a=\"Z:$(printf '%s' \"$a\" | tr / '\\\\')\" ;; esac\n")
    );
    assert!(text.ends_with(&format!(
        "WINEPREFIX='{}' WINEDEBUG=-all exec '{}' '{}' \"$@\"\n",
        dirs.wineprefix().display(),
        fake_wine.display(),
        dirs.dxc_bin().join("dxc.exe").display()
    )));

    let out = Command::new(&wrapper)
        .args(["-T", "cs_6_6", "-Fo", "/a b/c.dxil", "/x/y.hlsl"])
        .output()
        .unwrap();
    let lines: Vec<String> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    // the fake wine drops its first argument (dxc.exe)
    assert_eq!(
        lines,
        ["-T", "cs_6_6", "-Fo", "Z:\\a b\\c.dxil", "Z:\\x\\y.hlsl"]
    );

    // present already: nothing is downloaded again, the wrapper is written anew
    let nothing = FilesOpener(HashMap::new());
    let again =
        toolchain::ensure_dxc(&dirs, &asset, "/usr/bin/wine", &nothing, &mut |_| {}).unwrap();
    assert_eq!(again, wrapper);
    assert!(
        fs::read_to_string(&wrapper)
            .unwrap()
            .contains("exec '/usr/bin/wine'")
    );
    // another download of the same component (new checksum) replaces the folder
    let (newer, newer_blob) = dxc_asset(&[("bin/x64/dxc.exe", b"MZ newer")]);
    toolchain::ensure_dxc(
        &dirs,
        &newer,
        "/usr/bin/wine",
        &blob_opener(&newer_blob),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(
        fs::read(dirs.dxc_bin().join("dxc.exe")).unwrap(),
        b"MZ newer"
    );
    assert!(!dirs.dxc_bin().join("dxcompiler.dll").exists());
}

#[test]
fn second_compiler_download_is_checked() {
    let (asset, blob) = dxc_asset(&[
        ("bin\\x64\\dxc.exe", b"MZ dxc 2609"),
        ("bin\\x64\\dxcompiler.dll", b"MZ"),
    ]);
    let tmp = TestDir::new();
    let dirs = ToolDirs::new(tmp.join("tools"));
    // not the pinned file
    let wrong = Asset {
        sha256: "0".repeat(64),
        ..asset.clone()
    };
    let result = toolchain::ensure_dxc2609(&dirs, &wrong, &blob_opener(&blob), &mut |_| {});
    assert!(matches!(
        result,
        Err(ToolchainError::Fetch(FetchError::HashMismatch { .. }))
    ));
    assert!(!dirs.dxc2609_dir().exists());
    let wrong_size = Asset {
        size: asset.size + 1,
        ..asset.clone()
    };
    assert!(matches!(
        toolchain::ensure_dxc2609(&dirs, &wrong_size, &blob_opener(&blob), &mut |_| {}),
        Err(ToolchainError::Fetch(FetchError::SizeMismatch { .. }))
    ));
    let folder =
        toolchain::ensure_dxc2609(&dirs, &asset, &blob_opener(&blob), &mut |_| {}).unwrap();
    assert_eq!(fs::read(folder.join("dxc.exe")).unwrap(), b"MZ dxc 2609");
    assert_eq!(folder, dirs.root().join("dxc-win-2609/bin/x64"));
    assert_eq!(folder, dirs.dxc2609_bin());
    // no staging folder is left behind
    let names: Vec<String> = fs::read_dir(dirs.root())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["dxc-win-2609"]);
}

#[test]
fn compiler_download_without_bin_x64_and_with_unsafe_names() {
    let tmp = TestDir::new();
    let dirs = ToolDirs::new(tmp.join("tools"));
    let (asset, blob) = dxc_asset(&[("readme.txt", b"hello"), ("bin/arm64/dxc.exe", b"MZ")]);
    assert!(matches!(
        toolchain::ensure_dxc2609(&dirs, &asset, &blob_opener(&blob), &mut |_| {}),
        Err(ToolchainError::NoCompilerFiles)
    ));
    assert!(!dirs.dxc2609_dir().exists());
    let (asset, blob) = dxc_asset(&[("bin/x64/../../../evil", b"x")]);
    let result = toolchain::ensure_dxc2609(&dirs, &asset, &blob_opener(&blob), &mut |_| {});
    assert!(
        matches!(result, Err(ToolchainError::Extract(_))),
        "{result:?}"
    );
    assert!(!tmp.join("evil").exists());
}

#[test]
fn build_tools_come_together() {
    let tmp = TestDir::new();
    let dirs = ToolDirs::new(tmp.join("tools"));
    let (dxc, blob) = dxc_asset(&[("bin/x64/dxc.exe", b"MZ 2607")]);
    let (mut dxc2609, blob2609) = dxc_asset(&[("bin/x64/dxc.exe", b"MZ 2609")]);
    dxc2609.name = "dxc2609.zip".to_string();
    dxc2609.url = "https://example.invalid/dxc2609.zip".to_string();
    let opener = FilesOpener(HashMap::from([
        ("dxc.zip".to_string(), blob),
        ("dxc2609.zip".to_string(), blob2609.clone()),
    ]));

    // releases without HLX FSR 4's builder: no second compiler
    let tools =
        toolchain::ensure_build_tools(&dirs, "/usr/bin/wine", &dxc, None, &opener, &mut |_| {})
            .unwrap();
    assert_eq!(tools.wine, "/usr/bin/wine");
    assert_eq!(tools.dxc, dirs.wrapper());
    assert_eq!(tools.dxc_dir, dirs.dxc_bin());
    assert_eq!(tools.dxc2609_dir, None);
    assert!(!dirs.dxc2609_dir().exists());

    // with it (the first compiler is there already and is not fetched again)
    let only_second = FilesOpener(HashMap::from([("dxc2609.zip".to_string(), blob2609)]));
    let tools = toolchain::ensure_build_tools(
        &dirs,
        "/usr/bin/wine",
        &dxc,
        Some(&dxc2609),
        &only_second,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(tools.dxc2609_dir, Some(dirs.dxc2609_bin()));
    assert_eq!(
        fs::read(dirs.dxc2609_bin().join("dxc.exe")).unwrap(),
        b"MZ 2609"
    );
}

// ---- toolchain: Python ---------------------------------------------------------------------

fn timeouts() -> Timeouts {
    Timeouts::default()
}

fn python_asset(files: &[(&str, &[u8])]) -> (Asset, Vec<u8>) {
    let entries: Vec<(&str, &[u8], u32)> = files.iter().map(|(n, d)| (*n, *d, 0o755)).collect();
    let blob = make_zip(&entries);
    let asset = Asset {
        name: "python.zip".to_string(),
        url: "https://example.invalid/python.zip".to_string(),
        sha256: sha_hex(&blob),
        size: blob.len() as u64,
        archive: ArchiveKind::Zip,
        members: Vec::new(),
        when: None,
    };
    (asset, blob)
}

fn python_opener(blob: &[u8]) -> FilesOpener {
    FilesOpener(HashMap::from([("python.zip".to_string(), blob.to_vec())]))
}

#[test]
fn python_is_found_in_the_pythons_order() {
    let tmp = TestDir::new();
    let dirs = ToolDirs::new(tmp.join("tools"));
    let data = tmp.join("data");
    let portable = dirs.python_bin().to_string_lossy().into_owned();
    let helix = data
        .join("HelixSR/python/bin/python3")
        .to_string_lossy()
        .into_owned();
    let runner = FakeRunner::new(Kind::V2);
    let find = |good: &[&str]| {
        runner.scripted.borrow_mut().good_pythons = good.iter().map(|s| s.to_string()).collect();
        runner.argvs.borrow_mut().clear();
        toolchain::find_python(&dirs, &data, &runner, &timeouts())
    };
    // nothing installed: only the system python3 is tried
    assert_eq!(find(&["python3"]).as_deref(), Some("python3"));
    assert_eq!(runner.argvs.borrow().len(), 1);
    assert_eq!(find(&[]), None);

    write(&helix, "");
    write(&portable, "");
    // the portable one first
    assert_eq!(
        find(&[&portable, &helix, "python3"]).as_deref(),
        Some(portable.as_str())
    );
    assert_eq!(runner.argvs.borrow().len(), 1);
    // it fails its probe: HelixSR's own, then the system's
    assert_eq!(find(&[&helix, "python3"]).as_deref(), Some(helix.as_str()));
    assert_eq!(find(&["python3"]).as_deref(), Some("python3"));
    assert_eq!(runner.argvs.borrow().len(), 3);
    assert_eq!(find(&[]), None);

    // the probe is a small -c snippet: numpy, 3.8 or newer, NVIDIA's zstd package
    let probe = runner.argvs.borrow()[0].clone();
    assert_eq!(probe[1], "-c");
    for needle in [
        "import sys, numpy",
        "(3, 8)",
        "import compression.zstd",
        "shutil.which('zstd')",
        "sys.exit(0 if ok else 1)",
    ] {
        assert!(probe[2].contains(needle), "{needle}");
    }
    assert!(!toolchain::python_ok(&runner, "python3", true, &timeouts()));
    // without the zstd check the snippet does not ask for it
    runner.argvs.borrow_mut().clear();
    toolchain::python_ok(&runner, "python3", false, &timeouts());
    assert!(!runner.argvs.borrow()[0][2].contains("zstd"));
}

#[test]
fn portable_python_is_installed_with_numpy() {
    let tmp = TestDir::new();
    let dirs = ToolDirs::new(tmp.join("tools"));
    let data = tmp.join("data");
    let (asset, blob) = python_asset(&[
        ("python/bin/python3", b"#!/bin/sh\n"),
        ("python/lib/python3.14/os.py", b""),
    ]);
    let portable = dirs.python_bin().to_string_lossy().into_owned();
    let runner = FakeRunner::new(Kind::V2);
    runner.scripted.borrow_mut().pip_fixes = Some(portable.clone());
    let mut seen = Vec::new();
    let python = toolchain::ensure_python(
        &dirs,
        &data,
        &asset,
        &runner,
        &python_opener(&blob),
        &timeouts(),
        &mut |p| seen.push(p.clone()),
    )
    .unwrap();
    assert_eq!(python, portable);
    assert!(dirs.python_bin().is_file());
    assert_ne!(
        fs::metadata(dirs.python_bin())
            .unwrap()
            .permissions()
            .mode()
            & 0o111,
        0
    );
    assert_eq!(seen.first().map(|p| p.stage), Some(Stage::Python));
    assert!(seen.iter().any(|p| p.stage == Stage::Numpy));
    let pip: Vec<String> = [
        &portable,
        "-m",
        "pip",
        "install",
        "--quiet",
        "--disable-pip-version-check",
        "numpy",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert!(runner.argvs.borrow().contains(&pip));
    // no staging folder is left in the tools folder
    let names: Vec<String> = fs::read_dir(dirs.root())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["python"]);

    // now found, not installed again (the opener has nothing)
    let again = toolchain::ensure_python(
        &dirs,
        &data,
        &asset,
        &runner,
        &FilesOpener(HashMap::new()),
        &timeouts(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(again, portable);
}

#[test]
fn portable_python_failures() {
    let tmp = TestDir::new();
    let data = tmp.join("data");
    let (asset, blob) = python_asset(&[("python/bin/python3", b"#!/bin/sh\n")]);

    // pip fails: the reason is carried
    let dirs = ToolDirs::new(tmp.join("tools-a"));
    let runner = FakeRunner::new(Kind::V2);
    runner.scripted.borrow_mut().pip_fails = true;
    let result = toolchain::ensure_python(
        &dirs,
        &data,
        &asset,
        &runner,
        &python_opener(&blob),
        &timeouts(),
        &mut |_| {},
    );
    assert!(
        matches!(&result, Err(ToolchainError::Numpy(why)) if why.contains("no matching distribution")),
        "{result:?}"
    );

    // pip succeeds but the Python is still unusable
    let dirs = ToolDirs::new(tmp.join("tools-b"));
    let runner = FakeRunner::new(Kind::V2);
    let result = toolchain::ensure_python(
        &dirs,
        &data,
        &asset,
        &runner,
        &python_opener(&blob),
        &timeouts(),
        &mut |_| {},
    );
    assert!(matches!(result, Err(ToolchainError::Numpy(_))));

    // a download that does not match, and an archive without python/
    let dirs = ToolDirs::new(tmp.join("tools-c"));
    let wrong = Asset {
        sha256: "1".repeat(64),
        ..asset.clone()
    };
    let result = toolchain::ensure_python(
        &dirs,
        &data,
        &wrong,
        &runner,
        &python_opener(&blob),
        &timeouts(),
        &mut |_| {},
    );
    assert!(matches!(
        result,
        Err(ToolchainError::Fetch(FetchError::HashMismatch { .. }))
    ));
    let (other, other_blob) = python_asset(&[("elsewhere/bin/python3", b"x")]);
    let result = toolchain::ensure_python(
        &dirs,
        &data,
        &other,
        &runner,
        &python_opener(&other_blob),
        &timeouts(),
        &mut |_| {},
    );
    assert!(matches!(result, Err(ToolchainError::NoPythonFolder)));
    assert!(!dirs.python_dir().exists());
}

// ---- toolchain: Wine -----------------------------------------------------------------------

fn make_wine(path: &Path) {
    write(path, "#!/bin/sh\n");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn host_with_path(path: &Path) -> HostEnv {
    HostEnv::detect_with(
        Path::new("/nonexistent/flatpak-info"),
        HashMap::from([("PATH".to_string(), path.display().to_string())]),
    )
}

#[test]
fn wine_comes_from_proton_newest_first() {
    let tmp = TestDir::new();
    let common = tmp.join("steam/steamapps/common");
    let compat = tmp.join("steam/compatibilitytools.d");
    let bin = tmp.join("bin");
    mkdir(&bin);
    let host = host_with_path(&bin);
    let find = || {
        toolchain::find_wine(
            std::slice::from_ref(&common),
            std::slice::from_ref(&compat),
            &host,
        )
    };

    // nothing anywhere
    assert_eq!(find(), None);
    // the host's wine64 (wine is tried first)
    make_wine(&bin.join("wine64"));
    assert_eq!(find().as_deref(), bin.join("wine64").to_str());
    make_wine(&bin.join("wine"));
    assert_eq!(find().as_deref(), bin.join("wine").to_str());

    // custom builds in compatibilitytools.d, any name, newest (last in name order) first
    make_wine(&compat.join("GE-Proton9-1/files/bin/wine"));
    make_wine(&compat.join("GE-Proton9-2/files/bin/wine"));
    assert_eq!(
        find().as_deref(),
        compat.join("GE-Proton9-2/files/bin/wine").to_str()
    );
    // a Proton in a Steam library wins; only Proton* folders count there
    make_wine(&common.join("Steam Linux Runtime/files/bin/wine"));
    assert_eq!(
        find().as_deref(),
        compat.join("GE-Proton9-2/files/bin/wine").to_str()
    );
    make_wine(&common.join("Proton 8.0/files/bin/wine"));
    make_wine(&common.join("Proton 9.0/files/bin/wine"));
    assert_eq!(
        find().as_deref(),
        common.join("Proton 9.0/files/bin/wine").to_str()
    );
    // a Proton without an executable wine is passed over
    fs::set_permissions(
        common.join("Proton 9.0/files/bin/wine"),
        fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    assert_eq!(
        find().as_deref(),
        common.join("Proton 8.0/files/bin/wine").to_str()
    );
    // the first library wins over the second
    let other = tmp.join("steam2/steamapps/common");
    make_wine(&other.join("Proton 7.0/files/bin/wine"));
    let both = toolchain::find_wine(
        &[other.clone(), common.clone()],
        std::slice::from_ref(&compat),
        &host,
    );
    assert_eq!(
        both.as_deref(),
        other.join("Proton 7.0/files/bin/wine").to_str()
    );

    let (libraries, tools) = toolchain::default_proton_dirs(Path::new("/home/u"));
    assert_eq!(
        libraries[0],
        Path::new("/home/u/.local/share/Steam/steamapps/common")
    );
    assert_eq!(
        tools[1],
        Path::new("/home/u/.steam/root/compatibilitytools.d")
    );
}

#[test]
fn proton_folders_are_ordered_by_version_numbers() {
    let host_dir = TestDir::new();
    let host = host_with_path(&host_dir.join("bin"));
    let pick = |names: &[&str]| {
        let tmp = TestDir::new();
        let common = tmp.join("common");
        for name in names {
            make_wine(&common.join(name).join("files/bin/wine"));
        }
        let wine = toolchain::find_wine(std::slice::from_ref(&common), &[], &host).unwrap();
        Path::new(&wine)
            .ancestors()
            .nth(3)
            .and_then(|p| p.file_name())
            .unwrap()
            .to_string_lossy()
            .into_owned()
    };
    assert_eq!(
        pick(&["Proton 8.0", "Proton 9.0-4", "Proton 10.0"]),
        "Proton 10.0"
    );
    assert_eq!(pick(&["Proton 9.0", "Proton 9.0-4"]), "Proton 9.0-4");
    assert_eq!(
        pick(&["Proton 9.0", "Proton 9.0-4", "Proton 8.0"]),
        "Proton 9.0-4"
    );
    // named builds keep coming before numbered ones
    assert_eq!(
        pick(&["Proton 10.0", "Proton Hotfix", "Proton 9.0"]),
        "Proton Hotfix"
    );

    // custom builds, every name counts
    let tmp = TestDir::new();
    let compat = tmp.join("compat");
    for name in ["GE-Proton9-27", "GE-Proton10-12", "GE-Proton10-4"] {
        make_wine(&compat.join(name).join("files/bin/wine"));
    }
    let wine = toolchain::find_wine(&[], std::slice::from_ref(&compat), &host).unwrap();
    assert_eq!(
        Path::new(&wine)
            .ancestors()
            .nth(3)
            .unwrap()
            .file_name()
            .unwrap(),
        "GE-Proton10-12"
    );
}

// ---- the default runner --------------------------------------------------------------------

#[test]
fn host_runner_streams_lines_and_captures_output() {
    let runner = HostRunner::new(host_with_path(Path::new("/usr/bin:/bin")));
    let tmp = TestDir::new();
    let script = "printf 'one\\rtwo\\n\\n  three  \\n'; echo err >&2; printf 'tail'; exit 7";
    let spec = RunSpec::new(
        vec!["sh".into(), "-c".into(), script.into()],
        Duration::from_secs(20),
    )
    .in_dir(tmp.path());
    let mut lines = Vec::new();
    let output = runner
        .run(&spec, &mut |l| lines.push(l.to_string()))
        .unwrap();
    assert_eq!(output.code, Some(7));
    assert!(!output.success());
    assert_eq!(output.stdout, "one\rtwo\n\n  three  \ntail");
    assert_eq!(output.stderr, "err\n");
    assert_eq!(output.tail(3), "err");
    assert_eq!(
        lines.iter().filter(|l| *l != "err").collect::<Vec<_>>(),
        ["one", "two", "three", "tail"]
    );
    assert!(lines.contains(&"err".to_string()));

    // the working directory
    let spec = RunSpec::new(vec!["pwd".into()], Duration::from_secs(20)).in_dir(tmp.path());
    let output = toolchain::run_quiet(&runner, &spec).unwrap();
    assert_eq!(
        Path::new(output.stdout.trim()).canonicalize().unwrap(),
        tmp.path().canonicalize().unwrap()
    );
    assert!(
        toolchain::run_quiet(
            &runner,
            &RunSpec::new(vec!["true".into()], Duration::from_secs(20))
        )
        .unwrap()
        .success()
    );

    // too long: killed
    let slow = RunSpec::new(
        vec!["sleep".into(), "30".into()],
        Duration::from_millis(300),
    );
    let started = std::time::Instant::now();
    assert!(matches!(
        toolchain::run_quiet(&runner, &slow),
        Err(RunError::Timeout)
    ));
    assert!(started.elapsed() < Duration::from_secs(20));
    // a program that does not exist, and an empty command
    let missing = RunSpec::new(vec!["/nonexistent/program".into()], Duration::from_secs(5));
    assert!(matches!(
        toolchain::run_quiet(&runner, &missing),
        Err(RunError::Io(_))
    ));
    let empty = RunSpec::new(Vec::new(), Duration::from_secs(5));
    assert!(matches!(
        toolchain::run_quiet(&runner, &empty),
        Err(RunError::Empty)
    ));
}

#[test]
fn tool_dirs_layout() {
    let dirs = ToolDirs::new("/home/u/.local/share/fg-scaler-assistant/helixsr/tools");
    let root = Path::new("/home/u/.local/share/fg-scaler-assistant/helixsr/tools");
    assert_eq!(dirs.root(), root);
    assert_eq!(dirs.python_dir(), root.join("python"));
    assert_eq!(dirs.python_bin(), root.join("python/bin/python3"));
    assert_eq!(dirs.dxc_dir(), root.join("dxc-win"));
    assert_eq!(dirs.dxc2609_dir(), root.join("dxc-win-2609"));
    assert_eq!(dirs.wineprefix(), root.join("wineprefix"));
    assert_eq!(dirs.tmp(), root.join("tmp"));
    assert_eq!(dirs.wrapper(), root.join("dxc-wine.sh"));
    let defaults = Timeouts::default();
    assert!(defaults.build > defaults.pip && defaults.pip > defaults.status);
    let tools = Tools::new(dirs, "python3").with_timeouts(Timeouts {
        build: Duration::from_secs(1),
        ..defaults
    });
    assert_eq!(tools.timeouts.build, Duration::from_secs(1));
}

// ---- HelixSR 3.4: frame generation ships in the package, nothing to build for it -------------

fn release_zip_v34(version: &str) -> Vec<u8> {
    let top = format!("HelixSR-{version}/");
    let files: Vec<(String, Vec<u8>, u32)> = vec![
        (
            format!("{top}helixsr-setup.sh"),
            b"#!/bin/sh\n".to_vec(),
            0o755,
        ),
        (
            format!("{top}HelixSR/helixsr.dll"),
            helixsr_dll(version, false, b""),
            0o644,
        ),
        (
            format!("{top}HLX-FSR4/amd_fidelityfx_upscaler_dx12.dll"),
            hlx_dll(true),
            0o644,
        ),
        (
            format!("{top}helixsr-scaler/OptiScaler.dll"),
            b"MZ OptiScaler HelixSR Scaler v2.3.1".to_vec(),
            0o644,
        ),
        (
            format!("{top}helixsr-scaler/OptiScaler/custom/HelixSR-FG/dlssg/nvngx_dlssg.dll"),
            b"MZ HelixSR-FG stand-in".to_vec(),
            0o644,
        ),
        (
            format!("{top}setup/helixsr_setup.py"),
            SCRIPT.to_vec(),
            0o755,
        ),
        (format!("{top}setup/helixsr_bridge.py"), Vec::new(), 0o644),
        (
            format!("{top}setup/lib/setup_vk_shaders.py"),
            Vec::new(),
            0o644,
        ),
        (
            format!("{top}setup/preset-k/helixsr.dll"),
            b"MZ preset K".to_vec(),
            0o644,
        ),
    ];
    zip_of(&files)
}

#[test]
fn helixsr_3_4_builds_the_network_only_and_frame_generation_needs_nothing() {
    let mut setup = Setup::new();
    setup
        .world
        .publish("3.4.1", release_zip_v34("3.4.1"), false);
    let runner = FakeRunner::new(Kind::V33); // the 3.4 setup prints and builds like 3.3's
    let tools = setup.tools(false);
    let (folder, report) = setup
        .run_with(&tools, &runner, None, &consent(), &mut quiet())
        .unwrap();
    let inspected = helixsr::inspect(&folder).unwrap();
    assert_eq!(inspected.version.as_deref(), Some("3.4.1"));
    assert!(inspected.network_built && inspected.hlx_built && inspected.ready());
    assert_eq!(report.outcome, BuildOutcome::Built);
    // `--status` says fg=0 (no setup/fg) and that stays so: not a reason to build again
    assert!(!report.status.fg && report.status.network);
    assert!(report.fg_custom && !report.fg_offered);
    assert!(hxsetup::has_custom_fg(&folder) && !hxsetup::has_fg(&folder));
    assert!(!hxsetup::has_hlx(&folder));
    assert_eq!(report.status.hlx, None);
    // no DXC 1.9.2609 and no compiler options for HLX FSR 4; no `--fg-only`
    let build = &runner.builds()[0];
    assert!(
        !build.contains("--dxc2609-dir")
            && !build.contains("--wine")
            && !build.contains("--fg-only")
    );
    let (_, report) = setup
        .run_with(&tools, &runner, None, &consent(), &mut quiet())
        .unwrap();
    assert_eq!(report.outcome, BuildOutcome::UpToDate);
    assert_eq!(runner.builds().len(), 1);
}

#[test]
fn helixsr_3_4_rebuild_conditions_and_downloads() {
    let mut setup = Setup::new();
    setup
        .world
        .publish("3.4.1", release_zip_v34("3.4.1"), false);
    let release = setup.world.latest();
    let folder =
        hxsetup::install(&release, &setup.root(), &setup.world.opener(), &mut quiet()).unwrap();
    let status = |network, fg| hxsetup::Status {
        network,
        fg,
        hlx: None,
    };
    let options = BuildOptions::default();
    // fg=0 never makes a build due; the network does, and so do the options asked for
    assert!(hxsetup::plan_build(&folder, &options, &status(true, false)).is_none());
    let plan = hxsetup::plan_build(&folder, &options, &status(false, false)).unwrap();
    assert!(!plan.fg_only && !plan.hlx_compilers && !plan.vulkan && !plan.preset_k);
    let both = BuildOptions {
        vulkan: true,
        preset_k: true,
        consent_third_party_downloads: true,
    };
    let plan = hxsetup::plan_build(&folder, &both, &status(true, false)).unwrap();
    assert!(!plan.fg_only && plan.vulkan && plan.preset_k);
    // what the consent has to cover: NVIDIA's DLL and DXC 1.9.2607, nothing for frame
    // generation, nothing from AMD, no DXC 1.9.2609 for Windows
    let downloads = hxsetup::downloads(&folder, &options);
    assert_eq!(
        downloads,
        hxsetup::Downloads {
            nvidia_dlss: true,
            dxc_2607: true,
            ..hxsetup::Downloads::default()
        }
    );
    assert!(hxsetup::downloads(&folder, &both).dxc_2609_linux_vulkan);
    // the older generations that did build them
    let v2 = setup.root().join("v2");
    write(v2.join("setup/fg/fg_setup.py"), "");
    assert!(hxsetup::downloads(&v2, &options).nvidia_frame_generation);
    let v3 = setup.root().join("v3");
    mkdir(v3.join("setup/hlxfsr4"));
    let old = hxsetup::downloads(&v3, &options);
    assert!(old.dxc_2609 && old.amd_driver && !old.nvidia_frame_generation);
}

#[test]
fn helixsr_3_4_status_line_parses() {
    let mut setup = Setup::new();
    setup
        .world
        .publish("3.4.1", release_zip_v34("3.4.1"), false);
    let folder = hxsetup::install(
        &setup.world.latest(),
        &setup.root(),
        &setup.world.opener(),
        &mut quiet(),
    )
    .unwrap();
    let runner = FakeRunner::new(Kind::V33);
    let tools = setup.tools(false);
    // nothing built yet: network=0 fg=0 hlx=1 k=0 (hlx is None: the release has no builder)
    let status = hxsetup::status(&folder, &tools, &runner);
    assert_eq!(
        status,
        hxsetup::Status {
            network: false,
            fg: false,
            hlx: None
        }
    );
}
