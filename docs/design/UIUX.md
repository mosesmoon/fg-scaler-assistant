# FG-Scaler 助手 — UI/UX 設計文件（D01）

> 狀態：待審（GUI 審核關卡 G1）。核准前不開始任何 GUI 實作（T16、T60 起）。
> 配套檔案：設計 token 見 [`tokens.md`](tokens.md)；概念圖見 [`mockups/index.html`](mockups/index.html)，截圖在 [`concepts/`](concepts/)。
> 概念圖中的遊戲名稱、封面、版本號與檔案大小都是虛構或示意。

---

## 1. 設計目標與原則

### 1.1 使用者

| 族群 | 環境 | 他們在意什麼 |
|---|---|---|
| **桌面 Linux 玩家** | Arch／CachyOS／Fedora 等，KDE 或 GNOME，滑鼠鍵盤，視窗約 960–1920 px 寬 | 一次看清所有遊戲（Steam、Heroic、Lutris）用了什麼；調細節；更新與修復不用動手改檔 |
| **掌機玩家** | Steam Deck、ROG Ally 等，桌面模式用觸控或手把；遊戲模式用 Decky 快速存取選單 | 在遊戲裡用手把快速開關、確認「到底有沒有生效」；不想打字、不想讀長說明 |

兩群人都不一定懂 OptiScaler 檔名、WINEDLLOVERRIDES 或 Vulkan 圖層。介面要讓他們**不懂這些也能正確使用**，懂的人能在「詳細資訊」看到完整細節。

### 1.2 一到兩個動作就要能完成的事

| 任務 | 桌面版 | Decky |
|---|---|---|
| 替一款遊戲開啟 MAKO 補幀 | 按卡片的「補幀」槽位 → 打開「使用 MAKO」 | 遊戲頁「使用 MAKO」開關（1 個動作） |
| 選或換升頻方式 | 按「升頻」槽位 → 選一項（需要時再確認一次） | 「升頻方式」下拉 → 選一項 |
| 看遊戲現在實際載入了什麼 | 不用操作：執行中的卡片直接顯示 | 不用操作：打開面板就是目前的遊戲 |
| 遊戲更新後修復 | 卡片上的「修復」 | 遊戲頁的「修復」 |
| 更新所有東西 | 頂列「全部更新」→ 確認 | 更新頁「全部更新」→ 確認 |

### 1.3 設計原則

1. **補幀與升頻永遠分開呈現。** 兩個概念各有固定的顏色、圖示與文字標籤（補幀＝紫、疊格圖示；升頻＝藍、放大圖示），出現在卡片、展開面板、元件頁、Decky、啟動提示的同一個位置。組合狀態永遠讀成一行：「補幀 MAKO FG · 升頻 FSR 4.1 Lite Lossy」。
2. **說實話：顯示實際載入的，不只是設定的。** 執行中的遊戲顯示 MAKO 回報的狀態與 `/proc/<pid>/maps` 確認載入的 DLL；沒載入就明講，並告訴使用者下一步。
3. **不靠顏色單獨傳達狀態。** 每個狀態都有「圖示＋文字＋形狀」（實線／虛線／點線邊、左側色條的樣式）。
4. **不能用的選項不藏起來，而是反灰並寫出原因**（繪圖 API、GPU、需要先建置 HelixSR、需要 Lossless Scaling）。只有完全無關的東西（例如非 AMD GPU 上的「AMD 原生」）才可以在設定裡選擇隱藏。
5. **有風險才問，問的時候講清楚後果與還原方式**；安全的選項是預設按鈕。可逆且是恢復使用者原本選擇的動作（修復）不額外確認。
6. **修改前先說明會發生什麼**（計畫列）：會換哪些檔、要下載多少、啟動選項會不會改。
7. **延續 Liquid Glass，但清晰優先。** 玻璃與光暈只做氛圍；文字一律在足夠不透明的底上，對比符合 WCAG AA。

---

## 2. 資訊架構

### 2.1 桌面版畫面地圖

```
FG-Scaler 助手（單一視窗）
├─ 頂列：App 名稱 · 主要分頁 · 啟動器寫入狀態 · GPU · 全部更新（N）· 重新掃描
├─ 遊戲（預設頁）
│   ├─ 提示列（外部安裝、離線、MAKO Renderer 未安裝、掃描錯誤）
│   ├─ 工具列：搜尋 · 狀態篩選 · 啟動器篩選 · 排序
│   ├─ 遊戲卡片清單
│   │   └─ 展開卡片的分頁
│   │       ├─ 補幀與升頻（兩欄：補幀｜升頻）
│   │       ├─ MAKO 設定（只有啟用 MAKO 的遊戲）
│   │       ├─ 詳細資訊（API、內建升頻、exe 資料夾、OptiScaler 檔名、啟動入口、啟動選項、HelixSR 設定）
│   │       └─ 記錄檔（OptiScaler.log、helixsr.log、MAKO 狀態）
│   └─ 活動紀錄抽屜（底部，可展開）
├─ 元件與更新：版本清單狀態 · 補幀元件 · 升頻元件 · 建置工具 · 遊戲裡的舊版
├─ 工具：MAKO Flatpak 遊戲 · Remote Play · 診斷 · 殘留檔清理 · 其他工具的安裝（集中接手）· 重新匯入舊資料 · 手動加入遊戲資料夾
├─ 設定：語言 · 主題 · 遊戲啟動提示 · FSR 4.1 版本（自動／手動）· HelixSR 資料夾 · 隱藏不適用的選項 · 移除 MAKO Renderer／下載檔 · 關於與授權
└─ 首次啟動精靈（只在第一次，或從設定重新執行）
```

**為什麼這樣分：**

- **以遊戲為中心。** 使用者的問題幾乎都是「這款遊戲要開什麼」，所以補幀、升頻、MAKO 細項、修復、移除都放在遊戲卡片裡，不另開「後端」頁。
- **元件獨立一頁。** 下載、版本、HelixSR 建置跟哪款遊戲無關，而且耗時；放一頁可以集中顯示進度，也讓「全部更新」有一個清楚的落點。
- **工具頁收納低頻功能。** Flatpak、Remote Play、診斷、殘留清理一年用幾次，不該佔卡片空間。
- **頂部分頁而不是側欄。** 960 px 寬時側欄會吃掉封面與兩欄面板的空間；四個分頁放得下中英文。

### 2.2 Decky 畫面地圖

```
快速存取選單 › FG-Scaler
├─ 遊戲：目前遊戲（來源標示）· 組合一行 · 實際狀態 · 補幀（使用 MAKO、倍數）· 升頻（方式）· 修復／更新 · 選擇其他遊戲
├─ MAKO：設定組 · 模式 · 目標 FPS · Flow · MAKO FG 模式 · 縮放 · 著色器開關 · 顯示所有 MAKO 設定
├─ 更新：全部更新 · 元件清單（精簡）· 下載並建置 HelixSR
└─ 設定：遊戲啟動通知 · 語言 · FSR 4.1 版本 · Remote Play · 「請用桌面版」清單 · 版本
```

詳見第 7 節。

---

## 3. 核心流程

符號：◆ 決策點；☐ 確認對話框（編號對應 `06-dialogs.html`）。

### 3.1 首次啟動

1. 開啟 App → 精靈「1 語言與外觀」：語言預設跟隨系統（zh-TW 或 English），主題預設「自動」。
2. 「2 掃描遊戲」：平行掃描 Steam（含非 Steam 捷徑）、Heroic（Epic、GOG、Amazon、側載）、Lutris，逐項顯示進度；同時偵測 GPU、每款遊戲的繪圖 API、內建升頻與反作弊。
   - ◆ 一個啟動器都沒找到 → 空狀態「找不到 Steam、Heroic 或 Lutris」，提供「重新掃描」與「手動加入遊戲資料夾」。
   - ◆ 某個遊戲庫在未連接的硬碟 → 那些遊戲標示「遊戲庫未連接」，不動它們的設定。
   - ◆ 某個啟動器讀取失敗 → 繼續其他啟動器，完成頁列出錯誤與「檢視記錄」。
3. 「3 匯入與接手」：
   - ◆ 找到 MAKO 助手或 Scaler 助手的 `state.json` → 預設勾選匯入（列出遊戲數與項目）。
   - ◆ 找到 Decky Framegen、HelixSR Manager、MAKO Decky、DMFG 的安裝 → 只列出數量；接手留到遊戲列表逐款決定（見 3.7）。
   - ◆ 偵測到系統套件 `mako-renderer-bin` 或 MAKO Decky 管理的 MAKO → 說明「只使用、不覆蓋」；MAKO Decky 外掛與本外掛同時啟用時提示衝突。
4. 「4 下載元件」：依 GPU 預先勾選（MAKO Renderer；OptiScaler＋對應 GPU 的 FSR 4.1 DLL）。Lossless Scaling 只偵測、不下載。
   - 勾選並按「下載並安裝（N MB）」即視為同意這一批下載（這一步本身就是 ☐① 的內容，不再另外彈出）。
   - ◆ 勾了 AMD FSR 4.1.2 Lite → 先顯示 AMD 軟體授權並要求同意。
   - ◆ 勾了 HelixSR → 下載後在背景建置；需要 NVIDIA 的檔案時再詢問。
   - ◆ 離線 → 這一步全部反灰並說明，只能「稍後再說」。
   - 進度顯示在同一頁；單項失敗可「重試」或「略過」。
5. 「5 完成」：顯示「遊戲啟動時顯示提示」開關（預設開），按「開始使用」進入遊戲列表。
6. 任何一步都可以「稍後再說」。跳過的元件在需要時才詢問（見 3.3 的確認序列）。

### 3.2 替一款遊戲啟用 MAKO

1. 在卡片按「補幀」槽位（或展開卡片 → 補幀欄）。
2. 打開「在這款遊戲使用 MAKO」。
   - ◆ MAKO Renderer 未安裝 → ☐①（下載 MAKO Renderer），同意後安裝，再繼續。
   - ◆ 由系統套件提供 → 直接使用。
3. 偵測遊戲實際執行的程式（處理啟動器與 Unreal `*-Shipping.exe`）。
   - ◆ 偵測不到 → 補幀欄顯示「找不到遊戲執行檔」並提供「選擇執行檔…」（在詳細資訊分頁）。
4. 寫入啟動設定（加入 `mako-launch`，保留原本內容），方式依啟動器狀態（見 3.9）。
5. 以預設設定檔 `mako` 為範本建立這款遊戲的設定檔。
   - ◆ 預設設定檔也比對到這個程式 → 自動從 `mako` 移除，活動紀錄記一行。
   - ◆ 另一款遊戲的設定檔也比對到 → 顯示提示，不自動修改。
6. 用 `mako-cli validate` 驗證。◆ 失敗 → 自動還原並顯示錯誤。
7. 卡片槽位變成「補幀 MAKO FG · 固定 ×2」（或預設值），補幀欄出現模型、模式、倍數與「完整 MAKO 設定」。

相關情況：啟動選項已經有 `mako-launch` 但沒有設定檔 → 卡片狀態「已加入但沒有 MAKO 設定檔」，主要按鈕「匯入設定」。

### 3.3 選擇或切換升頻方式

1. 按卡片「升頻」槽位（彈出精簡選單）或展開卡片 → 升頻欄。
2. 選項依「遊戲（API、內建升頻、反作弊）× GPU × 已有元件」計算；不能用的反灰並寫原因，推薦項標「推薦」。
3. 選一項 → 計畫列說明會發生什麼（例：「先移除 FSR 3 並還原檔案，再放入新的 DLL（下載 9 MB）。啟動選項不需要改。補幀不受影響。」），按「切換到 ⋯」／「安裝 ⋯」。
4. 確認序列（只出現適用的，依此順序）：
   1. ◆ 遊戲執行中 → 不能切換：「請先結束遊戲」。
   2. ◆ 有反作弊 → ☐③。
   3. ◆ 實驗性（ANR FG）→ ☐④。
   4. ◆ 需要下載 → ☐①（AMD Lite 含 AMD 授權）。
   5. ◆ 第一次用 Lossy 或 Lite Lossy → ☐②（每種各一次）。
   6. ◆ HelixSR 尚未建置 → 不在這裡建置；選項本身已反灰，連結「前往元件與更新建置」。
   7. ◆ 需要寫啟動選項且啟動器必須關閉 → ☐⑤ 或 ☐⑤-b（一定在改任何遊戲檔案之前）。
5. 執行：移除目前的升頻並還原 → 安裝新的 → 寫啟動選項 → 逐位元組驗證。
   - ◆ 任一步失敗 → 回到切換前的狀態，卡片顯示錯誤與「檢視記錄」。
6. 完成：槽位更新；升頻欄頂部顯示「在遊戲中選擇 DLSS、FSR 或 XeSS」這類遊戲內提示。

同一家族之間切換（FSR 4.1 各版本、FSR 3）只換 DLL 與 `OptiScaler.ini`，計畫列會這樣說明。

### 3.4 MAKO ＋ 升頻組合

- 兩者互相獨立，先後順序不影響結果；各自開關、各自移除，啟動選項的增刪可交換。
- 卡片永遠兩個槽位並列；只開一個時，另一個顯示虛線框「關閉」或「遊戲原本的」。
- 連續操作兩者、且都需要關閉 Steam 才能寫入時：第二次操作不再彈一次 ☐⑤，而是把待寫入的項目合併成一個清單，一次關閉 Steam 寫完。
- ◆ 選 ANR FG 時 MAKO 也開著 → 計畫列提示「兩種補幀同時開啟」，建議在 MAKO 設定關閉「啟用補幀」只用縮放或著色器（不強制；見待決定事項）。

### 3.5 元件與更新：「全部更新」

1. 頂列「全部更新（N）」或元件頁的同名按鈕；N＝有新版的元件數＋使用舊版的遊戲數（按鈕文字寫出兩者）。
2. 確認對話框列出：要下載的元件（版本、大小、來源）與要更新的遊戲。一次同意整批。
3. 依序：下載並核對 → 解開到元件庫 → MAKO Renderer 更新後重新登錄 Vulkan 圖層 → 逐款遊戲更新。
   - ◆ 遊戲執行中 → 略過，標示「結束遊戲後再更新」。
   - ◆ HelixSR 新版 → 背景建置；輪到 NVIDIA 檔案時暫停並詢問。
   - ◆ 需要寫啟動選項且 Steam 要關閉 → 一次 ☐⑤。
   - ◆ MAKO Renderer 由系統套件管理 → 不在清單內，說明請用套件管理器。
4. 結果摘要：成功 N、略過 M（原因）、失敗 K（「重試」「檢視記錄」）。
5. ◆ 離線 → 按鈕停用，說明「無法取得最新版本清單，使用內建清單（日期）」。

### 3.6 遊戲更新後修復

1. 掃描或執行中輪詢發現：被替換的檔案又變回遊戲原檔、啟動選項裡我們加的那一項不見了、或 HelixSR setup 換掉了 `ScalerAssistant` 裡的 DLL。
2. 卡片顯示「需要修復」＋一句原因；「需要處理」篩選計數加一。
3. 按「修復」：
   - 不額外確認（恢復使用者原本的選擇）；需要下載或關閉 Steam 時照 3.3／3.9。
   - 遊戲的新檔案保留為備份，再把升頻放回去、補回啟動選項。
4. 完成後卡片回到正常狀態，活動紀錄列出處理了哪些檔案。

MAKO 的執行檔路徑改變不算「需要修復」：重新掃描時自動更新比對程式，活動紀錄記一行。

### 3.7 接手其他工具的安裝

1. 掃描辨識 Decky Framegen（`<name>.b`、fgmod）、HelixSR Manager、MAKO Decky、DMFG 的安裝。
2. 卡片狀態「由 ⋯ 安裝」（點線左色條），列表頂部提示列「有 N 款遊戲由其他工具安裝」→「檢視」會篩出這些遊戲。工具頁也有集中清單。
3. 按「接手管理」→ ☐⑦ 說明會沿用哪些檔案與備份。
   - ◆ 選「接手」→ 沿用現狀，之後由本工具更新、修復與移除（移除時照原工具的備份還原）。
   - ◆ 在選單選「移除後重新安裝」→ 先照原工具的方式還原，再用本工具安裝同一項。
   - ◆ 無法辨識完整配置 → 只提供說明「請用原本的工具移除」。
4. 接手後卡片回到一般狀態。◆ 原工具（例如 MAKO Decky 外掛）仍啟用 → 頂部提示衝突。

### 3.8 移除

1. 單項：在槽位選單選「關閉」（補幀）或「不使用」（升頻）。全部：展開卡片「⋯」→「移除這款遊戲的所有設定」。
2. ☐⑥：勾選要移除的項目；「一併刪除 MAKO 設定檔」預設不勾（下次可沿用）。
3. ◆ 遊戲執行中 → 不能移除升頻（MAKO 可以，下次啟動生效）。
4. 放回所有被取代或移走的檔案、還原 `OptiScaler.ini`；啟動選項只拿掉當初加入的那一項，使用者之後改的內容保留。
5. 卡片回到「未設定」；活動紀錄列出還原的檔案數。

全域：設定頁的「移除 MAKO Renderer」（有遊戲在用時先警告並列出）、「移除下載檔」（遊戲裡的複本不受影響）。

### 3.9 啟動器執行中時寫入啟動設定

| 啟動器狀態 | 行為 |
|---|---|
| Steam 未執行 | 直接寫入 `localconfig.vdf`／`shortcuts.vdf`（先備份） |
| Steam 執行中，可即時連線 | 透過 Steam 用戶端即時寫入，不必重開 |
| Steam 執行中，無法連線 | ☐⑤：列出所有待寫入項目；「關閉 Steam 並套用」（預設勾選寫入後重新開啟 Steam）；或「我自己關閉 Steam」→ 偵測到關閉後自動繼續 |
| Heroic／Lutris 未執行 | 直接寫入（先備份） |
| Heroic／Lutris 執行中 | ☐⑤-b：請使用者關閉，偵測到關閉後自動繼續；**不代為關閉** |

- 永遠在修改任何遊戲檔案之前完成這一步；取消就什麼都不改。
- 合併遊戲寫到「實際使用的入口」（徽章標「寫入處」）。
- 頂列的啟動器 pill 隨時顯示三個啟動器的寫入方式，讓使用者事先知道會不會被要求關閉。

---

## 4. 各畫面規格

主要控制項的中英文標籤都列在各畫面的表格；未列的次要文字由 i18n 檔補齊。

### 4.1 App 殼與頂列（所有頁面）

- **目的**：導覽、隨時可見的全域狀態、全部更新入口。
- **版面**：左：App 名稱與副標；中：主要分頁；右：啟動器 pill、GPU pill、全部更新、重新掃描。960 px 時右側換到第二列。英文時分頁名稱較長，「元件與更新」在英文用「Updates」。
- **狀態**：有更新 → 「元件與更新」分頁旁琥珀色數字、頂列出現「全部更新（N）」；離線 → 版本清單 pill 改為「離線 · 內建清單」；掃描中 → 重新掃描按鈕轉圈並停用。

| 控制項 | zh-TW | English |
|---|---|---|
| App 名稱 | FG-Scaler 助手 | FG-Scaler Assistant |
| 副標 | 補幀與升頻，一個地方管理 | Frame generation and upscaling in one place |
| 分頁 | 遊戲／元件與更新／工具／設定 | Games / Updates / Tools / Settings |
| 啟動器 pill | Steam 即時寫入 · Heroic · Lutris | Steam: live writes · Heroic · Lutris |
| 全部更新 | 全部更新（N） | Update all (N) |
| 重新掃描（圖示按鈕） | 重新掃描遊戲 | Rescan games |

### 4.2 遊戲列表（`01-game-list.html`、`07-light-theme.html`）

- **目的**：一眼看清每款遊戲的補幀、升頻與是否需要處理；從這裡進行最常見的操作。
- **版面**：提示列（0–n 條）→ 工具列兩列（搜尋＋狀態篩選；啟動器篩選＋排序）→ 卡片清單 → 活動紀錄抽屜。
- **元件**：Banner、SearchField、FilterChip 群組、Select（排序）、GameCard、ActivityDrawer。
- **排序預設**：需要處理（修復、外部安裝、可更新）→ 執行中 → 已設定 → 可以升頻的 → 其他；同組依名稱（中文依筆畫）。
- **狀態**：

| 狀態 | 呈現 |
|---|---|
| 載入中（第一次掃描） | 6 張骨架卡片（封面與文字列為淡色塊），工具列可用但篩選計數顯示「…」 |
| 重新掃描中 | 保留現有清單，重新掃描按鈕轉圈；新增或消失的遊戲以活動紀錄說明 |
| 空：沒有任何遊戲 | 圖示＋「找不到遊戲」＋「找不到 Steam、Heroic 或 Lutris 的遊戲庫。」＋「重新掃描」「手動加入遊戲資料夾」 |
| 空：篩選或搜尋沒有結果 | 「沒有符合的遊戲」＋「清除篩選」 |
| 錯誤：某個啟動器讀取失敗 | 琥珀提示列「無法讀取 Lutris 遊戲庫」＋「重試」「檢視記錄」；其他遊戲照常 |
| 離線 | 資訊提示列「離線：使用內建版本清單（日期）。需要下載的項目會暫時無法使用。」 |
| MAKO Renderer 未安裝 | 資訊提示列「尚未安裝 MAKO Renderer，補幀需要它。」＋「安裝」 |
| 有外部安裝 | 資訊提示列「有 N 款遊戲由其他工具安裝」＋「檢視」 |
| 有遊戲執行中 | 卡片自動顯示實際狀態，每 3 秒更新 |
| 有遊戲需要修復／可更新 | 篩選「需要處理」顯示數字；頂列全部更新計數包含可更新的遊戲 |

| 控制項 | zh-TW | English |
|---|---|---|
| 搜尋 | 搜尋遊戲名稱或 App ID… | Search by name or App ID… |
| 狀態篩選 | 全部／已設定／未設定／需要處理／執行中 | All / Set up / Not set up / Needs attention / Running |
| 啟動器篩選 | 啟動器：Steam／Heroic／Lutris（可複選） | Launchers: Steam / Heroic / Lutris |
| 排序 | 排序：需要處理的在前／名稱 | Sort: Needs attention first / Name |
| 提示列按鈕 | 檢視／安裝／重試／檢視記錄 | View / Install / Retry / View log |
| 活動紀錄 | 活動紀錄 | Activity |

### 4.3 遊戲卡片（收合）

- **目的**：用一張卡回答四件事：這是哪款（封面、名稱、啟動器）、它能用什麼（API、內建升頻、反作弊）、現在用什麼（兩個槽位）、要不要處理（狀態標籤與主要按鈕）。
- **版面**（1280 px）：封面 168×94｜主欄｜動作欄。主欄四列：名稱＋啟動器徽章＋執行中標籤 → metadata → 槽位列 → 狀態列（或實際狀態條、進度條）。960 px 封面縮成 132×74，動作仍在右側；860 px 以下動作換到下一列。
- **槽位（ConceptSlot）**：可點，彈出精簡選單。開啟＝實線框＋概念色底；關閉＝虛線框＋次要文字；無法使用＝虛線框＋禁止圖示＋原因；安裝中＝實線框＋「（安裝中）」。
- **狀態辨識（不靠顏色）**：

| 狀態 | 狀態列標籤（圖示＋文字） | 左側色條 | 主要按鈕 |
|---|---|---|---|
| 未設定 | ○ 虛線「未設定」 | 無 | 設定（藍） |
| 已設定（只補幀、只升頻或兩者） | ✓「已設定」（可省略，槽位已說明） | 無 | — |
| 執行中 | 名稱旁「● 執行中」＋實際狀態條 | 實線青綠 | 執行中（停用） |
| 可更新 | ↑「可更新」＋原因（「HelixSR 3.3 可用」） | 實線琥珀 | 更新（琥珀） |
| 需要修復 | ⚠「需要修復」＋原因 | 紅色虛線 | 修復（青綠） |
| 由其他工具安裝 | ⇄「由 Decky Framegen 安裝」 | 藍色點線 | 接手管理（藍） |
| 安裝中／移除中 | 時鐘「安裝中 62%」＋步驟說明＋進度條 | 無 | 啟動停用 |
| 遊戲庫未連接 | ⊘「遊戲庫未連接」，整張卡淡化 | 無 | — |
| 無法升頻（只能用 MAKO） | 升頻槽位「無法使用：遊戲沒有可接手的升頻技術」，卡片淡化 | 無 | — |
| 已加入但沒有 MAKO 設定檔 | ⚠「已加入 mako-launch，但沒有設定檔」 | 無 | 匯入設定 |
| 只保留 MAKO 設定檔 | ○「只保留 MAKO 設定檔」 | 無 | 重新啟用 |

同時有多個狀態時，狀態列只顯示最優先的一個：安裝中 ＞ 需要修復 ＞ 由其他工具安裝 ＞ 可更新 ＞ 遊戲庫未連接 ＞ 未設定。「執行中」是獨立的，永遠顯示在名稱旁。

- **實際狀態條（執行中）**：「● 實際狀態」之後逐項列出，每項有自己的圖示：✓ 已載入、時鐘 尚未載入（附「在遊戲中選擇 DLSS」這類下一步）、✕ 未載入。內容來自 MAKO 的 runtime state 與 maps 偵測，例如「MAKO 運作中：自適應，目標 120（最高 ×3）」「OptiScaler 已載入（winmm.dll）」「FSR 4.1 Lite Lossy 已載入」「1 項變更需重新啟動遊戲」。

| 控制項 | zh-TW | English |
|---|---|---|
| 啟動 | 啟動 | Launch |
| 執行中 | 執行中 | Running |
| 槽位標籤 | 補幀／升頻 | Frame gen / Upscaling |
| 槽位空值 | 關閉／遊戲原本的 | Off / Game's own |
| 設定 | 設定 | Set up |
| 修復 | 修復 | Repair |
| 更新 | 更新 | Update |
| 接手管理 | 接手管理 | Take over |
| 匯入設定 | 匯入設定 | Import settings |
| 展開／收合 | 展開／收合 | Expand / Collapse |
| ⋯ 選單 | 開啟遊戲資料夾／檢視記錄／OptiScaler 檔名…／移除這款遊戲的所有設定 | Open game folder / View log / OptiScaler file name… / Remove everything from this game |

### 4.4 展開卡片：「補幀與升頻」分頁（`02-game-expanded.html`、`08-english.html`）

- **目的**：完整選擇補幀與升頻，看清楚每個選項能不能用、為什麼。
- **版面**：兩欄（補幀 1：升頻 1.25）；寬度 ≤1000 px 改上下堆疊（補幀在上）。兩欄頂端各有概念圖示、標題與一句話說明，欄的上緣有 2 px 概念色線。
- **補幀欄**：「在這款遊戲使用 MAKO」開關 → 補幀模型（MAKO FG／LSFG 品質／LSFG 效能；LSFG 需要 Lossless Scaling）→ 模式（固定倍數／自適應）→ 倍數或目標 FPS → 「正在編輯：⋯（設定組）」→「完整 MAKO 設定」按鈕 → 說明框「補幀和升頻可以同時開」。MAKO 關閉時下方欄位淡化並寫「打開 MAKO 才能選模型與倍數」。
- **升頻欄**：反作弊提示列（有的話）→ 選項清單（第 5 節）→ 計畫列（選了不同於目前的項目時出現）。
- **狀態**：遊戲執行中 → 升頻欄整欄停用，頂部說明「遊戲執行中無法切換升頻，請先結束遊戲」，補幀欄仍可調；正在套用 → 計畫列變成進度；套用失敗 → 計畫列變成錯誤說明＋「檢視記錄」；離線 → 需要下載的選項反灰、原因「離線，無法下載」。

| 控制項 | zh-TW | English |
|---|---|---|
| 分頁 | 補幀與升頻／MAKO 設定／詳細資訊／記錄檔 | Frame generation & upscaling / MAKO settings / Details / Logs |
| 欄標題 | 補幀／升頻 | Frame generation / Upscaling |
| MAKO 開關 | 在這款遊戲使用 MAKO | Use MAKO in this game |
| 補幀模型 | 補幀模型：MAKO FG／LSFG 品質／LSFG 效能 | Frame generation model: MAKO FG / LSFG Quality / LSFG Performance |
| 模式 | 固定倍數／自適應 | Fixed multiplier / Adaptive |
| 完整設定 | 完整 MAKO 設定 | All MAKO settings |
| 升頻「無」 | 不使用（遊戲原本的升頻） | None (the game's own upscaler) |
| 計畫列主按鈕 | 切換到 ⋯／安裝 ⋯ | Switch to … / Install … |
| 計畫列取消 | 取消 | Cancel |
| 目前使用標記 | 目前使用 | In use |

### 4.5 展開卡片：「MAKO 設定」分頁（`03-mako-settings.html`）

- **目的**：調整這款遊戲自己的 MAKO 設定檔，選項與 MAKO UI 相同。
- **版面**：頂列「正在編輯的設定組」分段控制（基本設定／掌機（電池）／底座（接電源））＋「MAKO 目前使用：⋯」＋設定檔名稱標籤 → 一行說明 → 三欄面板（1100 px 以下兩欄）：補幀｜自適應＋節奏與限制｜著色器＋空間縮放（收合）＋HDR 與相容性（收合）→ 待套用列（黏在底部）。
- **欄位規則**：每個欄位有標籤、控制項、一行說明；需重啟的標「需重啟」；改過但未套用的標「● 已修改」。自適應區塊只在自適應模式出現。
- **設定組**：只有 MAKO 4.5 以上且該設定檔有電池／接電源兩套時顯示三段；否則只顯示「基本設定」。有未套用變更時切換設定組 → 先問「套用或放棄目前的變更？」。
- **著色器**：「啟用著色器（需重啟）」→ 效果清單（勾選框＋名稱＋拖曳把手排序）；勾選的效果展開參數（滑桿、數值、RGB 三值），每個效果有「回復預設值」→「所有效果…」開完整清單、「＋ 自訂著色器」。
- **狀態**：沒有自己的設定檔（只用預設 `mako`）→ 整頁替換成說明與「建立這款遊戲的設定檔」；遊戲執行中 → 頂部實際狀態條仍顯示，套用後大部分即時生效；驗證失敗 → 待套用列變紅「MAKO 不接受這些值，已還原」＋細節；MAKO 版本較舊 → 不支援的欄位隱藏，頂部說明「部分選項需要 MAKO Renderer 5.0」。
- 尚未套用的變更在重新掃描或切換語言後保留。

| 控制項 | zh-TW | English |
|---|---|---|
| 設定組 | 正在編輯的設定組：基本設定／掌機（電池）／底座（接電源） | Editing: Base / Handheld (battery) / Docked (AC) |
| 目前使用 | MAKO 目前使用：⋯ | MAKO is using: … |
| 區塊 | 補幀／自適應／節奏與限制／空間縮放／HDR 與相容性／著色器（vkBasalt） | Frame generation / Adaptive / Pacing & limits / Spatial scaling / HDR & compatibility / Shaders (vkBasalt) |
| 標記 | 需重啟／已修改 | Restart / Modified |
| 待套用 | N 項變更尚未套用 | N unsaved changes |
| 按鈕 | 放棄變更／套用 | Discard / Apply |
| 著色器 | 所有效果…／＋ 自訂著色器／回復預設值 | All effects… / + Custom shader / Reset to defaults |

### 4.6 展開卡片：「詳細資訊」與「記錄檔」分頁

- **詳細資訊**：鍵值表：繪圖 API、遊戲內建的升頻技術、反作弊、`.exe` 資料夾、MAKO 比對程式、OptiScaler 檔名（可改）、啟動入口與寫入處（合併遊戲可改，見待決定事項）、目前啟動選項（等寬字，可複製）、安裝者（本工具／其他工具）。使用 HelixSR 時多一個「HelixSR 設定」表單（銳利化、int8 網路、超高效能模式的最後縮放、wave 大小；「預設」＝省略該行）。HelixSR 記錄顯示 wave32 且 GPU 為 RDNA 3 以上時，提供「設定 WaveSize = 64」。
- **記錄檔**：本次執行的 `OptiScaler.log`／`helixsr.log` 末段（等寬、可捲動、「開啟完整檔案」）。
- 動作：開啟遊戲資料夾、選擇執行檔…、選擇遊戲資料夾…（非 Steam 捷徑猜錯時）。

| 控制項 | zh-TW | English |
|---|---|---|
| 開啟資料夾 | 開啟遊戲資料夾 | Open game folder |
| 選擇執行檔 | 選擇執行檔… | Choose executable… |
| 選擇資料夾 | 選擇遊戲資料夾… | Choose game folder… |
| OptiScaler 檔名 | OptiScaler 檔名：dxgi.dll… | OptiScaler file name: dxgi.dll… |
| 複製啟動選項 | 複製 | Copy |
| HelixSR 表單 | HelixSR 設定／預設 | HelixSR settings / Default |

### 4.7 元件與更新（`04-update-center.html`）

- **目的**：所有上游套件的已安裝與最新版本、下載與建置進度、一鍵全部更新。
- **版面**：頁首（標題、版本清單 pill、上次檢查時間、「檢查更新」、「全部更新」）→ 說明一行 → 欄位標題（元件／已安裝／最新／狀態）→ 分組：補幀（MAKO Renderer、ANR FG）／升頻（OptiScaler、FSR 4.1 DLL、Valve Deck 版、AMD Lite＋nightly＋OptiPatcher、HelixSR、HelixSR 1.9.3）／建置工具／遊戲裡的舊版。1000 px 以下版本改為一列「已安裝 x · 最新 y」。
- **元件列**：圖示（概念色）、名稱＋標籤（實驗性、依 GPU 自動選擇、給某後端用）、一句用途＋「N 款遊戲使用」、兩欄版本（新版琥珀色加 ↑）、狀態或動作。
- **HelixSR 建置**：列下方展開步驟清單（✓ 完成／編號 進行中＋進度條／? 輪到時會先問你／編號 等待），以及選用項目勾選框（Preset K、HLX DLSS 的 Vulkan 核心，各註明需要的 HelixSR 版本與「建置會久很多」）。可以離開頁面，完成或需要回答時通知。
- **狀態**：已是最新（✓ chip）、可更新（琥珀「更新」）、未下載（「下載」）、下載中（百分比、大小、取消）、建置中、由系統管理（鎖圖示，說明用套件管理器）、離線（使用內建清單，下載按鈕停用並說明）、核對失敗（已刪除、沒有安裝任何東西；重試、檢視記錄）、上游有比清單更新的版本（資訊標籤「上游已有 x，等待清單更新」）。

| 控制項 | zh-TW | English |
|---|---|---|
| 檢查更新 | 檢查更新 | Check for updates |
| 全部更新 | 全部更新（N 個元件、M 款遊戲） | Update all (N components, M games) |
| 列動作 | 下載／更新／取消／取消建置／重試 | Download / Update / Cancel / Cancel build / Retry |
| 狀態 | 已是最新／可更新／未下載／下載中 N%／建置中／就緒／由系統管理 | Up to date / Update available / Not downloaded / Downloading N% / Building / Ready / Managed by system |
| HelixSR | 下載並建置 HelixSR | Download and build HelixSR |
| 遊戲裡的舊版 | 更新這 N 款遊戲 | Update these N games |

### 4.8 工具頁（未出概念圖，結構同元件頁的列表）

| 區塊 | 內容 | 主要按鈕（zh-TW／English） |
|---|---|---|
| MAKO Flatpak 遊戲 | Flatpak runtime 擴充的安裝狀態；可準備的 Flatpak 應用程式清單 | 安裝／更新／移除；準備這個應用程式（Install / Update / Remove; Prepare this app） |
| Remote Play | 覆寫是否已安裝、狀態（運作中／需要注意） | 設定 Remote Play／移除（Set up Remote Play / Remove） |
| 診斷 | 執行 MAKO 診斷、複製報告 | 執行診斷／複製報告（Run diagnostics / Copy report） |
| 其他工具的安裝 | 所有被辨識的外部安裝，逐列接手 | 接手管理（Take over） |
| 殘留檔清理 | 掃描到的殘留（哪款遊戲、哪些檔案、哪個工具留下的），先預覽 | 掃描／清理選取的項目（Scan / Clean selected） |
| 手動加入遊戲 | 選資料夾加入不在任何啟動器裡的遊戲 | 加入遊戲資料夾…（Add game folder…） |
| 匯入舊資料 | 重新匯入 MAKO 助手／Scaler 助手的 state.json | 匯入（Import） |

殘留清理一律先列出再清，刪除的是本工具或其他工具確定留下的檔案；預設移到垃圾桶而不是永久刪除。

### 4.9 設定頁

| 項目 | zh-TW | English | 備註 |
|---|---|---|---|
| 語言 | 語言：台灣正體中文／English | Language | 立即生效並記住 |
| 主題 | 主題：自動／深色／淺色 | Theme: Auto / Dark / Light | |
| 啟動提示 | 遊戲啟動時顯示提示 | Show a toast when a game starts | |
| FSR 4.1 版本 | FSR 4.1 DLL 版本：自動（依 GPU）／RX 7000／RX 6000／內建 RDNA 3 與其他 GPU／Steam Deck 與內建 RDNA 2 | FSR 4.1 DLL build: Automatic (by GPU) / … | RDNA 4 時固定為 AMD 原生並說明 |
| HelixSR 資料夾 | 使用現有的 HelixSR 資料夾… | Use an existing HelixSR folder… | |
| 隱藏不適用的選項 | 在升頻選單隱藏這台電腦用不到的選項 | Hide options this PC can't use | 預設關閉 |
| 移除 | 移除 MAKO Renderer／移除下載檔 | Remove MAKO Renderer / Remove downloads | 有遊戲在用時警告 |
| 首次啟動精靈 | 重新執行首次設定 | Run first-time setup again | |
| 關於 | 版本、授權（GPL-3.0-or-later）、CREDITS、上游授權 | About | |

### 4.10 首次啟動精靈（`05-first-run.html`）

- **版面**：置中對話框（最大 1040 px）：左側步驟清單（完成＝✓、目前＝漸層圓、未到＝編號），右側內容；底部「上一步／稍後再說／主要動作」。1000 px 以下步驟清單改成頂部橫列。
- **步驟與狀態**：見 3.1。下載步驟的每一項是 PickRow：勾選框、概念圖示、名稱＋概念 chip＋推薦／實驗性、大小、說明。不能下載的（Lossless Scaling）用虛線框＋禁止圖示＋說明。

| 控制項 | zh-TW | English |
|---|---|---|
| 步驟 | 語言與外觀／掃描遊戲／匯入與接手／下載元件／完成 | Language & appearance / Scan games / Import & take over / Download components / Done |
| 按鈕 | 上一步／稍後再說／下一步／下載並安裝（N MB）／開始使用 | Back / Later / Next / Download and install (N MB) / Get started |

### 4.11 確認對話框（`06-dialogs.html`）

共通規則：標題直接說事情（不用「警告」二字）；本文第一句說會發生什麼，第二句說怎麼還原；安全的選擇是預設焦點（Esc＝取消）；危險動作用紅色按鈕且文字寫出後果（「我了解風險，仍要安裝」）；寬度 480–580 px。

| # | 觸發 | 標題 | 按鈕（預設焦點加 *） |
|---|---|---|---|
| ① | 需要下載 | 需要下載 N 個檔案（Need to download N files） | 取消* ／下載並繼續（Cancel / Download and continue） |
| ② | 第一次用 Lossy 或 Lite Lossy | 使用 ⋯ 前請先看過（Before you use …） | 改用 Exact／取消* ／我了解，繼續（Use Exact instead / Cancel / I understand, continue） |
| ③ | 含反作弊的遊戲 | ⋯ 有反作弊（⋯）（… uses anti-cheat (…)） | 取消* ／我了解風險，仍要安裝（Cancel / I understand the risk, install anyway） |
| ④ | 實驗性後端 | ANR FG 是實驗性功能（ANR FG is experimental） | 取消* ／我了解，安裝 ANR FG（Cancel / I understand, install ANR FG） |
| ⑤ | Steam 必須關閉 | 要關閉 Steam 才能套用（Steam has to close to apply this） | 我自己關閉 Steam／取消／關閉 Steam 並套用*（Close Steam myself / Cancel / Close Steam and apply） |
| ⑤-b | Heroic／Lutris 執行中 | 請先關閉 Heroic（Please close Heroic first） | 取消（Cancel）；偵測到關閉後自動繼續 |
| ⑥ | 移除 | 從 ⋯ 移除（Remove from …） | 取消* ／移除（Cancel / Remove） |
| ⑦ | 接手 | 接手 ⋯ 的安裝？（Take over …'s install?） | 先不要／接手管理*（Not now / Take over） |

⑤ 的預設焦點是「關閉 Steam 並套用」，因為使用者剛剛已經明確要求套用、且這一步可以再開回 Steam；其他有風險的對話框預設焦點都在取消。② 的 WARNING.txt 全文照上游原文顯示，不改寫。

### 4.12 遊戲啟動提示（`10-overlay.html`）

- **桌面**：Tauri 透明、置頂、可點穿視窗，右下角，寬 340 px；偵測到結果後淡入，停留約 10 秒淡出；每次啟動只顯示一次；不搶焦點，所以**沒有任何按鈕**。內容：遊戲名稱 → 每個概念一列（✓／時鐘／✕ 圖示＋概念標籤＋結果＋下一步提示）→ 底部倒數條。
- **變化**：全部已載入；升頻尚未載入（「在遊戲的畫面設定選擇 DLSS、FSR 或 XeSS 後才會載入」）；啟動 90 秒後仍未載入（紅框警告，`role="alert"`）。
- **遊戲模式**：gamescope 下不能疊視窗，改用 Decky toast（Steam 通知樣式），一句話：「補幀 MAKO FG ×3 · 升頻 FSR 4.1 Lite Lossy，都已載入」或「⋯：MAKO 沒有載入」。
- 已知限制：原生 Wayland 獨佔全螢幕可能蓋住提示（沿用舊工具的說明）。

### 4.13 活動紀錄抽屜

- 底部一列，收合時顯示最後一則；展開成約 240 px 高的清單（時間、遊戲、訊息、可複製的等寬細節）。錯誤以紅色圖示標示並有「檢視記錄」。

---

## 5. 後端與組合的呈現方式

### 5.1 讓使用者分清楚「補幀」與「升頻」

| | 補幀（Frame generation） | 升頻（Upscaling） |
|---|---|---|
| 一句話 | 在真實畫格之間插入生成的畫格，畫面更流暢 | 以較低解析度算圖，再用更好的技術放大 |
| 在哪運作 | 遊戲外（Vulkan 圖層），不改遊戲資料夾 | 遊戲內，會在遊戲資料夾放檔案（可完整還原） |
| 數量 | MAKO 一個開關 | 一次只能選一種 |
| 顏色／圖示 | 紫 `--fg`／疊格＋箭頭 | 藍 `--sr`／小方塊放大到虛線框 |
| 卡片槽位 | 「補幀 MAKO FG · 自適應 120 FPS」 | 「升頻 FSR 4.1 Lite Lossy」 |

兩欄並列（不是一個混合下拉），這點刻意和 DMFG 的「Use」單一清單（11 種組合混在一起）不同：組合不再需要逐一列舉，使用者分別做兩個簡單選擇。

### 5.2 升頻選項的結構

```
○ 不使用（遊戲原本的升頻）
○ FSR 4.1（經由 OptiScaler）
     ○ Lite Lossy  ★推薦（內建顯示晶片、Intel）
     ○ Lite  ○ Exact  ○ Lossy
     ○ Steam Deck 版（Valve FSR 4.1.1）
     ○ AMD Lite（FSR 4.1.2，從 AMD 驅動程式取出，含 OptiScaler nightly 與 OptiPatcher）
     ○ AMD 原生 FSR 4.1（只限 RX 9000；在 RX 9000 上取代上面的修改版）
○ FSR 3（經由 OptiScaler）
○ HelixSR
     ○ HelixSR Scaler · HLX DLSS（Preset E／Preset K）
     ○ HelixSR Scaler · HLX FSR 4（FSR 4 Lite／FSR 4 Full）
     ○ FSR 方式（HLX FSR 4 drop-in）
     ○ 舊方式（HelixSR 1.8.x 的 OptiScaler 方式、DLSS 方式；只在使用舊版時出現）
     □ HelixSR 影格生成（HelixSR 2.0，DX12＋DLSS-G 遊戲；子開關）
○ OptiScaler + HelixSR（HelixSR 1.9.3）
○ ANR FG  [補幀技術] [實驗性]
```

- 第二層只在選中該項時展開；目前使用的項目標「目前使用」。
- 每個選項右側：版本或「需下載 N MB」。
- 每個選項一句話說明遊戲內要選什麼或與其他版本的差別（取自兩個舊工具的說明文字）。
- HelixSR 的已知問題（例如 Preset K 開著 Steam 浮層可能卡住）顯示在該子選項下方。
- **ANR FG** 依組合矩陣佔用「升頻」這個位置（它自帶 OptiScaler，與其他升頻互斥），但它其實是補幀技術，所以加一個補幀色的「補幀技術」chip 說明。另一種放法列在待決定事項。

### 5.3 無法使用的選項

- 呈現：虛線框、選擇鈕淡化、名稱用次要文字色，**下方一行寫原因**（禁止圖示＋文字），能解決的附連結。不只放在 tooltip。

| 原因類型 | 範例文字（zh-TW／English） |
|---|---|
| 繪圖 API 不符 | 需要 Direct3D 12（這款遊戲是 Vulkan）／Needs Direct3D 12 (this game uses Vulkan) |
| 遊戲缺少技術 | 需要 Direct3D 12 與 FSR 3.1／遊戲沒有可接手的升頻技術／遊戲沒有 DLSS 影格生成 |
| GPU 不支援 | 只能用於 Radeon RX 9000（RDNA 4），這台電腦的 GPU 不支援／FSR 4.1 在 RX 5000 只有黑畫面 |
| 需要先建置 | 需要先下載並建置 HelixSR。〔前往「元件與更新」建置〕 |
| 版本限制 | 需要 HelixSR 1.8 或 2.0／需要 MAKO Renderer 5.0 |
| 需要外部軟體 | LSFG 需要 Lossless Scaling（未偵測到） |
| 離線 | 離線，無法下載 |
| 相容性資料隱藏 | 已知在這款遊戲有問題（compat.json 的說明） |
| 遊戲執行中 | 遊戲執行中無法切換，請先結束遊戲 |

- **反作弊不算「無法使用」**：選項照常可選，升頻欄頂部顯示琥珀色提示列，選擇時再 ☐③。卡片 metadata 也有「反作弊 EAC」標籤（盾牌圖示）。

### 5.4 推薦與實驗性

- **推薦**：實心琥珀底、深色字、星形圖示「推薦」。每個清單最多一個。規則沿用 Scaler 助手：內建顯示晶片（Steam Deck、ROG Ally Z1／Z2、Ryzen AI MAX）與 Intel GPU → FSR 4.1 Lite Lossy；首次精靈中依 GPU 預選的元件也標推薦。
- **實驗性**：補幀色虛線框、燒瓶圖示「實驗性」。選擇時必定 ☐④；元件頁同樣標示。
- 其他標籤：「需重啟」（琥珀淡底）、「依你的 GPU 自動選擇」（中性）。

---

## 6. 多啟動器呈現

- **徽章**：小方框，左邊是字母（S／H／L，Onest 粗體），右邊是來源文字；**不用任何官方 Logo**。
  - Steam、非 Steam 捷徑、Heroic · Epic、Heroic · GOG、Heroic · Amazon、Heroic · 側載、Lutris。
- **合併的遊戲**（例：Heroic 遊戲又用「加到 Steam」建了捷徑）：兩個徽章用「＋」相連；實際寫入啟動設定的那一個框線較亮並加「· 寫入處」。詳細資訊分頁列出兩個入口的資料夾與啟動選項。
- **篩選**：工具列第二列「啟動器」三個可複選 chip（預設全選），各自顯示數量；合併遊戲在兩個啟動器下都算。
- **搜尋**：名稱（任何語言的在地化名稱）、Steam App ID、Heroic／Lutris 的遊戲 ID。
- **啟動器狀態**：頂列 pill 三個圓點（實心＝執行中，空心＝未執行）＋寫入方式文字，見 3.9。
- 「啟動」按鈕透過該遊戲的寫入處啟動（Steam 捷徑就用 Steam，Heroic 原生就用 Heroic）。

---

## 7. Decky 外掛（`09-decky.html`）

### 7.1 頁面

快速存取選單寬約 300 px。外掛內容頂部是四個分頁圖示（遊戲／MAKO／更新／設定），每頁一個捲動區。

1. **遊戲**：來源標示（「● 執行中 · 自動選擇」「遊戲庫頁面」「手動選擇」）＋遊戲名稱 → 兩個槽位（上下排）→ 實際狀態（執行中時）→ 需要處理的狀態與按鈕（修復／更新／接手請用桌面版）→ 補幀區：「使用 MAKO」開關、倍數／目標 → 升頻區：「升頻方式」下拉（同 5.2 的選項，兩層變成「方式」與「版本」兩個下拉）→「選擇其他遊戲」。
2. **MAKO**（只在目前遊戲啟用 MAKO 時有內容，否則顯示「這款遊戲沒有使用 MAKO」＋開關）：設定組分段 → 模式、目標 FPS（滑桿）、Flow 比例、MAKO FG 模式 → 縮放方式、著色器開關（只顯示已勾選效果的名稱）→「顯示所有 MAKO 設定」展開其餘欄位。
3. **更新**：「全部更新（N）」、版本清單狀態 → 元件精簡列表（名稱、版本、狀態 chip）→「下載並建置 HelixSR」（可以關閉面板，完成時通知）。
4. **設定**：遊戲啟動通知、語言（預設跟隨 Steam）、FSR 4.1 版本、Remote Play → 「請用桌面版」說明框 → 版本。

### 7.2 目前遊戲怎麼決定

1. 有遊戲正在執行 → 就是它（「執行中 · 自動選擇」）。
2. 否則，遊戲庫正開著某款遊戲的頁面 → 那一款（「遊戲庫頁面」）。
3. 否則 → 上次手動選的遊戲（「手動選擇」）；從未選過 → 顯示遊戲清單（執行中與已設定的在前）。
- 每 2 秒檢查一次；來源改變時遊戲頁平滑切換並保留捲動位置在頂部。手動選了別的遊戲後，直到遊戲啟動或使用者按「回到目前遊戲」才自動切回。

### 7.3 刻意留給桌面版的功能

著色器參數編輯、HelixSR 設定表單（`helixsr.ini`）、OptiScaler 檔名、接手其他工具的安裝、殘留檔清理、MAKO Flatpak 遊戲、診斷與記錄檔、手動加入遊戲資料夾、匯入舊資料。理由：需要閱讀較長說明、需要檔案選擇器或打字，或一年用不到幾次。Decky 的設定頁明列這份清單，避免使用者以為功能不見了。

### 7.4 與桌面版一致的地方

確認流程完全相同（①–⑦）；Decky 一律用 Steam 即時寫入啟動選項，所以不會出現 ⑤（Heroic／Lutris 執行中仍有 ⑤-b 的等待提示）。變更 MAKO 設定在 Decky 立即套用（MAKO Decky 的習慣），桌面版是暫存後套用（見待決定事項）。

---

## 8. 視覺語言

### 8.1 Liquid Glass 方向

- **地**：近黑 `#0a0a0c`，三團柔和光暈（左上青綠、右上藍、底部珊瑚），固定在視窗上不隨捲動。
- **玻璃面板**：3.5–5% 白色、髮絲邊框、圓角 14–16 px。只做層次，文字永遠在足夠不透明的底上。
- **水晶按鈕**：色調＋髮絲邊框＋上半部弧形反光＋下緣內側微光＋三層平移陰影，全部是平塗半透明圖層（不用模糊陰影）。按下時下沉 1 px、陰影只剩一層。
- **動作色**：青綠＝安裝／修復、藍＝切換／接手、琥珀＝更新、紅＝移除；主要動作用漸層（每個畫面最多一個，例如計畫列的「切換」、待套用列的「套用」、精靈的「下載並安裝」）。
- **選取與開關**：分段控制的選取項是漸層（數值類）或嵌在凹槽中的浮起水晶（設定組、篩選、分頁這類「切換視角」的控制）。開關開啟是 MAKO 的亮漸層。
- **封面**：Steam 封面或啟動器提供的圖；沒有時用由遊戲名稱雜湊出的漸層＋名稱。

和兩個舊工具的差別：保留同一組色相、字體與水晶質感；新增兩個固定的概念色；主漸層在有文字時加深以符合對比；狀態一律多一個非顏色的訊號。

### 8.2 深色與淺色

- **深色**（預設）：見概念圖 01–06、08–10。
- **淺色**（`07-light-theme.html`）：地 `#eef0f3`、面板 72–85% 白、陰影淡、光暈 16%；所有文字色加深到在面板與地上都 ≥ 4.5（數值見 tokens.md）。
- 「自動」跟隨桌面的配色設定；Decky 永遠跟隨 Steam（深色）。

---

## 9. 無障礙與輸入

### 9.1 鍵盤（桌面版）

| 按鍵 | 作用 |
|---|---|
| Tab／Shift+Tab | 頂列 → 提示列 → 工具列 → 卡片清單 → 抽屜 |
| ↑／↓ | 在卡片清單中移動（卡片是一個焦點單位，roving tabindex） |
| Enter／Space | 展開或收合卡片 |
| → | 進入卡片內的控制項（槽位、按鈕）；Esc 回到卡片 |
| Ctrl+F 或 / | 聚焦搜尋 |
| Esc | 關閉選單或對話框；清除搜尋 |
| F5 | 重新掃描 |
| Ctrl+Enter | 在 MAKO 設定分頁套用變更 |

焦點環：2 px 文字色外框＋5 px 半透明藍光暈，在玻璃與漸層上都看得見。對話框開啟時鎖定焦點，預設焦點依 4.11。

### 9.2 手把焦點（Decky）

- 順序：分頁列 → 來源與遊戲名稱（按 A 開啟「選擇其他遊戲」）→ 需要處理的主要按鈕（有的話，例如「修復」）→ 補幀區 → 升頻區 → 其他動作。
- 主要動作永遠是頁面第一個可聚焦的內容，打開面板按一次 A 就能修復或更新。
- 焦點樣式沿用 Steam：白底深字＋藍框（概念圖中的白色列）。
- 每列至少 44 px 高；左右鍵調整滑桿與分段，A 切換開關，B 返回。
- 不依賴觸控手勢；長清單（遊戲清單、效果清單）在 Decky 支援時可用 L1／R1 換頁。

### 9.3 對比與尺寸

- 文字對比（實測）：深色主要 17.0、次要 7.4、各狀態與概念色 8–11；淺色主要 17.3、次要 5.6、狀態與概念色 4.6–6.1。淡文字只用於停用與裝飾。
- 漸層按鈕白字 ≥ 4.5（見 tokens.md 1.5）。
- 點擊目標：桌面 ≥ 32×32 px（按鈕 34 px 高、小按鈕 28 px 但寬度 ≥ 32）；Decky ≥ 44 px 高、全寬。
- 狀態不靠顏色：圖示＋文字＋邊框樣式（實線／虛線／點線）＋左側色條樣式。
- 動態：尊重 `prefers-reduced-motion`；執行中的脈動圓點在減少動態時靜止。
- 螢幕閱讀器：卡片 `article` 以遊戲名稱為標題；槽位的可及名稱是「補幀：MAKO FG，自適應 120 FPS，按下可變更」；實際狀態條是 `role="status"`；啟動提示桌面視窗不朗讀（點穿視窗），同樣內容寫入活動紀錄。

### 9.4 中英文長度

- 英文平均比中文長 1.6–2.2 倍（例：「升頻」→「Upscaling」，「元件與更新」→「Components & updates」）。對策：
  - 按鈕與分頁使用短詞（英文分頁用「Updates」）；按鈕不固定寬度。
  - 槽位文字可截斷（…），完整內容在 tooltip 與可及名稱。
  - 說明文字一律允許換行，不放在固定高度的容器。
  - 卡片在 1280 px 下以英文測試（`08-english.html`）：頂列一列放得下；展開卡片兩欄、計畫列文字換三行但按鈕不換行。960 px 下頂列換兩列、兩欄改堆疊。
- 數字與單位不翻譯（MB、FPS、×2）；中文用全形標點，英文用半形。

---

## 10. 元件清單（共用 UI 套件 `packages/ui`）

桌面版直接使用；Decky 版用 `@decky/ui` 的原生欄位（ToggleField、DropdownItem、ButtonItem、SliderField）搭配下表標 **D** 的元件。所有文字經 i18n，所有顏色經 token。

| 元件 | Props（重點） | 變體 | 狀態 |
|---|---|---|---|
| `AppShell` | `nav`, `statusSlot`, `children`, `drawer` | — | — |
| `TopNav` | `items: {id,label,icon,badge?}[]`, `active`, `onChange` | — | hover、focus、active |
| `StatusPill` | `icon?`, `dot?: 'ok'\|'warn'\|'off'`, `label` | — | — |
| `LauncherStatusPill` | `launchers: {id,running,writeMode:'live'\|'file'\|'mustClose'}[]` | — | — |
| `Button` | `variant`, `size: 'md'\|'sm'`, `icon?`, `loading?`, `disabled?`, `disabledReason?` | `neutral`、`primary`、`install`、`switch`、`update`、`danger`、`ghost`、`running` | hover、pressed、focus、loading、disabled（有原因時 tooltip 顯示） |
| `IconButton` | `icon`, `label`（必填，作可及名稱）, `variant` | 同上 | 同上 |
| `Icon` **D** | `name`, `size: 'sm'\|'md'\|'lg'\|'xl'` | 約 45 個線條圖示（fg、sr、check、warn、up、wrench、shield、flask、ban、swap…） | — |
| `StatusChip` **D** | `tone: 'ok'\|'warn'\|'danger'\|'info'\|'idle'\|'fg'\|'sr'`, `icon?`, `live?`, `label` | — | — |
| `Tag` **D** | `kind: 'recommended'\|'experimental'\|'antiCheat'\|'restart'\|'neutral'\|'modified'`, `label?` | — | — |
| `LauncherBadge` **D** | `launcher: 'steam'\|'heroic'\|'lutris'`, `source?: 'epic'\|'gog'\|'amazon'\|'sideload'\|'shortcut'\|'nonSteam'`, `writeTarget?` | — | — |
| `MergedLaunchers` **D** | `entries: LauncherBadgeProps[]` | — | — |
| `GameCover` | `src?`, `title`, `size: 'card'\|'compact'` | 有圖／漸層替代 | loading、dimmed |
| `ConceptSlot` **D** | `concept: 'fg'\|'sr'`, `state: 'on'\|'off'\|'unavailable'\|'busy'`, `value`, `reason?`, `onOpen?` | 按鈕／純顯示 | hover、focus、disabled |
| `SlotPopover` | `concept`, `game`, `onChange` | 補幀版（開關＋模型＋模式）／升頻版（精簡選項清單） | — |
| `GameCard` | `game: GameDto`, `expanded`, `onToggle`, `onLaunch`, `onPrimaryAction` | 收合／展開 | 見 4.3 狀態表 |
| `StateLine` **D** | `state: CardState`, `reason?` | — | — |
| `LiveStatus` **D** | `items: {concept?, result:'loaded'\|'waiting'\|'notLoaded', text, hint?}[]` | 列（桌面）／堆疊（Decky） | — |
| `ProgressBar` **D** | `value?`（缺省＝不確定）, `label?` | — | — |
| `SearchField` | `value`, `placeholder`, `shortcut?` | — | focus、有值（顯示清除） |
| `FilterChip`／`FilterGroup` | `label`, `count?`, `selected`, `icon?`；group: `multi?` | — | — |
| `Select` | `options`, `value`, `label` | — | open、disabled |
| `SegmentedControl` **D** | `options: {value,label,icon?,disabled?,reason?}[]`, `value`, `variant: 'gradient'\|'crystal'` | 數值（漸層）／視角（水晶） | disabled 選項 |
| `Switch` | `checked`, `disabled?`, `label`（可及名稱） | — | — |
| `Slider` | `min`, `max`, `step`, `value`, `format` | — | dragging、disabled |
| `NumberField` | `value`, `unit?`, `min?`, `max?`, `offLabel?` | — | invalid |
| `Checkbox`／`Radio` | `checked`, `label`, `description?` | — | — |
| `BackendOptionList` | `options: BackendOption[]`, `value`, `onSelect` | — | — |
| `BackendOption` | `id`, `name`, `qualifier?`, `side?`, `description?`, `availability: 'available'\|'unavailable'`, `reason?`, `reasonAction?`, `current?`, `recommended?`, `experimental?`, `conceptHint?`, `children?: BackendOption[]` | 第一層／第二層 | selected、current、unavailable、focus |
| `PlanBar` | `summary`, `primaryLabel`, `onConfirm`, `onCancel`, `progress?`, `error?` | — | 計畫／進行中／失敗 |
| `PendingChangesBar` | `count`, `target`, `onApply`, `onDiscard`, `error?` | — | 有變更／驗證失敗 |
| `Panel`／`ConceptPanel` | `title`, `icon?`；concept 版: `concept`, `description` | 一般／補幀／升頻 | disabled（整欄停用＋原因） |
| `Field` | `label`, `help?`, `restart?`, `modified?`, `children` | 行內控制／下方控制 | — |
| `PowerSetSwitcher` **D** | `sets: ('base'\|'battery'\|'ac')[]`, `editing`, `active`, `onChange` | — | 有未套用變更時攔截 |
| `ShaderList`／`ShaderItem`／`ShaderParams` | `effects`, `order`, `onToggle`, `onReorder`；params: `params: {label,type,min,max,step,value}[]` | — | 展開、已修改 |
| `CollapsibleSection` | `title`, `summary`, `open` | — | — |
| `KeyValueList` | `rows: {key,value,mono?,copy?}[]` | — | — |
| `Tabs` | `items`, `active`, `badge?` | — | — |
| `Banner` | `tone`, `icon`, `title`, `body?`, `action?`, `dismissible?` | info／warn／danger | — |
| `ExplainBox` | `icon`, `children` | 虛線框 | — |
| `ConfirmDialog` | `tone`, `icon`, `title`, `body`, `actions: {label,variant,default?}[]`, `secondaryLeft?` | 依 4.11 | open、busy |
| `DownloadTable` | `items: {name,source,license,size}[]` | — | — |
| `WarningText` | `text`（上游原文） | 可捲動 | — |
| `StepList` **D** | `steps: {label,state:'done'\|'now'\|'todo'\|'ask',progress?,note?}[]` | — | — |
| `ComponentRow` | `component: ComponentDto`, `onAction` | 一般／含建置步驟 | 見 4.7 狀態 |
| `Wizard`／`WizardStep` | `steps`, `current`, `onBack`, `onSkip`, `onNext` | — | — |
| `PickRow` | `checked`, `concept?`, `name`, `size`, `description`, `tags`, `disabledReason?` | — | — |
| `OverlayToast` | `game`, `items: LiveStatus items`, `durationMs` | 正常／警告 | 淡入、停留、淡出 |
| `ActivityDrawer` | `entries`, `open` | — | — |
| `EmptyState` | `icon`, `title`, `body`, `actions` | — | — |
| `Tooltip` | `content`, `children` | — | — |

---

## 11. 待決定事項

以下是我做了選擇、但需要你確認的地方。

| # | 問題 | 我的建議（概念圖採用） | 另一種做法 |
|---|---|---|---|
| 1 | ANR FG 放在哪一欄 | 依組合矩陣放在**升頻**選單，加「補幀技術」標籤說明它自帶 OptiScaler 所以互斥 | 放在**補幀**欄當第二種補幀，選它時升頻欄鎖定並說明原因（概念上更正確，但要多解釋一次組合規則） |
| 2 | MAKO 補幀與 ANR FG 同時開（兩種補幀） | 允許，但計畫列提醒並建議 MAKO 關閉補幀、只用縮放或著色器 | 直接禁止，選 ANR FG 時自動關閉 MAKO 的補幀 |
| 3 | 套用方式 | 升頻：選擇後由計畫列確認；MAKO 開關：立即套用；MAKO 細項：桌面暫存後「套用」，Decky 立即套用 | 全部立即套用（較快、但誤觸成本高）；或全部暫存（一致、但多一步） |
| 4 | 中文產品名 | 「FG-Scaler 助手」，延續「MAKO 助手」「Scaler 助手」 | 中英文都只用「FG-Scaler Assistant」 |
| 5 | 主漸層加深 | 有白字的表面改用加深版漸層（對比 ≥ 4.5），開關等無字處保留原本的亮漸層 | 完全沿用 MAKO 助手的亮漸層＋白字（對比約 2.2，不符 WCAG AA） |
| 6 | 主要導覽 | 頂部四個分頁（遊戲／元件與更新／工具／設定） | 左側欄（寬螢幕較好擴充，但 960 px 時太擠） |
| 7 | 合併遊戲的寫入處 | 自動選「實際使用的入口」，在詳細資訊分頁可手動改 | 只自動、不給改（較單純，但猜錯時無法補救） |
| 8 | Decky 頁面分配 | 四頁；Remote Play 放 Decky 設定頁；Flatpak 遊戲、著色器參數、接手、清理留給桌面版 | Flatpak 遊戲也放進 Decky（DMFG 有，但需要較多說明與等待） |
| 9 | 下載同意可否「以後不再詢問」 | 不提供；改為「全部更新」與首次精靈一次同意整批 | 提供「同一來源以後不再詢問」勾選框 |
| 10 | 列表預設排序 | 需要處理 → 執行中 → 已設定 → 可升頻 → 其他，同組依筆畫 | 單純依名稱（筆畫）排序 |
| 11 | 「無法使用」的選項是否預設隱藏 | 預設顯示並寫原因；設定頁可選擇隱藏這台電腦用不到的選項 | 預設隱藏，只在「顯示全部」時出現 |
| 12 | 可能缺少的功能：批次操作 | v1 不做（PLAN 沒有）；只有「全部更新」與「更新這 N 款遊戲」是批次 | 加入多選卡片後一次套用同一組合 |
