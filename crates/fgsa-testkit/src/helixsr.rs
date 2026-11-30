//! Fake HelixSR release folders, OptiScaler / FSR 4 component folders and the stand-in bridge.
//!
//! Ported from `scaler-assistant/tests/fakes.py`. Nothing here contains HelixSR, NVIDIA,
//! OptiScaler or AMD code: every "DLL" is a few bytes carrying the markers the tool looks for.

use std::path::{Path, PathBuf};

use crate::{fake_dll, mkdir, sha256_file, write};

/// A minimal `OptiScaler.ini` with a few `auto` keys.
pub const OPTI_INI: &str = "[Upscalers]\r\n; Upscaler for DirectX 12\r\nDx12Upscaler=auto\r\n\r\n\
    [Libraries]\r\nFfxDx12Path=auto\r\nFfxDx12SRPath=auto\r\nFfxDx12FGPath=auto\r\n";

/// `OptiScaler.ini` with the comment lines OptiScaler 0.9.4 writes above the keys that Scaler
/// Assistant sets.
pub const OPTI_INI_FULL: &str = "[Upscalers]\r\n\
; fsr22 (native DX11), fsr31 (native DX11), xess_12 (dx11on12), fsr31_12 (dx11on12, FSR4), dlss\r\n\
Dx11Upscaler=auto\r\n\
; xess, fsr21, fsr22, fsr31 (also for FSR4), dlss - Default (auto) is xess\r\n\
Dx12Upscaler=auto\r\n\
; fsr21 (native VK), fsr31 (native VK), fsr31_12 (VKon12, FSR4), dlss\r\n\
VulkanUpscaler=auto\r\n\
\r\n[FSR]\r\nUpscalerIndex=auto\r\nFsr4Update=auto\r\nFsr4ForceEnableInt8=auto\r\n\
\r\n[Libraries]\r\nFfxDx12Path=auto\r\nFfxDx12SRPath=auto\r\nFfxDx12FGPath=auto\r\n\
FfxVkPath=auto\r\n\r\n[Menu]\r\nScale=auto\r\n";

/// A stand-in for the installer HelixSR 2.0 releases carry (`setup/helixsr_bridge.py`): it only
/// speaks the same command line and JSON and lays files out the way HelixSR Scaler does.
/// It appends every call to `bridge-calls.txt` in the release folder.
pub const FAKE_BRIDGE: &str = r##"
import json, os, re, shutil, sys
from pathlib import Path
release, command = Path(sys.argv[1]), sys.argv[2]
ngx = (release / "HelixSR" / "helixsr.dll").is_file()   # HelixSR 3.0's layout
helix = "HelixSR" if ngx else "HelixSR-fsrfg"
helix_dll = "helixsr.dll" if ngx else "amd_fidelityfx_dx12.dll"
args = dict(zip(sys.argv[3::2], sys.argv[4::2]))
log = release / "bridge-calls.txt"
with open(log, "a") as f:
    f.write(" ".join(sys.argv[2:]) + "\n")
def answer(**kw):
    print(json.dumps(dict(protocol=1, ok=True, messages=["fake bridge"], **kw)))
def exe_dir(game):
    for d, _, files in os.walk(game):
        if any(n.endswith(".exe") for n in files):
            return Path(d)
    raise SystemExit("no exe")
if command == "install":
    t = exe_dir(args["--game"])
    if args["--way"] == "scaler":
        name = args.get("--scaler-name", "dxgi.dll")
        files = []
        pkg_ini = Path(args["--scaler"]) / "OptiScaler.ini"   # HelixSR 3.4's package has a template
        old_ini = None
        if (t / "HelixSR-Scaler.files").exists() and (t / "OptiScaler.ini").is_file():
            old_ini = (t / "OptiScaler.ini").read_text()   # an update keeps the game's settings
        if (t / "HelixSR-Scaler.files").exists():   # an update: the earlier install out first
            for rel in (t / "HelixSR-Scaler.files").read_text().splitlines():
                if rel and not rel.startswith(("#", "name=")) and (t / rel).is_file():
                    (t / rel).unlink()
            for d in ("HelixSR", "HelixSR-fsrfg"):
                shutil.rmtree(t / d, ignore_errors=True)
            backup = t / "HelixSR-Scaler-backup"
            if backup.is_dir():
                for f in backup.rglob("*"):
                    if f.is_file():
                        os.replace(f, t / f.relative_to(backup))
                shutil.rmtree(backup)
        if (t / name).exists():
            (t / "HelixSR-Scaler-backup").mkdir(exist_ok=True)
            os.replace(t / name, t / "HelixSR-Scaler-backup" / name)
        shutil.copyfile(Path(args["--scaler"]) / "OptiScaler.dll", t / name)
        files.append(name)
        sub = Path(args["--scaler"]) / "OptiScaler"   # HelixSR Scaler's own folder (custom upscalers)
        for f in sorted(sub.rglob("*")) if sub.is_dir() else []:
            if f.is_file():
                rel = "OptiScaler/" + f.relative_to(sub).as_posix()
                (t / rel).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(f, t / rel)
                files.append(rel)
        (t / helix).mkdir(exist_ok=True)
        shutil.copyfile(release / helix / helix_dll, t / helix / helix_dll)
        files.append(helix + "/" + helix_dll)
        if pkg_ini.is_file():
            ini = old_ini if old_ini is not None else pkg_ini.read_text()
            if old_ini is not None:   # the installer's fg_clear: frame generation of an older provider off
                m = re.search(r"(?m)^FGNvngxReplacement=(.*)$", ini)
                if m and m.group(1).strip().lower() in ("helixfg", "nukems", "helixsr"):
                    if re.search(r"(?mi)^FGInput=nvngxfg\s*$", ini):
                        ini = re.sub(r"(?m)^FGInput=.*$", "FGInput=auto", ini)
                    ini = re.sub(r"(?m)^FGNvngxReplacement=.*$", "FGNvngxReplacement=auto", ini)
            (t / "OptiScaler.ini").write_text(ini)
        else:
            (t / "OptiScaler.ini").write_text(
                "[HelixSR]\nInt8=auto\n\n[Upscalers]\nDx11Upscaler=auto\nDx12Upscaler=auto\n"
                "VulkanUpscaler=auto\n\n[FSR]\nUpscalerIndex=auto\n")
        files.append("OptiScaler.ini")
        if ngx:   # made when the game starts; removed with HelixSR Scaler
            (t / helix / "helixsr.ini").write_text("[HelixSR]\n")
        k = release / helix / "k"   # HelixSR 3.2.1: Preset K, when the setup built it
        if ngx and all((k / n).is_file() for n in ("helixsr.dll", "helixsr_modelk_kernels.pak",
                                                    "helixsr_modelk_weights.bin")):
            (t / helix / "k").mkdir(exist_ok=True)
            for n in ("helixsr.dll", "helixsr_modelk_kernels.pak", "helixsr_modelk_weights.bin",
                      "helixsr.ini"):
                shutil.copyfile(k / n, t / helix / "k" / n)
                files.append(helix + "/k/" + n)
        if args.get("--fg") == "on" and not ngx:
            (t / "HelixSR-fsrfg" / "helixsr-fg").mkdir(exist_ok=True)
            (t / "HelixSR-fsrfg" / "helixsr-fg" / "nvexec64.dll").write_bytes(b"MZ fg")
            files.append("HelixSR-fsrfg/helixsr-fg/nvexec64.dll")
            (t / "OptiScaler.ini").write_text(
                "[HelixSR]\n[FrameGen]\nFGInput=nvngxfg\nFGNvngxReplacement=HelixSR\n")
        (t / "HelixSR-Scaler.files").write_text(
            "# HelixSR Scaler, installed by HelixSR Desktop\n# version=" +
            args.get("--scaler-version", "") + "\n" + ("# layout=ngx\n" if ngx else "") +
            "name=" + name + "\n" + "\n".join(files) + "\n")
    elif args["--way"] == "fsr" and ngx:   # HLX FSR 4 in place of the game's FSR 3.1 DLLs
        hlx = release / "HLX-FSR4" / "amd_fidelityfx_upscaler_dx12.dll"
        version = re.search(rb"\x00HelixSR (\d+\.\d+\.\d+)\x00",
                            (release / helix / helix_dll).read_bytes()).group(1).decode()
        found = {n: [Path(d) / n for d, _, names in os.walk(args["--game"]) if n in names]
                 for n in ("amd_fidelityfx_upscaler_dx12.dll", "amd_fidelityfx_dx12.dll")}
        for t in found["amd_fidelityfx_upscaler_dx12.dll"] or found["amd_fidelityfx_dx12.dll"]:
            if b"HLX FSR 4 (" not in t.read_bytes():
                shutil.copyfile(t, t.with_name(t.stem + ".original.dll"))
            shutil.copyfile(hlx, t)
            (t.parent / "helixsr-install.json").write_text(json.dumps(
                {"helixsr": version, "upscaler": "HLX FSR 4", "files": [t.name],
                 "route": "direct", "ini_made": None}))
    answer(game={})
elif command == "scaler-fg":
    t = exe_dir(args["--game"])
    on = args["--on"] == "true"
    if ngx:   # HelixSR 3.4's installer cannot switch its frame generation (nor can 3.0 - 3.3 without theirs)
        print(json.dumps({"protocol": 1, "ok": False, "messages": [],
                          "error": "frame generation is not set up: use Set up frame generation first"}))
        raise SystemExit(1)
    fg = t / "HelixSR-fsrfg" / "helixsr-fg"
    if on and not fg.is_dir():
        fg.mkdir(parents=True)
        (fg / "nvexec64.dll").write_bytes(b"MZ fg")
        with open(t / "HelixSR-Scaler.files", "a") as f:
            f.write("HelixSR-fsrfg/helixsr-fg/nvexec64.dll\n")
    (t / "OptiScaler.ini").write_text(
        "[HelixSR]\n[FrameGen]\nFGInput=" + ("nvngxfg" if on else "auto") +
        "\nFGNvngxReplacement=" + ("HelixSR" if on else "auto") + "\n")
    answer(game={})
elif command == "remove":
    answer(game={})
else:
    print(json.dumps({"protocol": 1, "ok": False, "error": "unknown", "messages": []}))
"##;

/// Writes [`FAKE_BRIDGE`] to `path` (creating parents).
pub fn write_bridge(path: impl AsRef<Path>) {
    write(path, FAKE_BRIDGE.trim_start_matches('\n'));
}

/// Stand-in for the `OptiScaler.ini` template of HelixSR Scaler 2.3.1 (HelixSR 3.4): the
/// sections and keys the tool reads, all on `auto`, frame generation off with the provider
/// pointing at `HelixSR-FG` (own text; LF line ends as the real template has).
pub const OPTI_INI_34: &str = "[HelixSR]\n; Faster int8 math\nInt8=auto\n\n; HLX DLSS DeepReuse\nDeepReuse=auto\n\n\
PauseFGInMenu=auto\n\nVulkanComputeQueue=auto\n\nWaveSize=auto\n\nQuickFlow=auto\n\n\
[Upscalers]\nDx11Upscaler=auto\nDx12Upscaler=auto\nVulkanUpscaler=auto\n\n\
[FSR]\nUpscalerIndex=auto\n\n\
[FrameGen]\n; Selected FG Input/Source\nFGInput=auto\nFGOutput=auto\nFGNvngxReplacement=HelixSR-FG\n\n\
[DLSSG]\nInterpolationCount=auto\nOverrideInterpolationCount=auto\nOverrideForceDMFG=auto\n\
ForceDMFG=auto\nFramerateTargetDMFG=auto\n";

/// Stand-in for `OptiScaler/custom/HelixSR-FG/dlssg/helixsr.ini` of HelixSR 3.4 (CRLF).
pub const FG_INI_34: &str = "; HelixSR frame generation (read when the game starts)\r\n\
[DlssFrameGeneration]\r\nMaxGeneratedFrames = 5\r\nSceneChange = on\r\nLatencyPacing = on\r\n";

/// A stand-in `HelixSR` DLL: `MZ`, the version marker `\0HelixSR <version>\0`, and (when
/// `built`) the appended weights, pack and `HXSRNET1` trailer with the three little-endian u64
/// fields (weights length, pack length, 1).
pub fn helixsr_dll(version: &str, built: bool, extra: &[u8]) -> Vec<u8> {
    let mut body = b"MZ".to_vec();
    body.extend_from_slice(&[0; 64]);
    body.extend_from_slice(format!("\0HelixSR {version}\0").as_bytes());
    body.extend_from_slice(&[0; 64]);
    body.extend_from_slice(extra);
    if built {
        let (weights, pack) = (vec![b'w'; 60], vec![b'p'; 40]);
        body.extend_from_slice(&weights);
        body.extend_from_slice(&pack);
        body.extend_from_slice(b"HXSRNET1");
        for field in [weights.len() as u64, pack.len() as u64, 1] {
            body.extend_from_slice(&field.to_le_bytes());
        }
    }
    body
}

/// A stand-in for HLX FSR 4's DLL; `built`: with the shader data HelixSR's setup appends
/// (`HLXFSR4D` trailer).
pub fn hlx_dll(built: bool) -> Vec<u8> {
    let mut body = b"MZ".to_vec();
    body.extend_from_slice(&[0; 64]);
    body.extend_from_slice(b"ffxCreateContext HLX FSR 4 (4.1.2)");
    body.extend_from_slice(&[0; 64]);
    if built {
        let data = vec![b's'; 50];
        body.extend_from_slice(&data);
        body.extend_from_slice(b"HLXFSR4D");
        body.extend_from_slice(&(data.len() as u64).to_le_bytes());
        body.extend_from_slice(&1u64.to_le_bytes());
    }
    body
}

/// A stand-in for HLX FSR 4 Full's single file (HelixSR 3.4): the `HLXFULL2` trailer, no
/// `HLX FSR 4 (` marker.
pub fn hlx_full_dll() -> Vec<u8> {
    let mut body = b"MZ".to_vec();
    body.extend_from_slice(&[0; 64]);
    body.extend_from_slice(b"ffxCreateContext HLX FSR 4 Full stand-in");
    body.extend_from_slice(&[0; 64]);
    body.extend_from_slice(b"HLXFULL2");
    body.extend_from_slice(&50u64.to_le_bytes());
    body.extend_from_slice(&1u64.to_le_bytes());
    body
}

fn common_files(folder: &Path) {
    mkdir(folder);
    write(folder.join("helixsr-setup.sh"), "#!/bin/sh\n");
}

/// A HelixSR 1.x release folder (`amd_fidelityfx_dx12.dll`, `optiscaler`, `amd-fsr`,
/// `dlss-loader`).
pub fn make_helixsr(folder: &Path, version: &str, built: bool) -> PathBuf {
    common_files(folder);
    write(
        folder.join("amd_fidelityfx_dx12.dll"),
        helixsr_dll(version, built, b""),
    );
    write(
        folder.join("optiscaler/OptiScaler.dll"),
        b"MZ OptiScaler 0.9.4",
    );
    write(folder.join("optiscaler/OptiScaler.ini"), OPTI_INI);
    write(folder.join("optiscaler/fakenvapi.dll"), b"MZ fakenvapi");
    write(folder.join("optiscaler/fakenvapi.ini"), "[fakenvapi]\n");
    write(
        folder.join("amd-fsr/amd_fidelityfx_upscaler_dx12.dll"),
        b"MZ ffxCreateContext AMD",
    );
    write(
        folder.join("amd-fsr/amd_fidelityfx_framegeneration_dx12.dll"),
        b"MZ AMD FG",
    );
    write(
        folder.join("dlss-loader/dxgi.dll"),
        b"MZ HelixSR DLSS loader",
    );
    folder.to_path_buf()
}

/// Options of [`make_helixsr_modern`].
#[derive(Debug, Clone)]
pub struct HelixModern {
    /// Version marker in the DLL.
    pub version: String,
    /// Whether the DLL carries the built weights.
    pub built: bool,
    /// Whether frame generation was built (extra stand-in files).
    pub fg: bool,
}

impl Default for HelixModern {
    fn default() -> Self {
        Self {
            version: "2.0.0".to_string(),
            built: true,
            fg: false,
        }
    }
}

/// A HelixSR 2.0 style release: `HelixSR-fsrfg`, `helixsr-scaler` and the installer with
/// [`FAKE_BRIDGE`].
pub fn make_helixsr_modern(folder: &Path, options: &HelixModern) -> PathBuf {
    common_files(folder);
    write(
        folder.join("HelixSR-fsrfg/amd_fidelityfx_dx12.dll"),
        helixsr_dll(&options.version, options.built, b""),
    );
    write(
        folder.join("helixsr-scaler/OptiScaler.dll"),
        b"MZ OptiScaler HelixSR Scaler v1.1.0 (marker)",
    );
    write(folder.join("setup/fg/fg_setup.py"), "# stand-in\n");
    write_bridge(folder.join("setup/helixsr_bridge.py"));
    let fg_dir = folder.join("HelixSR-fsrfg/helixsr-fg");
    write(fg_dir.join("nvexec64.dll"), b"MZ fg executor (marker)");
    if options.fg {
        for name in ["_nvngx.dll", "nvngx_dlssg.dll", "hxfg_data.bin"] {
            write(fg_dir.join(name), b"marker");
        }
    }
    folder.to_path_buf()
}

/// Options of [`make_helixsr_ngx`].
#[derive(Debug, Clone)]
pub struct HelixNgx {
    /// Version marker in the DLL.
    pub version: String,
    /// Whether the DLL carries the built weights.
    pub built: bool,
    /// Whether HLX FSR 4 is built (carries the shader data).
    pub hlx: bool,
    /// HelixSR Scaler version in the marker.
    pub scaler: String,
    /// HelixSR 3.2.1's optional Preset K built (`HelixSR/k`).
    pub preset_k: bool,
    /// `false` for HelixSR 3.3, which ships HLX FSR 4 without `setup/hlxfsr4`.
    pub hlx_builder: bool,
    /// HelixSR Scaler's custom upscalers (HLX FSR 4 Full, HLX FSR 4 for Vulkan).
    pub custom: bool,
    /// HelixSR 3.4's package: its own frame generation in `OptiScaler/custom/HelixSR-FG`, the
    /// 3.4 `OptiScaler.ini` template, HLX FSR 4 Full as a single file (`custom` is implied).
    /// The release has no `setup/fg`, as the real one.
    pub frame_gen: bool,
}

impl Default for HelixNgx {
    fn default() -> Self {
        Self {
            version: "3.0.0".to_string(),
            built: true,
            hlx: true,
            scaler: "2.0.0".to_string(),
            preset_k: false,
            hlx_builder: true,
            custom: false,
            frame_gen: false,
        }
    }
}

/// A HelixSR 3.x ("ngx") release: `HelixSR/helixsr.dll`, `HLX-FSR4`, `helixsr-scaler`, the
/// installer and no frame generation.
pub fn make_helixsr_ngx(folder: &Path, options: &HelixNgx) -> PathBuf {
    common_files(folder);
    write(
        folder.join("HelixSR/helixsr.dll"),
        helixsr_dll(&options.version, options.built, b""),
    );
    write(folder.join("HelixSR/helixsr.ini"), "[HelixSR]\n");
    write(
        folder.join("HLX-FSR4/amd_fidelityfx_upscaler_dx12.dll"),
        hlx_dll(options.hlx),
    );
    write(
        folder.join("helixsr-scaler/OptiScaler.dll"),
        format!("MZ OptiScaler HelixSR Scaler v{} (marker)", options.scaler),
    );
    if options.custom {
        let opti = folder.join("helixsr-scaler/OptiScaler");
        for relative in [
            "amd_fidelityfx_upscaler_dx12.dll",
            "custom/HLX FSR 4 Full/ffx/amd_fidelityfx_upscaler_dx12.dll",
            "custom/HLX FSR 4 Full/ffx/hlx_fsr4.ini",
            "custom/HLX FSR 4/ffx_vk/amd_fidelityfx_upscaler_vk.dll",
        ] {
            write(opti.join(relative), b"MZ HLX FSR 4 (4.1.2) stand-in");
        }
    }
    if options.frame_gen {
        let package = folder.join("helixsr-scaler");
        write(package.join("OptiScaler.ini"), OPTI_INI_34);
        write(
            package.join("OptiScaler/amd_fidelityfx_upscaler_dx12.dll"),
            hlx_dll(true),
        );
        write(
            package.join("OptiScaler/custom/HLX FSR 4 Full/ffx/amd_fidelityfx_upscaler_dx12.dll"),
            hlx_full_dll(),
        );
        write(
            package.join("OptiScaler/custom/HLX FSR 4 Full/ffx/hlx_fsr4.ini"),
            "[HLX]\nDeepReuse = exact\n",
        );
        write(
            package.join("OptiScaler/custom/HLX FSR 4/ffx_vk/amd_fidelityfx_upscaler_vk.dll"),
            b"MZ HLX FSR 4 (4.1.2) stand-in",
        );
        write(
            package.join("OptiScaler/custom/HelixSR-FG/dlssg/nvngx_dlssg.dll"),
            b"MZ HelixSR-FG stand-in",
        );
        write(
            package.join("OptiScaler/custom/HelixSR-FG/dlssg/helixsr.ini"),
            FG_INI_34,
        );
    }
    if options.hlx_builder {
        mkdir(folder.join("setup/hlxfsr4"));
    }
    write_bridge(folder.join("setup/helixsr_bridge.py"));
    if options.preset_k {
        let k = folder.join("HelixSR/k");
        write(
            k.join("helixsr.dll"),
            helixsr_dll(&options.version, false, b"Preset K"),
        );
        write(k.join("helixsr.ini"), "[HelixSR]\nDeepReuse = Exact\n");
        write(k.join("helixsr_modelk_kernels.pak"), b"fake kernels");
        write(k.join("helixsr_modelk_weights.bin"), b"fake weights");
    }
    folder.to_path_buf()
}

/// Name of the manifest Scaler Assistant keeps in every component folder.
pub const COMPONENT_MANIFEST: &str = ".scaler-assistant.json";

/// Record file of this project's component store (`fgsa_updater::store::RECORD_FILE`).
pub const STORE_RECORD: &str = ".fgsa-component.json";

/// A downloaded component (OptiScaler or an FSR 4 pack) as Scaler Assistant keeps it.
#[derive(Debug, Clone)]
pub struct ComponentSpec {
    /// Component key (`optiscaler`, `fsr4-rx7000`, ...).
    pub key: String,
    /// Version (folder suffix).
    pub version: String,
    /// Kept files, relative to the folder.
    pub members: Vec<String>,
}

impl ComponentSpec {
    /// The folder name `<key>-<version>`.
    pub fn folder_name(&self) -> String {
        format!("{}-{}", self.key, self.version)
    }
}

/// The OptiScaler 0.9.4 component.
pub fn optiscaler_component() -> ComponentSpec {
    ComponentSpec {
        key: "optiscaler".to_string(),
        version: "0.9.4".to_string(),
        members: [
            "OptiScaler.dll",
            "OptiScaler.ini",
            "fakenvapi.dll",
            "fakenvapi.ini",
            "amd_fidelityfx_dx12.dll",
            "amd_fidelityfx_upscaler_dx12.dll",
            "amd_fidelityfx_framegeneration_dx12.dll",
            "amd_fidelityfx_vk.dll",
            "Licenses/FidelityFX_v1_LICENSE.md",
            "Licenses/FidelityFX_v2_LICENSE.md",
        ]
        .map(String::from)
        .to_vec(),
    }
}

/// The FSR 4.1 pack for a GPU kind (`rx7000`, `rx6000`, `igpu-rdna3`, `igpu-rdna2`).
pub fn fsr4_component(pack: &str) -> ComponentSpec {
    ComponentSpec {
        key: format!("fsr4-{pack}"),
        version: "dll-2026-11-05".to_string(),
        members: [
            "NOTICE.md",
            "WHICH-SHOULD-I-CHOOSE.txt",
            "exact/amd_fidelityfx_upscaler_dx12.dll",
            "lossy/amd_fidelityfx_upscaler_dx12.dll",
            "lossy/WARNING.txt",
            "4.1.2l-exact/amd_fidelityfx_upscaler_dx12.dll",
            "4.1.2l-lossy/amd_fidelityfx_upscaler_dx12.dll",
            "4.1.2l-lossy/WARNING.txt",
        ]
        .map(String::from)
        .to_vec(),
    }
}

/// Writes one component folder `<root>/<key>-<version>` with fake member bytes and the
/// manifest `{"files": {member: sha256}}`; returns the folder.
pub fn write_component(root: &Path, spec: &ComponentSpec) -> PathBuf {
    let base = root.join(spec.folder_name());
    let mut files = serde_json::Map::new();
    for member in &spec.members {
        let path = base.join(member);
        if member == "OptiScaler.ini" {
            write(&path, OPTI_INI_FULL);
        } else if member == "OptiScaler.dll" {
            write(&path, b"MZ OptiScaler 0.9.4");
        } else if [".txt", ".md", ".ini"]
            .iter()
            .any(|ext| member.ends_with(ext))
        {
            write(&path, format!("{} {member}\n", spec.key));
        } else {
            write(&path, fake_dll(&["ffxCreateContext", &spec.key, member]));
        }
        files.insert(
            member.clone(),
            serde_json::Value::String(sha256_file(&path)),
        );
    }
    write(
        base.join(COMPONENT_MANIFEST),
        serde_json::json!({ "files": files }).to_string(),
    );
    // The record this project's own component store (`fgsa_updater::store`) reads, so the
    // folder counts as an installed, ready component there too.
    write(
        base.join(STORE_RECORD),
        serde_json::json!({
            "key": spec.key,
            "version": spec.version,
            "url": format!("https://example.invalid/{}", spec.folder_name()),
            "files": files,
        })
        .to_string(),
    );
    base
}

/// OptiScaler plus the four FSR 4.1 packs below `root` (Scaler Assistant's component folder).
pub fn make_components(root: &Path) -> PathBuf {
    write_component(root, &optiscaler_component());
    for pack in ["rx7000", "rx6000", "igpu-rdna3", "igpu-rdna2"] {
        write_component(root, &fsr4_component(pack));
    }
    root.to_path_buf()
}
