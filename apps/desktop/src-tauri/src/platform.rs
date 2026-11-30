//! Display-server detection: where the game-start overlay window can work, and the one-time
//! restart under XWayland that makes it work on a Wayland session.
//!
//! The overlay needs four things from the window system: a position the app chooses, "always on
//! top", no focus, and mouse events falling through. On X11 all four work. A native Wayland
//! client can do none of the first two (no protocol for it outside `wlr-layer-shell`, which GTK
//! 3 windows of a webview app cannot use) and shows up wherever the compositor puts it, so the
//! overlay would be a window in the middle of the screen. Therefore:
//!
//! * On a Wayland session with XWayland available (`DISPLAY` set) the process re-executes itself
//!   once with `GDK_BACKEND=x11`, so every window of the app, the overlay included, is an X11
//!   window under XWayland. `FGSA_NATIVE_WAYLAND=1` turns that off (the main window is then a
//!   native Wayland window and the overlay is not offered).
//! * Without XWayland, with an explicit `GDK_BACKEND=wayland`, or under gamescope (Game Mode
//!   uses a Decky toast instead), the overlay is reported as unsupported and never shown.
//!
//! Everything here is a pure function over an environment lookup so it can be tested.

use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

use fgsa_core::gpu::{self, Gpu, GpuFamily, Vendor};
use serde::Serialize;

/// Set on the re-executed process so it never restarts a second time.
pub const REEXEC_MARKER: &str = "FGSA_REEXEC";
/// Opt-out of the XWayland restart.
pub const NATIVE_WAYLAND_VAR: &str = "FGSA_NATIVE_WAYLAND";

/// Why the overlay is not offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnsupportedReason {
    /// A native Wayland window cannot be placed, kept on top or made click-through.
    NativeWayland,
    /// Under gamescope (Game Mode) a window cannot be laid over the game.
    Gamescope,
    /// There is no display to open a window on.
    NoDisplay,
}

/// Whether the overlay window can be shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum OverlaySupport {
    /// It can; `xwayland` says the window is an X11 window on a Wayland session.
    Supported {
        /// The session is Wayland and the app runs under XWayland.
        xwayland: bool,
    },
    /// It cannot, and why.
    Unsupported {
        /// The reason.
        reason: UnsupportedReason,
    },
}

impl OverlaySupport {
    /// True for [`OverlaySupport::Supported`].
    pub fn is_supported(self) -> bool {
        matches!(self, Self::Supported { .. })
    }
}

fn set(env: &dyn Fn(&str) -> Option<String>, key: &str) -> bool {
    env(key).is_some_and(|value| !value.is_empty())
}

fn is_gamescope(env: &dyn Fn(&str) -> Option<String>) -> bool {
    set(env, "GAMESCOPE_WAYLAND_DISPLAY")
        || env("XDG_CURRENT_DESKTOP")
            .is_some_and(|desktop| desktop.eq_ignore_ascii_case("gamescope"))
}

fn is_wayland_session(env: &dyn Fn(&str) -> Option<String>) -> bool {
    env("XDG_SESSION_TYPE").is_some_and(|kind| kind.eq_ignore_ascii_case("wayland"))
        || set(env, "WAYLAND_DISPLAY")
}

/// True when the first entry of `GDK_BACKEND` is `x11`.
fn gdk_backend_is_x11(env: &dyn Fn(&str) -> Option<String>) -> bool {
    env("GDK_BACKEND").is_some_and(|list| {
        list.split(',')
            .next()
            .is_some_and(|first| first.trim().eq_ignore_ascii_case("x11"))
    })
}

/// Whether the process should restart itself under XWayland before opening any window.
pub fn should_reexec_under_xwayland(env: &dyn Fn(&str) -> Option<String>) -> bool {
    is_wayland_session(env)
        && set(env, "DISPLAY")
        && !set(env, "GDK_BACKEND")
        && !set(env, NATIVE_WAYLAND_VAR)
        && !set(env, REEXEC_MARKER)
        && !is_gamescope(env)
}

/// Whether the overlay window works for this environment (as the process runs now, after any
/// restart).
pub fn overlay_support(env: &dyn Fn(&str) -> Option<String>) -> OverlaySupport {
    if is_gamescope(env) {
        return OverlaySupport::Unsupported {
            reason: UnsupportedReason::Gamescope,
        };
    }
    if is_wayland_session(env) {
        return if set(env, "DISPLAY") && gdk_backend_is_x11(env) {
            OverlaySupport::Supported { xwayland: true }
        } else {
            OverlaySupport::Unsupported {
                reason: UnsupportedReason::NativeWayland,
            }
        };
    }
    if set(env, "DISPLAY") {
        OverlaySupport::Supported { xwayland: false }
    } else {
        OverlaySupport::Unsupported {
            reason: UnsupportedReason::NoDisplay,
        }
    }
}

/// The language the desktop shows messages in, as a BCP 47 tag (`zh-TW`), read the way gettext
/// does: the first entry of `LANGUAGE`, then `LC_ALL`, `LC_MESSAGES`, `LANG`. The webview's own
/// `navigator.languages` follows `LC_CTYPE` instead, which input-method setups often leave as
/// `en_US` on an otherwise Chinese desktop. `None` when nothing but `C` / `POSIX` is set.
pub fn message_locale(env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let language = env("LANGUAGE").unwrap_or_default();
    let candidates = language.split(':').map(str::to_owned).chain(
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(env),
    );
    for candidate in candidates {
        // "zh_TW.UTF-8@modifier" -> "zh_TW"
        let name = candidate
            .split(['.', '@'])
            .next()
            .unwrap_or_default()
            .trim();
        if name.is_empty() || name == "C" || name == "POSIX" {
            continue;
        }
        return Some(name.replace('_', "-"));
    }
    None
}

/// The real environment as a lookup.
pub fn system_env(key: &str) -> Option<String> {
    std::env::var(key).ok()
}

/// Restarts the process with `GDK_BACKEND=x11` when [`should_reexec_under_xwayland`] says so.
/// Returns only when no restart was needed or the restart failed (the app then runs as it is
/// and reports the overlay as unsupported).
pub fn reexec_if_needed() {
    if !should_reexec_under_xwayland(&system_env) {
        return;
    }
    let Ok(program) = std::env::current_exe() else {
        return;
    };
    let error = Command::new(program)
        .args(std::env::args_os().skip(1))
        .env("GDK_BACKEND", "x11")
        .env(REEXEC_MARKER, "1")
        .exec();
    eprintln!("cannot restart under XWayland: {error}");
}

/// The main GPU for the top bar's label (the page builds the words from these fields).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GpuInfo {
    /// `amd`, `nvidia` or `intel`.
    pub vendor: &'static str,
    /// AMD generation: `vega`, `rdna1`, `rdna2`, `rdna3`, `rdna35`, `rdna4`, `other`.
    pub family: Option<&'static str>,
    /// The product name the driver reports; may be empty.
    pub name: String,
    /// Built into the processor.
    pub apu: bool,
}

/// The label data of a detected GPU.
pub fn gpu_info(gpu: &Gpu) -> GpuInfo {
    GpuInfo {
        vendor: match gpu.vendor {
            Vendor::Amd => "amd",
            Vendor::Nvidia => "nvidia",
            Vendor::Intel => "intel",
        },
        family: gpu.family().map(|family| match family {
            GpuFamily::Vega => "vega",
            GpuFamily::Rdna1 => "rdna1",
            GpuFamily::Rdna2 => "rdna2",
            GpuFamily::Rdna3 => "rdna3",
            GpuFamily::Rdna35 => "rdna35",
            GpuFamily::Rdna4 => "rdna4",
            GpuFamily::Other => "other",
        }),
        name: gpu.name.clone(),
        apu: gpu.apu,
    }
}

/// The GPU games most likely use, read from sysfs below `sys_root`.
pub fn detect_gpu(sys_root: &Path) -> Option<GpuInfo> {
    let gpus = gpu::detect(sys_root);
    gpu::main_gpu(&gpus).map(gpu_info)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        move |key| map.get(key).cloned()
    }

    #[test]
    fn a_gpu_becomes_label_data() {
        let mut gpu = Gpu::new(Vendor::Amd, 0x744c, Some(gpu::Gfx::new(11, 0, 0)));
        gpu.name = "Radeon RX 7900 XTX".to_owned();
        let info = gpu_info(&gpu);
        assert_eq!(info.vendor, "amd");
        assert_eq!(info.family, Some("rdna3"));
        assert_eq!(info.name, "Radeon RX 7900 XTX");
        let nvidia = gpu_info(&Gpu::new(Vendor::Nvidia, 0x2684, None));
        assert_eq!((nvidia.vendor, nvidia.family), ("nvidia", None));
    }

    #[test]
    fn no_sysfs_means_no_gpu() {
        assert_eq!(detect_gpu(Path::new("/nonexistent-fgsa-sys-root")), None);
    }

    #[test]
    fn x11_session_supports_the_overlay_without_restart() {
        let e = env(&[("XDG_SESSION_TYPE", "x11"), ("DISPLAY", ":0")]);
        assert!(!should_reexec_under_xwayland(&e));
        assert_eq!(
            overlay_support(&e),
            OverlaySupport::Supported { xwayland: false }
        );
    }

    #[test]
    fn wayland_with_xwayland_restarts_once_then_supports_it() {
        let before = env(&[
            ("XDG_SESSION_TYPE", "wayland"),
            ("WAYLAND_DISPLAY", "wayland-1"),
            ("DISPLAY", ":0"),
        ]);
        assert!(should_reexec_under_xwayland(&before));
        assert_eq!(
            overlay_support(&before),
            OverlaySupport::Unsupported {
                reason: UnsupportedReason::NativeWayland
            }
        );
        let after = env(&[
            ("XDG_SESSION_TYPE", "wayland"),
            ("WAYLAND_DISPLAY", "wayland-1"),
            ("DISPLAY", ":0"),
            ("GDK_BACKEND", "x11"),
            (REEXEC_MARKER, "1"),
        ]);
        assert!(!should_reexec_under_xwayland(&after));
        assert_eq!(
            overlay_support(&after),
            OverlaySupport::Supported { xwayland: true }
        );
    }

    #[test]
    fn native_wayland_opt_out_and_explicit_backend_are_respected() {
        let opted_out = env(&[
            ("WAYLAND_DISPLAY", "wayland-0"),
            ("DISPLAY", ":0"),
            (NATIVE_WAYLAND_VAR, "1"),
        ]);
        assert!(!should_reexec_under_xwayland(&opted_out));
        assert!(!overlay_support(&opted_out).is_supported());
        let explicit = env(&[
            ("XDG_SESSION_TYPE", "wayland"),
            ("DISPLAY", ":0"),
            ("GDK_BACKEND", "wayland"),
        ]);
        assert!(!should_reexec_under_xwayland(&explicit));
        assert!(!overlay_support(&explicit).is_supported());
    }

    #[test]
    fn wayland_without_xwayland_is_unsupported() {
        let e = env(&[
            ("XDG_SESSION_TYPE", "wayland"),
            ("WAYLAND_DISPLAY", "wayland-0"),
        ]);
        assert!(!should_reexec_under_xwayland(&e));
        assert_eq!(
            overlay_support(&e),
            OverlaySupport::Unsupported {
                reason: UnsupportedReason::NativeWayland
            }
        );
    }

    #[test]
    fn gamescope_never_shows_a_window() {
        let e = env(&[
            ("GAMESCOPE_WAYLAND_DISPLAY", "gamescope-0"),
            ("WAYLAND_DISPLAY", "gamescope-0"),
            ("DISPLAY", ":1"),
        ]);
        assert!(!should_reexec_under_xwayland(&e));
        assert_eq!(
            overlay_support(&e),
            OverlaySupport::Unsupported {
                reason: UnsupportedReason::Gamescope
            }
        );
    }

    #[test]
    fn no_display_at_all_is_unsupported() {
        let e = env(&[]);
        assert_eq!(
            overlay_support(&e),
            OverlaySupport::Unsupported {
                reason: UnsupportedReason::NoDisplay
            }
        );
    }

    #[test]
    fn gdk_backend_list_uses_its_first_entry() {
        let e = env(&[
            ("XDG_SESSION_TYPE", "wayland"),
            ("DISPLAY", ":0"),
            ("GDK_BACKEND", "x11,wayland"),
        ]);
        assert!(overlay_support(&e).is_supported());
    }

    #[test]
    fn message_locale_follows_gettext_order_and_ignores_lc_ctype() {
        let e = env(&[("LANG", "zh_TW.UTF-8"), ("LC_CTYPE", "en_US.UTF-8")]);
        assert_eq!(message_locale(&e).as_deref(), Some("zh-TW"));
        let e = env(&[("LANG", "en_US.UTF-8"), ("LC_MESSAGES", "zh_TW.UTF-8")]);
        assert_eq!(message_locale(&e).as_deref(), Some("zh-TW"));
        let e = env(&[("LANG", "zh_TW.UTF-8"), ("LC_ALL", "en_GB.UTF-8@euro")]);
        assert_eq!(message_locale(&e).as_deref(), Some("en-GB"));
        let e = env(&[("LANGUAGE", ":zh_TW:en"), ("LANG", "en_US.UTF-8")]);
        assert_eq!(message_locale(&e).as_deref(), Some("zh-TW"));
        let e = env(&[("LANGUAGE", ""), ("LC_ALL", "C"), ("LANG", "POSIX")]);
        assert_eq!(message_locale(&e), None);
        assert_eq!(message_locale(&env(&[])), None);
    }
}
