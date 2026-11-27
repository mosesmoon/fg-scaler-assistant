//! Power-source detection from `class/power_supply`.

use std::fs;
use std::path::Path;

/// Which MAKO power set applies right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PowerSource {
    /// Unknown or desktop: the base set.
    Base,
    /// Running on battery.
    Handheld,
    /// Connected to mains/USB power.
    Docked,
}

const SUPPLY_TYPES: [&str; 8] = [
    "Mains", "USB", "USB_C", "USB_PD", "USB_DCP", "USB_CDP", "USB_ACA", "Wireless",
];

fn read(path: &Path) -> String {
    fs::read_to_string(path)
        .ok()
        .and_then(|t| t.lines().next().map(|l| l.trim().to_string()))
        .unwrap_or_default()
}

/// Detect the power source from `<sys_root>/class/power_supply`.
///
/// Supplies with `scope=Device` are ignored. Any online mains/USB/wireless
/// supply means docked; a battery with every supply known to be offline means
/// handheld; anything else is base.
pub fn detect(sys_root: &Path) -> PowerSource {
    let Ok(read_dir) = fs::read_dir(sys_root.join("class/power_supply")) else {
        return PowerSource::Base;
    };
    let mut entries: Vec<_> = read_dir.filter_map(Result::ok).map(|e| e.path()).collect();
    entries.sort();
    if entries.len() > 64 {
        return PowerSource::Base;
    }
    let (mut battery, mut powered, mut supply, mut incomplete) = (false, false, false, false);
    for entry in entries {
        if read(&entry.join("scope")) == "Device" {
            continue;
        }
        let kind = read(&entry.join("type"));
        if kind == "Battery" {
            if read(&entry.join("present")) != "0" {
                battery = true;
            }
        } else if SUPPLY_TYPES.contains(&kind.as_str()) {
            supply = true;
            let online = read(&entry.join("online"));
            powered |= online == "1";
            incomplete |= online != "0";
        } else if kind.is_empty() {
            incomplete = true;
        }
    }
    if powered {
        PowerSource::Docked
    } else if battery && supply && !incomplete {
        PowerSource::Handheld
    } else {
        PowerSource::Base
    }
}
