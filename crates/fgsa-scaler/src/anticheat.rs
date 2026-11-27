//! Anti-cheat vendors a game ships, recognised by the start of a file or folder name.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::layout;

/// Levels below the game's folder that are searched (the game folder itself is level 0).
pub const ANTI_CHEAT_DEPTH: usize = 5;

/// An anti-cheat vendor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AntiCheat {
    /// Easy Anti-Cheat.
    EasyAntiCheat,
    /// BattlEye.
    BattlEye,
    /// nProtect GameGuard.
    GameGuard,
    /// XIGNCODE3.
    Xigncode3,
    /// EQU8.
    Equ8,
    /// Tencent Anti-Cheat Expert.
    AntiCheatExpert,
    /// EA Javelin.
    EaJavelin,
    /// PunkBuster.
    PunkBuster,
    /// Denuvo Anti-Cheat.
    DenuvoAntiCheat,
    /// miHoYo's mhyprot.
    Mhyprot,
    /// NetEase Anti-Cheat.
    NetEase,
}

const PREFIXES: &[(AntiCheat, &[&str])] = &[
    (
        AntiCheat::EasyAntiCheat,
        &[
            "easyanticheat",
            "start_protected_game.exe",
            "eac_launcher.exe",
        ],
    ),
    (AntiCheat::BattlEye, &["battleye", "beservice", "beclient"]),
    (AntiCheat::GameGuard, &["gameguard"]),
    (AntiCheat::Xigncode3, &["xigncode"]),
    (AntiCheat::Equ8, &["equ8"]),
    (AntiCheat::AntiCheatExpert, &["anticheatexpert", "ace-base"]),
    (AntiCheat::EaJavelin, &["eaanticheat", "eaac."]),
    (AntiCheat::PunkBuster, &["pnkbstr", "punkbuster", "pbsvc"]),
    (
        AntiCheat::DenuvoAntiCheat,
        &["denuvo-anti-cheat", "denuvoanticheat"],
    ),
    (AntiCheat::Mhyprot, &["mhyprot"]),
    (AntiCheat::NetEase, &["neacsafe", "neac_"]),
];

/// The vendor a file or folder name belongs to, if any.
pub fn anti_cheat_of_name(name: &str) -> Option<AntiCheat> {
    let lower = name.to_lowercase();
    for (vendor, prefixes) in PREFIXES {
        if prefixes.iter().any(|p| lower.starts_with(p)) {
            return Some(*vendor);
        }
    }
    lower.ends_with("_be.exe").then_some(AntiCheat::BattlEye)
}

/// Every anti-cheat vendor found in the game's folder (sorted, no duplicates), searched
/// [`ANTI_CHEAT_DEPTH`] levels deep.
pub fn anti_cheat_of(install_dir: &Path) -> Vec<AntiCheat> {
    let tree = layout::walk(install_dir, ANTI_CHEAT_DEPTH - 1);
    layout::anti_cheat_in(&tree)
}
