// Strings that belong to the app shell and are not in `@fgsa/ui`'s dictionary: the start-up and
// fatal-error screens, the overlay sentences, and fallbacks for the backend's `error.*`, `log.*`
// and `progress.*` keys (the shared dictionary has none of them yet; when it gains them they win,
// see `errors.ts`). English and Taiwan Traditional Chinese, the same keys in both.

import { format, useI18n, type Language, type Params } from "@fgsa/ui";

export const messagesEn = {
  "startup.settings": "Reading settings…",
  "startup.scan": "Scanning Steam, Heroic and Lutris…",
  "startup.sync": "Updating MAKO profiles…",
  "startup.retry": "Try again",
  "fatal.title": "The app could not start",
  "fatal.body": "The backend failed to open. Nothing was changed.",
  "fatal.detail": "Details",
  "page.empty": "{page} is not built yet",
  "page.emptyBody": "This screen is added by a later step.",
  "page.games": "Games",
  "page.updates": "Components & updates",
  "page.tools": "Tools",
  "page.settings": "Settings",
  "page.firstRun": "First-time setup",
  "gpu.label": "GPU: {name}",
  "gpu.unknown": "GPU not detected",
  "gpu.amdFamily.vega": "AMD Vega",
  "gpu.amdFamily.rdna1": "AMD RDNA 1",
  "gpu.amdFamily.rdna2": "AMD RDNA 2",
  "gpu.amdFamily.rdna3": "AMD RDNA 3",
  "gpu.amdFamily.rdna35": "AMD RDNA 3.5",
  "gpu.amdFamily.rdna4": "AMD RDNA 4",
  "gpu.amdFamily.other": "AMD",
  "gpu.nvidia": "NVIDIA",
  "gpu.intel": "Intel",
  "topbar.updateAllTip": "{components} components and {games} games can be updated",
  "overlay.makoLoaded": "MAKO FG {detail}",
  "overlay.makoLoadedPlain": "MAKO FG running",
  "overlay.makoScalingOnly": "MAKO running (frame generation is off)",
  "overlay.makoWaiting": "MAKO loaded, waiting for the game",
  "overlay.makoNotLoaded": "MAKO did not load",
  "overlay.mode.fixed": "×{multiplier}",
  "overlay.mode.adaptive": "adaptive {target} FPS (up to ×{max})",
  "overlay.mode.adaptiveRefresh": "adaptive to the display (up to ×{max})",
  "overlay.upscalerLoaded": "{name} loaded",
  "overlay.upscalerWaiting": "{name} installed",
  "overlay.upscalerNotLoaded": "{name} did not load",
  "overlay.upscalerNameless": "Upscaler",
  "overlay.select.dlss_fsr_or_xess": "Select DLSS, FSR or XeSS in the game's graphics settings; it loads after that.",
  "overlay.select.dlss": "Select DLSS in the game's graphics settings; it loads after that.",
  "overlay.select.amd_fsr": "Select AMD FSR in the game's graphics settings; it loads after that.",
  "overlay.hintMakoNotLoaded": "Check the game's launch options in the app.",
  "overlay.hintUpscalerNotLoaded": "Check the game's files in the app.",
  "overlay.warningTitle": "Nothing has loaded after 90 seconds",
  "error.fallback": "Something went wrong ({code})",
  "error.internal": "An internal error occurred",
  "error.busy": "Another change is still running ({running})",
  "error.invalid_params": "The request was not valid",
  "error.method_not_found": "The backend does not know {method}",
  "error.not_found": "{kind} {id} was not found",
  "error.game_running": "The game is running. Close it first.",
  "error.steam_must_close": "Steam has to be closed first",
  "error.launcher_must_close": "{launcher} has to be closed first",
  "error.state_error": "The saved state could not be read or written",
  "error.host_error": "A system command failed ({reason})",
  "error.download_failed": "A download failed",
  "error.needs_confirmation": "This needs your confirmation first",
  "log.generic.ok": "{method} done",
  "log.generic.failed": "{method} failed ({code})",
  "progress.generic": "Working…",
} as const;

export type MessageKey = keyof typeof messagesEn;

export const messagesZhTW: Readonly<Record<MessageKey, string>> = {
  "startup.settings": "正在讀取設定…",
  "startup.scan": "正在掃描 Steam、Heroic 與 Lutris…",
  "startup.sync": "正在更新 MAKO 設定檔…",
  "startup.retry": "再試一次",
  "fatal.title": "無法啟動",
  "fatal.body": "後端無法開啟，沒有變更任何東西。",
  "fatal.detail": "詳細資料",
  "page.empty": "{page}尚未完成",
  "page.emptyBody": "這個畫面會在後續步驟加入。",
  "page.games": "遊戲",
  "page.updates": "元件與更新",
  "page.tools": "工具",
  "page.settings": "設定",
  "page.firstRun": "首次設定",
  "gpu.label": "顯示卡：{name}",
  "gpu.unknown": "找不到顯示卡",
  "gpu.amdFamily.vega": "AMD Vega",
  "gpu.amdFamily.rdna1": "AMD RDNA 1",
  "gpu.amdFamily.rdna2": "AMD RDNA 2",
  "gpu.amdFamily.rdna3": "AMD RDNA 3",
  "gpu.amdFamily.rdna35": "AMD RDNA 3.5",
  "gpu.amdFamily.rdna4": "AMD RDNA 4",
  "gpu.amdFamily.other": "AMD",
  "gpu.nvidia": "NVIDIA",
  "gpu.intel": "Intel",
  "topbar.updateAllTip": "有 {components} 個元件與 {games} 款遊戲可以更新",
  "overlay.makoLoaded": "MAKO FG {detail}",
  "overlay.makoLoadedPlain": "MAKO FG 運作中",
  "overlay.makoScalingOnly": "MAKO 運作中（補幀已關閉）",
  "overlay.makoWaiting": "MAKO 已載入，等待遊戲",
  "overlay.makoNotLoaded": "MAKO 沒有載入",
  "overlay.mode.fixed": "×{multiplier}",
  "overlay.mode.adaptive": "自適應 {target} FPS（最高 ×{max}）",
  "overlay.mode.adaptiveRefresh": "跟隨螢幕更新率（最高 ×{max}）",
  "overlay.upscalerLoaded": "{name} 已載入",
  "overlay.upscalerWaiting": "{name} 已安裝",
  "overlay.upscalerNotLoaded": "{name} 沒有載入",
  "overlay.upscalerNameless": "升頻",
  "overlay.select.dlss_fsr_or_xess": "在遊戲的畫面設定選擇 DLSS、FSR 或 XeSS 後才會載入。",
  "overlay.select.dlss": "在遊戲的畫面設定選擇 DLSS 後才會載入。",
  "overlay.select.amd_fsr": "在遊戲的畫面設定選擇 AMD FSR 後才會載入。",
  "overlay.hintMakoNotLoaded": "請到應用程式檢查這款遊戲的啟動選項。",
  "overlay.hintUpscalerNotLoaded": "請到應用程式檢查這款遊戲的檔案。",
  "overlay.warningTitle": "啟動 90 秒後仍未載入",
  "error.fallback": "發生錯誤（{code}）",
  "error.internal": "發生內部錯誤",
  "error.busy": "另一項變更還在進行（{running}）",
  "error.invalid_params": "要求的內容不正確",
  "error.method_not_found": "後端不認得 {method}",
  "error.not_found": "找不到 {kind} {id}",
  "error.game_running": "遊戲執行中，請先結束遊戲",
  "error.steam_must_close": "需要先關閉 Steam",
  "error.launcher_must_close": "需要先關閉 {launcher}",
  "error.state_error": "無法讀取或寫入已儲存的狀態",
  "error.host_error": "系統指令失敗（{reason}）",
  "error.download_failed": "下載失敗",
  "error.needs_confirmation": "需要先經過你的確認",
  "log.generic.ok": "{method} 完成",
  "log.generic.failed": "{method} 失敗（{code}）",
  "progress.generic": "處理中…",
};

const dictionaries: Record<Language, Readonly<Record<string, string>>> = { en: messagesEn, "zh-TW": messagesZhTW };

/** Looks a key up in the shell's own dictionary; `undefined` when there is none. */
export function lookupMessage(language: Language, key: string, params?: Params): string | undefined {
  const text = dictionaries[language][key];
  return text === undefined ? undefined : format(text, params, language);
}

/** `msg("startup.scan")`: the shell's own strings for the current language. */
export type MessageFunction = (key: MessageKey, params?: Params) => string;

/** The shell's own strings (`startup.*`, `fatal.*`, `overlay.*`, ...) for the language of the provider. */
export function useMessages(): MessageFunction {
  const { language } = useI18n();
  return (key, params) => lookupMessage(language, key, params) ?? key;
}
