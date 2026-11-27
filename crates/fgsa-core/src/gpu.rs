//! Which GPUs this PC has, which AMD generation each one is, and whether it is
//! built into the processor.
//!
//! The generation comes from the graphics IP version the amdgpu driver reports
//! (KFD topology, else IP discovery in sysfs). FSR 4: RDNA 4 runs AMD's own
//! FSR 4; other GPUs run the INT8 model, which exists in four builds
//! ([`Fsr4Pack`]). None of them works on RDNA 1 ([`fsr4_supported`]).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Graphics IP versions only found in processors (APUs), including the Steam Deck (gfx1033).
const APU_GFX: [(u32, u32, u32); 13] = [
    (9, 0, 2),
    (9, 0, 9),
    (9, 0, 12),
    (10, 3, 3),
    (10, 3, 5),
    (10, 3, 6),
    (10, 3, 7),
    (11, 0, 3),
    (11, 0, 4),
    (11, 5, 0),
    (11, 5, 1),
    (11, 5, 2),
    (11, 5, 3),
];

/// GPU vendor, from the PCI vendor id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Vendor {
    /// AMD (0x1002).
    Amd,
    /// NVIDIA (0x10DE).
    Nvidia,
    /// Intel (0x8086).
    Intel,
}

impl Vendor {
    /// The vendor for a PCI vendor id, if it is one of the known three.
    pub fn from_pci_id(id: u32) -> Option<Vendor> {
        match id {
            0x1002 => Some(Vendor::Amd),
            0x10DE => Some(Vendor::Nvidia),
            0x8086 => Some(Vendor::Intel),
            _ => None,
        }
    }
}

/// Graphics IP version (`gfx` target): major, minor, stepping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Gfx {
    /// Major version (9 = Vega, 10 = RDNA 1/2, 11 = RDNA 3/3.5, 12 = RDNA 4).
    pub major: u32,
    /// Minor version.
    pub minor: u32,
    /// Stepping (revision).
    pub stepping: u32,
}

impl Gfx {
    /// Build a version from its three parts.
    pub const fn new(major: u32, minor: u32, stepping: u32) -> Gfx {
        Gfx {
            major,
            minor,
            stepping,
        }
    }
}

/// AMD GPU generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GpuFamily {
    /// Vega (gfx9).
    Vega,
    /// RDNA 1 (RX 5000).
    Rdna1,
    /// RDNA 2 (RX 6000, Steam Deck).
    Rdna2,
    /// RDNA 3 (RX 7000).
    Rdna3,
    /// RDNA 3.5 (Strix / Krackan APUs).
    Rdna35,
    /// RDNA 4 (RX 9000).
    Rdna4,
    /// Anything older (GCN).
    Other,
}

/// A GPU found in sysfs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gpu {
    /// Vendor.
    pub vendor: Vendor,
    /// PCI device id.
    pub device_id: u32,
    /// Graphics IP version (AMD only).
    pub gfx: Option<Gfx>,
    /// Product name reported by the driver, may be empty.
    pub name: String,
    /// Built into the processor.
    pub apu: bool,
}

impl Gpu {
    /// A GPU with no product name and not an APU.
    pub fn new(vendor: Vendor, device_id: u32, gfx: Option<Gfx>) -> Gpu {
        Gpu {
            vendor,
            device_id,
            gfx,
            name: String::new(),
            apu: false,
        }
    }

    fn amd_gfx(&self) -> Option<Gfx> {
        if self.vendor == Vendor::Amd {
            self.gfx
        } else {
            None
        }
    }

    /// AMD RDNA 4 or newer.
    pub fn rdna4(&self) -> bool {
        self.amd_gfx().is_some_and(|g| g.major >= 12)
    }

    /// The AMD generation; `None` for other vendors or an unknown graphics version.
    pub fn family(&self) -> Option<GpuFamily> {
        let g = self.amd_gfx()?;
        Some(match g.major {
            9 => GpuFamily::Vega,
            10 if g.minor < 3 => GpuFamily::Rdna1,
            10 => GpuFamily::Rdna2,
            11 if g.minor >= 5 => GpuFamily::Rdna35,
            11 => GpuFamily::Rdna3,
            m if m >= 12 => GpuFamily::Rdna4,
            _ => GpuFamily::Other,
        })
    }

    /// The `gfxNNN` target name, empty when the version is unknown.
    pub fn gfx_name(&self) -> String {
        match self.gfx {
            None => String::new(),
            Some(g) if g.major >= 10 => format!("gfx{}{:x}{:x}", g.major, g.minor, g.stepping),
            Some(g) => format!("gfx{}0{:x}", g.major, g.stepping),
        }
    }

    /// AMD RDNA 3 or newer.
    pub fn rdna3_or_newer(&self) -> bool {
        self.amd_gfx().is_some_and(|g| g.major >= 11)
    }

    /// `Some(true)` for RDNA 1+, `Some(false)` for older AMD GPUs, `None` when unknown or not AMD.
    pub fn supported(&self) -> Option<bool> {
        self.amd_gfx().map(|g| g.major >= 10)
    }
}

/// The GPU games most likely use: a graphics card over built-in graphics, AMD first.
pub fn main_gpu(gpus: &[Gpu]) -> Option<&Gpu> {
    gpus.iter()
        .min_by_key(|g| (g.apu, g.vendor != Vendor::Amd, g.gfx.is_none()))
}

/// Which FSR 4.1 Exact / Lossy build fits, as fsr4-shader-performance-overrides names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fsr4Pack {
    /// Radeon RX 7000 cards (RDNA 3 graphics cards).
    Rx7000,
    /// Radeon RX 6000 cards (RDNA 2 graphics cards).
    Rx6000,
    /// RDNA 2 built into the processor (Steam Deck, Radeon 680M / 660M / 610M).
    IgpuRdna2,
    /// RDNA 3 / 3.5 built into the processor, and every other GPU.
    IgpuRdna3,
}

impl Fsr4Pack {
    /// The build's name in the override packs and settings (`rx7000`, `igpu_rdna3`, ...).
    pub fn as_str(self) -> &'static str {
        match self {
            Fsr4Pack::Rx7000 => "rx7000",
            Fsr4Pack::Rx6000 => "rx6000",
            Fsr4Pack::IgpuRdna2 => "igpu_rdna2",
            Fsr4Pack::IgpuRdna3 => "igpu_rdna3",
        }
    }
}

/// The FSR 4.1 build for a GPU; `None` on RDNA 4, where AMD's own FSR 4 runs and the
/// modified DLLs must not be used. Unknown GPUs and non-AMD GPUs get [`Fsr4Pack::IgpuRdna3`].
pub fn fsr4_pack(gpu: Option<&Gpu>) -> Option<Fsr4Pack> {
    let Some((gpu, g)) = gpu.and_then(|gpu| gpu.amd_gfx().map(|g| (gpu, g))) else {
        return Some(Fsr4Pack::IgpuRdna3);
    };
    if gpu.rdna4() {
        return None;
    }
    let rdna2 = g.major == 10 && g.minor >= 3;
    Some(if gpu.apu {
        if rdna2 {
            Fsr4Pack::IgpuRdna2
        } else {
            Fsr4Pack::IgpuRdna3
        }
    } else if g.major == 11 {
        Fsr4Pack::Rx7000
    } else if rdna2 {
        Fsr4Pack::Rx6000
    } else {
        Fsr4Pack::IgpuRdna3
    })
}

/// False on Radeon RX 5000 (RDNA 1), where FSR 4 gives only a black picture with every
/// FSR 4.1 build. RX Vega is not refused.
pub fn fsr4_supported(gpu: Option<&Gpu>) -> bool {
    match gpu.and_then(Gpu::amd_gfx) {
        Some(g) => !(g.major == 10 && g.minor < 3),
        None => true,
    }
}

/// The two-way build choice made before there were four builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LegacyFsr4Setting {
    /// "dgpu": a graphics card build.
    Dgpu,
    /// "igpu": a built-in graphics build.
    Igpu,
}

/// The build that replaces an old two-way choice.
pub fn legacy_fsr4_pack(setting: LegacyFsr4Setting, gpu: Option<&Gpu>) -> Fsr4Pack {
    let pack = fsr4_pack(gpu);
    match setting {
        LegacyFsr4Setting::Dgpu => match pack {
            Some(p @ (Fsr4Pack::Rx7000 | Fsr4Pack::Rx6000)) => p,
            _ => Fsr4Pack::Rx6000,
        },
        LegacyFsr4Setting::Igpu => match pack {
            Some(p @ (Fsr4Pack::IgpuRdna3 | Fsr4Pack::IgpuRdna2)) => p,
            _ => Fsr4Pack::IgpuRdna3,
        },
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path)
        .map(|s| s.trim().to_owned())
        .unwrap_or_default()
}

fn sorted_entries(dir: &Path) -> Vec<PathBuf> {
    let mut entries: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(rd) => rd.filter_map(|e| e.ok().map(|e| e.path())).collect(),
        Err(_) => Vec::new(),
    };
    entries.sort();
    entries
}

fn parse_hex(text: &str) -> Option<u32> {
    let text = text.trim();
    let text = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .unwrap_or(text);
    u32::from_str_radix(text, 16).ok()
}

/// device id -> (gfx version, built into the processor), from the amdgpu compute topology.
fn kfd_gpus(root: &Path) -> HashMap<u32, (Gfx, bool)> {
    let mut found = HashMap::new();
    for node in sorted_entries(&root.join("class/kfd/kfd/topology/nodes")) {
        let mut props: HashMap<String, String> = HashMap::new();
        for line in read(&node.join("properties")).lines() {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            props.insert(key.to_owned(), value.trim().to_owned());
        }
        let get = |key: &str| props.get(key).map_or("0", String::as_str).parse::<u64>();
        let (Ok(version), Ok(device), Ok(cpu_cores)) = (
            get("gfx_target_version"),
            get("device_id"),
            get("cpu_cores_count"),
        ) else {
            continue;
        };
        if version != 0 && device != 0 && device <= u64::from(u32::MAX) {
            // An APU's GPU node also carries the processor's cores.
            let gfx = Gfx::new(
                (version / 10000) as u32,
                ((version / 100) % 100) as u32,
                (version % 100) as u32,
            );
            found.insert(device as u32, (gfx, cpu_cores > 0));
        }
    }
    found
}

fn ip_discovery(device: &Path) -> Option<Gfx> {
    let mut majors = Vec::new();
    for die in sorted_entries(&device.join("ip_discovery/die")) {
        for index in sorted_entries(&die.join("GC")) {
            majors.push(index.join("major"));
        }
    }
    majors.sort();
    for major_file in majors {
        let number = |path: &Path| {
            let text = read(path);
            if text.is_empty() {
                Some(0)
            } else {
                text.parse::<u32>().ok()
            }
        };
        let Ok(major) = read(&major_file).parse::<u32>() else {
            continue;
        };
        let (Some(minor), Some(stepping)) = (
            number(&major_file.with_file_name("minor")),
            number(&major_file.with_file_name("revision")),
        ) else {
            continue;
        };
        return Some(Gfx::new(major, minor, stepping));
    }
    None
}

/// The GPUs under `sys_root` (normally `/sys`), in card order.
pub fn detect(sys_root: &Path) -> Vec<Gpu> {
    let kfd = kfd_gpus(sys_root);
    let mut gpus = Vec::new();
    let mut seen = HashSet::new();
    for card in sorted_entries(&sys_root.join("class/drm")) {
        let Some(name) = card.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let is_card = name
            .strip_prefix("card")
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
        if !is_card || name.contains('-') {
            continue; // connectors such as card0-DP-1
        }
        let device = card.join("device");
        let vendor_text = read(&device.join("vendor"));
        let id_text = read(&device.join("device"));
        let (Some(vendor_id), Some(device_id)) = (
            if vendor_text.is_empty() {
                Some(0)
            } else {
                parse_hex(&vendor_text)
            },
            if id_text.is_empty() {
                Some(0)
            } else {
                parse_hex(&id_text)
            },
        ) else {
            continue;
        };
        let uevent = read(&device.join("uevent"));
        let Some(vendor) = Vendor::from_pci_id(vendor_id) else {
            continue;
        };
        if !seen.insert((vendor_id, device_id, uevent.clone())) {
            continue;
        }
        let (gfx, mut apu) = match kfd.get(&device_id) {
            Some(&(gfx, apu)) => (Some(gfx), apu),
            None if vendor == Vendor::Amd => (ip_discovery(&device), false),
            None => (None, false),
        };
        apu = apu || gfx.is_some_and(|g| APU_GFX.contains(&(g.major, g.minor, g.stepping)));
        if vendor == Vendor::Intel {
            // Intel's built-in graphics sit on the processor's own bus.
            apu = uevent.contains("PCI_SLOT_NAME=0000:00:");
        }
        gpus.push(Gpu {
            vendor,
            device_id,
            gfx,
            name: read(&device.join("product_name")),
            apu,
        });
    }
    gpus
}
