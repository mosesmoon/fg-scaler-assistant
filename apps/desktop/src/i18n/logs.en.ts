// Area `logs`: the game card's logs panel.

export default {
  "logs.panel.name": "Logs",
  "logs.which": "Log file",
  "logs.refresh": "Refresh",
  "logs.openLocation": "Open file location",
  "logs.autoRefresh": "The game is running: this log refreshes every few seconds while this tab is open.",
  "logs.truncated": "Truncated: showing the last {kib} KiB of the file.",
  "logs.textLabel": "Text of {file}",
  "logs.problemMarker": "Problem line:",
  "logs.empty.title": "No log yet",
  "logs.empty.body": "Start the game once. OptiScaler and HelixSR write their logs while the game runs.",
  "logs.summary.version": "HelixSR {version}",
  "logs.summary.wave": "Wave size {lanes}",
  "logs.summary.noProblems": "No problem lines",
  "logs.summary.problems": "{count, plural, one {# problem line} other {# problem lines}}",
  "logs.summary.problemsLabel": "Problem lines of the log",
} satisfies Record<string, string>;
