// Area `mako`: the game card's MAKO settings panel (owner: the MAKO panel task).

export default {
  "mako.panel.name": "MAKO settings",
  "mako.loading": "Loading MAKO settings…",
  "mako.profile": "Profile “{name}”",
  "mako.intro":
    "Most settings apply while the game runs; those tagged Restart apply the next time the game starts. This only changes this game's own profile, never the default profile “{name}”.",
  "mako.older": "Some options need MAKO Renderer 5.0 and are not shown for the installed version.",

  "mako.notManaged.title": "Turn on MAKO for this game first",
  "mako.notManaged.body": "MAKO settings belong to the game's own MAKO profile. Turn MAKO on for this game in the Frame generation tab, then come back here.",
  "mako.notManaged.action": "Go to Frame generation",
  "mako.notInstalled.title": "MAKO Renderer is not installed",
  "mako.notInstalled.body": "Install MAKO Renderer on the Components page; its settings can be edited here afterwards.",
  "mako.notInstalled.action": "Open Components",
  "mako.configMissing.title": "MAKO has no configuration yet",
  "mako.configMissing.body": "The MAKO configuration file {path} does not exist. Start MAKO once, or import the game's settings, then try again.",
  "mako.noProfile.title": "This game has no profile of its own",
  "mako.noProfile.body": "Only the default MAKO profile exists for it, and the default profile is never changed here. Turn MAKO on for this game in the Frame generation tab to create its own profile.",
  "mako.loadError.title": "The MAKO settings could not be read",

  "mako.running.title": "The game is running",
  "mako.running.body": "Most changes take effect at once. Settings tagged Restart apply the next time the game starts.",
  "mako.applied.live": "Saved. The changes apply to the running game.",
  "mako.applied.restart": "Saved. Settings tagged Restart apply the next time the game starts.",
  "mako.applied.nothing": "Nothing needed saving: the values were already set.",

  "mako.form.modifiedCount": "{count} modified",
  "mako.form.locked": "Not available with the current choices.",
  "mako.form.times": "{n}x",

  "mako.switch.title": "Apply or discard your changes?",
  "mako.switch.body": "{count} changes are not applied yet. Apply or discard them before you switch to {target}.",
  "mako.switch.apply": "Apply and switch",
  "mako.switch.discard": "Discard and switch",

  "mako.shaders.title": "Shaders (vkBasalt)",
  "mako.shaders.note": "Effects run in this order and take effect the next time the game starts. Changes are applied with the other settings.",
  "mako.shaders.none": "No effects are on.",
  "mako.shaders.unavailable": "Shader settings need the game's own MAKO profile.",
  "mako.shaders.enabledList": "Effects that are on, in order",
  "mako.shaders.switchedOffList": "Effects switched off, not applied yet",
  "mako.shaders.otherList": "Effects that are off",
  "mako.shaders.hideOthers": "Hide other effects",

  "mako.error.unknown_field": "This is not a setting of this profile.",
  "mako.error.expected_bool": "Must be on or off.",
  "mako.error.expected_number": "Must be a number.",
  "mako.error.expected_whole": "Must be a whole number.",
  "mako.error.not_allowed": "This choice is not allowed.",
  "mako.error.out_of_range": "Must be between {min} and {max}.",
  "mako.error.config.rejected": "MAKO did not accept these values. The profile was restored to what it was.",
  "mako.error.config.validator_failed": "MAKO's checker could not run, so nothing was written.",
  "mako.error.config.reserved_key": "One of the values is reserved by MAKO and cannot be changed here.",
  "mako.error.config.io": "The MAKO configuration file could not be written.",
  "mako.error.config.metadata": "The MAKO configuration file could not be checked.",
  "mako.error.shader": "The shader changes could not be saved ({reason}).",
} satisfies Record<string, string>;
