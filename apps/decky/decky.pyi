"""Type stub of the ``decky`` module that Decky Loader provides to ``main.py`` at run time.

Only the names this plugin uses are listed (the full module is documented by Decky's plugin
template). The tests put a small fake with the same names into ``sys.modules``.
"""

import logging
from typing import Any

HOME: str
"""Home of the user the process runs as (``/root`` when the plugin has the ``root`` flag)."""

USER: str
"""Name of the user the process runs as."""

DECKY_USER: str
"""The user whose home Decky lives in, e.g. ``deck``."""

DECKY_USER_HOME: str
"""That user's home, e.g. ``/home/deck``."""

DECKY_HOME: str
"""The root of Decky's folder, e.g. ``/home/deck/homebrew``."""

DECKY_PLUGIN_DIR: str
"""This plugin's folder."""

DECKY_PLUGIN_NAME: str
DECKY_PLUGIN_VERSION: str

DECKY_PLUGIN_SETTINGS_DIR: str
"""Where the plugin may keep settings (created by Decky)."""

DECKY_PLUGIN_RUNTIME_DIR: str
"""Where the plugin may keep runtime data (created by Decky)."""

DECKY_PLUGIN_LOG_DIR: str
"""Where the plugin may keep logs (created by Decky)."""

logger: logging.Logger
"""Writes to the plugin's log file."""

async def emit(event: str, *args: Any) -> None:
    """Sends an event to the plugin's frontend (``addEventListener(event, ...)``)."""
