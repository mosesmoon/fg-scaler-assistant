// 區域 `logs`：遊戲卡片的「記錄檔」分頁。

export default {
  "logs.panel.name": "記錄檔",
  "logs.which": "記錄檔",
  "logs.refresh": "重新整理",
  "logs.openLocation": "開啟檔案位置",
  "logs.autoRefresh": "遊戲執行中：開著這個分頁時，記錄每隔幾秒會自動更新。",
  "logs.truncated": "已截斷：只顯示檔案最後的 {kib} KiB。",
  "logs.textLabel": "{file} 的內容",
  "logs.problemMarker": "問題行：",
  "logs.empty.title": "還沒有記錄檔",
  "logs.empty.body": "請先開一次遊戲。OptiScaler 與 HelixSR 會在遊戲執行時寫入記錄。",
  "logs.summary.version": "HelixSR {version}",
  "logs.summary.wave": "Wave 大小 {lanes}",
  "logs.summary.noProblems": "沒有問題行",
  "logs.summary.problems": "{count} 行有問題",
  "logs.summary.problemsLabel": "記錄中的問題行",
} satisfies Record<string, string>;
