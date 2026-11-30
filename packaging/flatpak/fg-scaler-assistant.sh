#!/bin/sh
# Entry point inside the Flatpak sandbox.
#
# Inside the sandbox XDG_CONFIG_HOME / XDG_DATA_HOME point into ~/.var/app/<id>, but
# the app must read and write the host's directories (Steam, MAKO, its own state).
# It looks at HOST_XDG_CONFIG_HOME / HOST_XDG_DATA_HOME for that (crates/fgsa-core hostenv).
# HOME is the real home directory inside the sandbox, so the defaults below are the host's
# directories unless the host moved them and exported the variables (then they win).
export HOST_XDG_CONFIG_HOME="${HOST_XDG_CONFIG_HOME:-$HOME/.config}"
export HOST_XDG_DATA_HOME="${HOST_XDG_DATA_HOME:-$HOME/.local/share}"
exec /app/bin/fgsa-desktop "$@"
