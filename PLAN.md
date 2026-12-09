# FG-Scaler Assistant — 執行計畫（PLAN）

> 本檔為執行中的計畫；狀態與升級紀錄見文末。

## Context

把使用者自己的兩個 Python／PyQt6 工具整合成一個 Rust 產品，給 Linux 上的遊戲使用，並吸收 DeckyMultiFrameGen（DMFG）的優點：
- **mako-assistant** v1.3.0（github.com/mosesmoon/mako-assistant）：管理 MAKO 補幀，負責 Steam 啟動選項、`conf.toml` 遊戲 profile、每款遊戲的設定面板（含電池／接電源兩套設定）、執行中實際啟用功能的顯示、啟動浮水印。它不安裝 MAKO。
- **scaler-assistant** v1.0.8（github.com/mosesmoon/scaler-assistant）：安裝 OptiScaler、FSR 4.1 DLL、FSR 3、HelixSR（1.8–3.3），以及切換、更新、修復、移除、HelixSR 建置；另有 Decky 外掛。只支援 Steam。
- **參考：MWGIH/DeckyMultiFrameGen** v1.2.0（GPL-3.0）：只做 Decky 外掛。整合了 OptiScaler（Decky Framegen）、HelixSR、MAKO 完整控制、FSR4 Injector、ANR FG，並辨識其他工具留下的安裝、處理非 Steam 捷徑。

**目標**：一個 Rust 產品，桌面版（Tauri）加上 Decky 外掛。自動偵測 Steam（含非 Steam 捷徑）、Heroic、Lutris 的所有遊戲。整合補幀與升頻後端（MAKO／MAKO FG、OptiScaler + FSR4 各版本、FSR 3、HelixSR 各方式、OptiScaler+HelixSR、ANR FG〔實驗性〕），並透過遠端版本清單線上下載、安裝、更新所有上游套件，**包括 MAKO Renderer 本身**。

### 已確認的決策
| 項目 | 決定 |
|---|---|
| 整合方式 | 用 Rust 重寫 Assistant 層；上游執行檔照舊下載後呼叫 |
| 更新策略 | 在本 repo 維護遠端 `manifest.json`（版本、網址、SHA-256、支援範圍），加上 `compat.json` 遊戲相容性資料；離線時用內建副本；每日 GitHub Action 檢查上游並自動開 PR |
| MAKO | 從 GitHub Release 安裝（tarball、layer manifest、vkBasalt、`mako-launch`）；偵測到系統套件 `mako-renderer-bin` 或 MAKO Decky 時只使用、不覆蓋，並提示衝突 |
| 介面 | 桌面版 Tauri 2 + React，加上 Decky 外掛；兩者共用 UI 套件；CLI 以後再做 |
| **GUI 審核關卡 G1** | 先交付 UI/UX 設計文件與概念圖，**使用者核准後**才開始任何 GUI 實作（T16、T60 起的前端任務） |
| 語言 | i18n 架構支援多語言，v1 只交付 zh-TW 與 en |
| 舊資料 | 匯入兩個舊的 `state.json`；遊戲內的安裝紀錄維持互通，並辨識 Decky Framegen、HelixSR Manager、MAKO Decky、DMFG 留下的安裝 |
| 納入 v1 的 DMFG 功能 | MAKO 完整控制（vkBasalt 著色器、Flatpak 遊戲、Remote Play、診斷）；OptiScaler+HelixSR 1.9.3；Valve FSR 4.1.1 Deck 版；AMD FSR 4.1.2 Lite + OptiScaler nightly + OptiPatcher；互通與相容性資料；捷徑反查資料夾；手動選資料夾；殘留檔清理；**ANR FG（實驗性）** |
| 延到 v1.1 | FSR4 Injector；另外 8 種介面語言；manifest 數位簽章 |
| 授權 | **GPL-3.0-or-later**（可移植 MAKO Decky 與 DMFG 的邏輯，附 CREDITS） |
| 發布格式 | 單一 .bin 安裝檔、AppImage、Decky ZIP、Flatpak、AUR |
| Git | 本機 `git init`。GitHub：把 `mosesmoon/mako-assistant` **改名**為 `mosesmoon/fg-scaler-assistant`（2026-11-30 使用者決定，取代原本的新建 repo）；Rust 程式碼為新的 `main`，舊 Python 版保留在 `legacy-python` 分支，舊的 Releases 與標籤保留；每波完成後推送；正式 Release 等 v1 完成並實機驗證後再發 |

### 模糊處與預設假設（若不同意請指出）
1. **MAKO 安裝細節**：DMFG 的 `assets/mako/renderer.json` 已列出 5.0.0 的 tarball、Flatpak bundle、Arch 套件與 SHA-256。實際的安裝邏輯（約 2000 行：layer manifest、guarded manifest、vkBasalt、gamescope WSI、移除）以 **MAKO 上游的 Decky 外掛原始碼**為準來移植。T18 會先整理成規格文件。
2. **MAKO 版本偵測**：用 MAKO 的 engine state 或已安裝的 payload manifest，加上套件管理器查詢；以 T18 的研究結果為準。
3. LSFG 模型與 LS1 縮放需要使用者自備 Lossless Scaling：只偵測，不下載。
4. Heroic／Lutris 執行中時，先提示使用者關閉再寫入。
5. 非 Steam 遊戲的「執行中」判斷：用 `/proc/*/exe` 或 `cmdline` 是否位於安裝目錄、Wine prefix。
6. **同一款遊戲出現在多處**（例如 Heroic 原生，又用「加到 Steam」建了捷徑）：合併成一筆，啟動設定寫到「實際使用的入口」，兩處都顯示。
7. **組合矩陣**：MAKO 可以和任一升頻後端並用；升頻後端彼此互斥。啟動選項的增刪必須可交換、可各自移除（驗收測試）。
8. 7z（BCJ2）解壓沿用外部 `7zzs`/`7z`/`bsdtar`，打包時內附 `7zzs`。
9. Decky 的 `main.py` 只做轉接，以子行程呼叫 Rust 的 `fgsa-backend`（stdio JSON-RPC）。
10. 浮水印改成 Tauri 的透明、置頂、可點穿視窗；遊戲模式下改用 Decky toast。
11. ANR FG 是閉源 beta：只用它自己的安裝程式；介面清楚標示為實驗性、未經測試。

## 架構

```
fg-scaler-assistant/
├─ crates/
│  ├─ fgsa-steam/       # 文字 VDF、二進位 appinfo、shortcuts.vdf、Steam 探索、localconfig、CEF、is_running
│  ├─ fgsa-launchers/   # Heroic、Lutris 的遊戲探索與啟動設定寫入
│  ├─ fgsa-core/        # hostenv(flatpak)、/proc 掃描、PE、執行檔偵測、GPU、state、fsx(原子寫入/備份)
│  ├─ fgsa-updater/     # manifest/compat、下載+SHA256、解壓、元件庫、GitHub releases
│  ├─ fgsa-mako/        # Renderer 安裝/更新/版本、conf.toml、metadata、設定 schema、runtime、著色器、Flatpak、Remote Play、診斷
│  ├─ fgsa-scaler/      # 遊戲配置、OptiScaler 檔名/ini、WINEDLLOVERRIDES、installer、HelixSR、各 FSR4 版本、ANR FG、互通、殘留
│  ├─ fgsa-service/     # 統一服務 API、遊戲聚合與合併、組合矩陣、舊資料匯入、DTO（ts-rs）
│  ├─ fgsa-backend/     # bin：stdio JSON-RPC（Decky）
│  └─ fgsa-testkit/     # 測試假資料
├─ apps/desktop/  apps/decky/  packages/ui/
├─ manifest/{manifest.json,compat.json,schema/}
├─ docs/{upstream/,design/}
├─ packaging/  xtask/  .github/workflows/
├─ LICENSE (GPL-3.0-or-later)  CREDITS.md
```

**子代理共同慣例**（每份任務說明都會附上）：
- Rust edition 2024、stable 版本。函式庫用 `thiserror`，函式庫程式碼不得使用 `unwrap`，序列化用 `serde`。
- T01 會預先宣告所有模組與空檔案，每個任務只能改自己負責的檔案。
- 行為以原專案的測試為準。三個參考 repo 都 clone 在 scratchpad，任務說明會附路徑與要移植的測試清單。
- 所有檔案寫入一律走 `fgsa-core::fsx`：原子寫入、`.fgsa.bak` 備份、逐位元組驗證。
- TS 端用 pnpm workspace、React 18、Vite、vitest、TypeScript strict。

**manifest schema（T14／T17 共同依據）**：
```json
{"schema":1,"generated":"YYYY-MM-DD","components":{"<key>":{"version":"","supported":"","notes":"","experimental":false,
 "assets":[{"name":"","url":"","sha256":"","size":0,"archive":"7z|zip|tar.gz|tar.xz|none","members":[],"when":{"gpu_pack":"rx7000"}}]}}}
```
key：`mako-renderer`（含 flatpak bundle、arch pkg）、`optiscaler`、`optiscaler-nightly`、`optipatcher`、`fsr4-dll`（Cyboman 版）、`fsr4-valve-deck`、`amd-driver-lite`、`helixsr`、`helixsr-legacy`（1.9.3）、`anr-fg`、`python-portable`、`dxc`、`dxc-2609`、`7zip`。
`compat.json`：`{games:{"<steam appid|normalized title>":{optiscaler_name, hide:[backend], notes_key}}}`

**每波次的整合關卡**：
`cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && pnpm -r typecheck && pnpm -r test`

## 任務表

| ID | 任務 | 相依 | 波次 | 修改檔案 | 模型／effort | 選擇理由（一句） | 驗收指令 |
|---|---|---|---|---|---|---|---|
| T01 | 骨架：git init、Cargo workspace 與 9 個 crate 空模組、pnpm workspace、CI、LICENSE（GPL-3.0+）、CREDITS.md | — | 0 | `Cargo.toml`, `crates/*/`（空檔）, `pnpm-workspace.yaml`, `.github/workflows/ci.yml`, `LICENSE`, `CREDITS.md` | haiku／low | 純樣板，模組清單已列好 | `cargo check --workspace && pnpm -r typecheck` |
| T10 | 文字 VDF 讀寫與二進位 appinfo（v27/28/29） | T01 | 1 | `fgsa-steam/src/{vdf.rs,appinfo.rs}`, `tests/{vdf,appinfo}.rs` | sonnet／medium | 格式已寫清楚，屬標準移植 | `cargo test -p fgsa-steam vdf appinfo` |
| T12 | hostenv（flatpak-spawn）、/proc 快照與程序掃描、電源來源偵測 | T01 | 1 | `fgsa-core/src/{hostenv.rs,procscan.rs,power.rs}`, `tests/procscan.rs` | sonnet／medium | 規則明確，有測試可對照 | `cargo test -p fgsa-core procscan power hostenv` |
| T13 | PE 匯入表、API 偵測、主執行檔偵測、GPU 偵測 | T01 | 1 | `fgsa-core/src/{pe.rs,executables.rs,gpu.rs}`, `tests/detect.rs` | sonnet／medium | 純函式，演算法已知 | `cargo test -p fgsa-core detect` |
| T14 | updater：manifest/compat 型別、下載（大小加 SHA-256）、解壓、元件庫、GitHub releases | T01 | 1 | `fgsa-updater/src/{manifest.rs,fetch.rs,extract.rs,store.rs,github.rs}` | sonnet／medium | 舊 `components.py` 與 `hxsetup.py` 可參考 | `cargo test -p fgsa-updater` |
| T15 | fsx（原子寫入、備份、copy_verified）與 state store 骨架 | T01 | 1 | `fgsa-core/src/{fsx.rs,state.rs}`, `tests/fsx.rs` | sonnet／medium | 小而關鍵，需求明確 | `cargo test -p fgsa-core fsx` |
| T18 | 上游研究文件：MAKO Decky 的安裝、移除與版本流程；Flatpak、Remote Play、著色器、診斷的機制；ANR FG；Valve/AMD-Lite FSR4、OptiScaler nightly、OptiPatcher；HelixSR 1.9.3 + OptiScaler；Decky Framegen、HelixSR Manager、MAKO Decky 留下的安裝標記 | — | 1 | `docs/upstream/{mako,scaler-variants,anrfg,interop}.md` | sonnet／high | 以讀原始碼整理規格為主，不需要架構判斷 | 每節附來源檔案與行號、asset URL 與 SHA-256（協調者人工檢查） |
| T19 | testkit：假 Steam/Heroic/Lutris 樹、PE 產生器、假 HelixSR 各版、假 bridge、tree snapshot | T01 | 1 | `fgsa-testkit/src/{steam.rs,launchers.rs,pe.rs,helixsr.rs,lib.rs}` | sonnet／medium | 移植 `fakes.py`，機械性但量大 | `cargo test -p fgsa-testkit` |
| **D01** | **UI/UX 設計文件與概念圖**：資訊架構、使用流程（首次啟動、選後端與組合、下載與更新、修復）、桌面版畫面（遊戲列表、展開卡片、MAKO 設定與著色器、升頻選單、更新中心、首次精靈、浮水印）、Decky 畫面（3–4 頁）、Liquid Glass 設計 token、元件清單、無障礙、zh-TW/en 版面長度。概念圖用 HTML mockup 輸出成 PNG，並以 Artifact 發布供審核 | — | 1 | `docs/design/{UIUX.md,tokens.md}`, `docs/design/mockups/*.html`, `docs/design/concepts/*.png` | opus／high | 需求模糊、牽涉體驗取捨，需要較強判斷；最後由使用者把關 | **審核關卡 G1：使用者核准**（之前不開始任何 GUI 任務） |
| T20 | Steam 探索：root（native/flatpak/snap）、libraryfolders、manifest、`shortcuts.vdf`（二進位，含 LaunchOptions）、loginusers、localconfig 離線寫入 | T10,T15 | 2 | `fgsa-steam/src/{discover.rs,shortcuts.rs,localconfig.rs}`, `tests/discover.rs` | sonnet／medium | 舊程式碼可對照，shortcuts 格式公開 | `cargo test -p fgsa-steam discover` |
| T21 | Steam CEF（WebSocket + CDP）、啟動選項策略（live/file/must-close，含捷徑）、is_running、shutdown/start/launch | T10,T12 | 2 | `fgsa-steam/src/{cef.rs,client.rs}`, `tests/cef.rs` | sonnet／medium | 協定已寫明，可用 mock server 測 | `cargo test -p fgsa-steam cef` |
| T22 | Heroic（legendary/gog/nile/sideload 的 library 與 GamesConfig）與 Lutris（pga.db + yml）遊戲探索 | T13,T19 | 2 | `fgsa-launchers/src/{heroic.rs,lutris.rs,model.rs}`, `tests/discover.rs` | sonnet／high | 格式需查證，但範圍單純 | `cargo test -p fgsa-launchers discover` |
| T25 | MAKO 核心：wrapper 字串操作、conf.toml（toml_edit 保留註解）、profile-metadata、upsert/release/shared、validate 失敗回滾 | T15 | 2 | `fgsa-mako/src/{launch.rs,config.rs,metadata.rs}`, `tests/config.rs` | sonnet／high | 規格完整、測試齊全，只是細節多 | `cargo test -p fgsa-mako config launch` |
| T26 | MAKO 設定 schema（power sets、fg_model 虛擬鍵、4.5/4.6/5.0 差異）與 runtime-state 讀取、describe | T12 | 2 | `fgsa-mako/src/{settings.rs,runtime.rs}`, `tests/{settings,runtime}.rs` | sonnet／medium | 資料驅動，有 test_mako46/50 可對照 | `cargo test -p fgsa-mako settings runtime` |
| T27 | 遊戲配置偵測：升頻 DLL、FSR3.1 target、DLSS-G、反作弊、主 exe、API、快取版本 | T13,T19 | 2 | `fgsa-scaler/src/{layout.rs,anticheat.rs}`, `tests/layout.rs` | sonnet／medium | 移植 `games.py`，規則明確 | `cargo test -p fgsa-scaler layout` |
| T28 | OptiScaler 檔名選擇（含 compat 覆寫、`.asi`）、OptiScaler.ini 編輯、WINEDLLOVERRIDES 增刪紀錄（純函式） | T01 | 2 | `fgsa-scaler/src/{naming.rs,ini.rs,dlloverride.rs}`, `tests/pure.rs` | sonnet／medium | 純函式，有大量表格測試 | `cargo test -p fgsa-scaler pure` |
| T17 | manifest.json 與 compat.json 初版（依 T18 與 DMFG 的資料填入）、JSON schema、xtask 驗證 | T14,T18 | 2 | `manifest/{manifest.json,compat.json}`, `manifest/schema/*.json`, `xtask/src/validate.rs` | haiku／medium | 資料已查好，只剩填表 | `cargo run -p xtask -- validate-manifest` |
| T16 | 共用 UI 套件：依 D01 的 token 與元件清單實作主題、基礎元件、i18n（zh-TW/en） | **G1**,T01 | 3 | `packages/ui/src/{theme.css,components/*.tsx,i18n/*}`, `package.json` | sonnet／medium | 設計已定稿，屬標準前端實作 | `pnpm --filter @fgsa/ui typecheck test` |
| T23 | Heroic/Lutris 啟動設定寫入：env、wrapper、備份、往返不變、執行中偵測 | T22,T15 | 3 | `fgsa-launchers/src/{heroic_write.rs,lutris_write.rs}`, `tests/write.rs` | sonnet／high | 新功能但範圍單一 | `cargo test -p fgsa-launchers write` |
| T29 | 互通與殘留：辨識 Decky Framegen（`<name>.b`、fgmod）、HelixSR Manager、DMFG、MAKO Decky 的安裝與衝突；殘留檔掃描與清理 | T27,T18,T15 | 3 | `fgsa-scaler/src/{foreign.rs,leftovers.rs}`, `tests/foreign.rs` | sonnet／high | 規則來自 T18 文件，範圍明確 | `cargo test -p fgsa-scaler foreign` |
| T30 | Scaler installer：install/switch/repair/remove、`scaler-install.json` 與 HelixSR 紀錄互通、copy_tracked、問題判定 | T15,T27,T28,T14,T19 | 3 | `fgsa-scaler/src/{installer.rs,records.rs,issues.rs}`, `tests/installer.rs` | opus／high | 檔案操作高風險，必須做到逐位元組還原 | `cargo test -p fgsa-scaler installer` |
| T31 | HelixSR：資料夾檢查（1.8–3.3）、bridge 子行程、hxscaler、helixsr.ini、hxlog | T12,T19 | 3 | `fgsa-scaler/src/{helixsr.rs,bridge.rs,hxscaler.rs,hxsettings.rs,hxlog.rs}` | sonnet／high | 版本分支多，但每個分支都有文件 | `cargo test -p fgsa-scaler helixsr` |
| T33 | MAKO Renderer 安裝與移除：tarball 驗證與解開、layer manifest 註冊、guarded manifest、vkBasalt、`mako-launch`、conf 初始化、系統套件與 MAKO Decky 偵測 | T14,T17,T18,T25 | 3 | `fgsa-mako/src/{install.rs,layers.rs,inventory.rs}`, `tests/install.rs` | opus／high | 會改系統 Vulkan layer，約 2000 行上游邏輯，風險高 | `cargo test -p fgsa-mako install` |
| T83 | 每日上游檢查 Action：比對各上游最新 release，自動開 PR 更新 manifest | T17 | 3 | `.github/workflows/upstream.yml`, `xtask/src/upstream.rs` | sonnet／medium | 自成一體的自動化 | `cargo run -p xtask -- upstream --dry-run` |
| T32 | HelixSR 下載與建置：release 篩選、portable Python/numpy、Wine/Proton、DXC、進度、重建條件 | T14,T31 | 4 | `fgsa-scaler/src/{hxsetup.rs,toolchain.rs}`, `tests/hxsetup.rs` | sonnet／high | 有 test_hxsetup 可對照 | `cargo test -p fgsa-scaler hxsetup` |
| T34 | MAKO 版本偵測與更新流程（含 Flatpak bundle 的更新） | T33 | 4 | `fgsa-mako/src/{version.rs,update.rs}`, `tests/update.rs` | sonnet／high | 建立在 T33 的安裝模型上 | `cargo test -p fgsa-mako update` |
| T35 | MAKO vkBasalt 著色器：內附 .fx、參數解析、每款遊戲的啟用與參數 | T25,T18 | 4 | `fgsa-mako/src/{shaders.rs,shader_params.rs}`, `assets/shaders/*`, `tests/shaders.rs` | sonnet／medium | 依上游邏輯移植，範圍單一 | `cargo test -p fgsa-mako shaders` |
| T36 | MAKO Flatpak 遊戲支援：Flatpak runtime 偵測、override、layer 曝露 | T33,T12 | 4 | `fgsa-mako/src/flatpak.rs`, `tests/flatpak.rs` | sonnet／high | 上游約 49KB，細節多但已有規格 | `cargo test -p fgsa-mako flatpak` |
| T37 | MAKO Remote Play 設定、診斷（mako-diagnostics）、錄影開關 | T33 | 4 | `fgsa-mako/src/{remote_play.rs,diagnostics.rs}`, `tests/remote_play.rs` | sonnet／high | 依上游邏輯移植 | `cargo test -p fgsa-mako remote_play diagnostics` |
| T38 | 更多升頻版本：OptiScaler+HelixSR 1.9.3、Valve FSR 4.1.1 Deck、AMD FSR 4.1.2 Lite（從 AMD 驅動抽出）+ OptiScaler nightly + OptiPatcher | T30,T31 | 4 | `fgsa-scaler/src/{variants.rs,amd_driver.rs,opti_helix.rs}`, `tests/variants.rs` | sonnet／high | 在 T30 的交易模型上擴充 | `cargo test -p fgsa-scaler variants` |
| T39 | ANR FG（實驗性）：下載、執行它自己的安裝程式、備份與還原、WINEDLLOVERRIDES、模型大小 | T30,T28 | 4 | `fgsa-scaler/src/anrfg.rs`, `tests/anrfg.rs` | sonnet／medium | 外包上游安裝程式，範圍小 | `cargo test -p fgsa-scaler anrfg` |
| T41 | Scaler 執行中狀態：maps 偵測已載入的 DLL（所有啟動器）、status describe、wave32 提示 | T12,T31 | 4 | `fgsa-scaler/src/{runtime.rs,status.rs}`, `tests/status.rs` | sonnet／medium | 規則明確 | `cargo test -p fgsa-scaler status` |
| T40 | 統一服務：三種啟動器的遊戲聚合與合併（捷徑對應 Heroic/Lutris）、手動資料夾、compat 查詢、快取、篩選、在地化名稱、匯入舊 state.json、DTO + ts-rs | T20,T22,T27,T25,T29 | 4 | `fgsa-service/src/{lib.rs,games.rs,migrate.rs,dto.rs}`, `tests/games.rs` | opus／high | 跨 crate 的資料模型，決定之後所有介面 | `cargo test -p fgsa-service games migrate` |
| T50 | 服務 MAKO 核心操作：啟用、停用、匯入、路徑同步、設定套用、Renderer 安裝與更新；三種啟動器的啟動設定策略 | T40,T21,T23,T26,T33,T34 | 5 | `fgsa-service/src/{mako_ops.rs,launch_apply.rs}`, `tests/mako_ops.rs` | sonnet／high | 介面已由 T40 定好，邏輯照搬舊 service | `cargo test -p fgsa-service mako_ops` |
| T52 | 服務 MAKO 延伸操作：著色器、Flatpak、Remote Play、診斷 | T40,T35,T36,T37 | 5 | `fgsa-service/src/mako_extra.rs`, `tests/mako_extra.rs` | sonnet／medium | 薄層組裝 | `cargo test -p fgsa-service mako_extra` |
| T51 | 服務 Scaler 操作與組合矩陣：plan/apply/uninstall/update_all/download/build_helixsr/各版本/ANR；確認流程（下載、Lossy、反作弊、實驗性、SteamMustClose）；MAKO 與升頻的組合 | T40,T30,T32,T38,T39,T41 | 5 | `fgsa-service/src/{scaler_ops.rs,confirm.rs,combo.rs}`, `tests/scaler_ops.rs` | opus／high | 狀態機、組合規則與跨模組錯誤流程，風險最高 | `cargo test -p fgsa-service scaler_ops combo` |
| T60 | Tauri 殼：command 橋接、事件串流、3 秒輪詢、浮水印視窗 | T50,T51,T52,**G1** | 6 | `apps/desktop/src-tauri/src/{main.rs,commands.rs,events.rs,overlay.rs}`, `tauri.conf.json` | sonnet／medium | 標準 Tauri 整合 | `cargo test -p fgsa-desktop && pnpm --filter desktop typecheck` |
| T61 | fgsa-backend：stdio JSON-RPC、事件、寫入鎖語意 | T50,T51,T52 | 6 | `crates/fgsa-backend/src/{main.rs,rpc.rs}`, `tests/rpc.rs` | sonnet／medium | 協定薄層 | `cargo test -p fgsa-backend` |
| T70 | 桌面 UI：App 殼、遊戲列表（啟動器徽章、封面、搜尋、篩選）、活動紀錄、主題與語言 | T16,T60 | 7 | `apps/desktop/src/{App.tsx,pages/GameList.tsx,components/LogDrawer.tsx,hooks/useGames.ts}` | sonnet／medium | 照 D01 實作 | `pnpm --filter desktop typecheck test` |
| T71 | 桌面 UI：MAKO 設定面板（power sets、暫存變更）、著色器、Flatpak/Remote Play | T16,T60 | 7 | `apps/desktop/src/components/mako/*`（≤5） | sonnet／medium | 照 D01 實作 | `pnpm --filter desktop test mako` |
| T72 | 桌面 UI：後端與組合選單、確認對話框、HelixSR 對話框、OptiScaler 檔名、helixsr.ini 表單 | T16,T60 | 7 | `apps/desktop/src/components/scaler/*`（≤5） | sonnet／medium | 照 D01 實作 | `pnpm --filter desktop test scaler` |
| T76 | 桌面 UI：更新中心（各元件已裝與最新版本、下載進度、上游較新提示）與首次啟動精靈 | T16,T60 | 7 | `apps/desktop/src/components/updates/*`（≤5） | sonnet／medium | 照 D01 實作 | `pnpm --filter desktop test updates` |
| T73 | Decky：main.py 轉接（子行程、HOME/XDG、事件轉發）、plugin.json、build 腳本 | T61 | 7 | `apps/decky/{main.py,plugin.json,package.json}`, `packaging/decky/build.sh` | sonnet／medium | 舊外掛結構可照搬 | `python -m pytest apps/decky/tests && bash packaging/decky/build.sh --check` |
| T74 | Decky 面板：依情境選遊戲（執行中 → 遊戲頁 → 手動）、後端與組合、MAKO 開關與精簡設定、更新、toast | T16,T61 | 7 | `apps/decky/src/{index.tsx,GameView.tsx,Settings.tsx,api.ts}` | sonnet／medium | 照 D01 實作 | `pnpm --filter decky typecheck build` |
| T75 | 把 T71、T72、T76 接進列表與卡片，加上啟動浮水印 | T70,T71,T72,T76 | 8 | `apps/desktop/src/{App.tsx,pages/GameList.tsx}` | haiku／medium | 只是接線 | `pnpm --filter desktop typecheck test` |
| T80 | 打包：AppImage 與單一 .bin 安裝檔（使用者層級、--uninstall、內附 7zzs） | T75 | 8 | `packaging/{appimage/build.sh,bin/build.sh,bin/header.sh}` | sonnet／medium | 舊腳本可參考 | `bash packaging/bin/build.sh && sh dist/*.bin --self-test` |
| T81 | 打包：Flatpak manifest（flatpak-spawn --host、檔案權限） | T75 | 8 | `packaging/flatpak/{*.yml,*.desktop,*.metainfo.xml}` | sonnet／medium | 舊 manifest 可參考 | `appstreamcli validate packaging/flatpak/*.metainfo.xml && flatpak-builder --dry-run` |
| T82 | 打包：AUR PKGBUILD（-bin） | T75 | 8 | `packaging/aur/{PKGBUILD,.SRCINFO}` | haiku／low | 樣板 | `namcap PKGBUILD && makepkg --printsrcinfo` |
| T84 | 文件：README（zh-TW/en）、功能介紹、相容性表、資料存放位置、已知限制、CREDITS 補齊 | T75 | 8 | `README.md`, `README.zh-TW.md`, `docs/features/{en,zh-TW}.md`, `CREDITS.md` | haiku／medium | 依完成的功能撰寫 | `lychee README*.md docs/` |
| T90 | 最終驗證（協調者）：完整測試套件、Tauri 實機啟動、假樹 E2E | 全部 | 9 | — | （協調者） | — | 整合關卡 + `pnpm tauri build` |

**波次摘要**：
- 0 骨架
- 1 基礎模組、上游研究、**UI/UX 設計（D01）**
- 2 各領域核心與 manifest
- 3 安裝器、MAKO Renderer、互通，以及 **G1 核准後**的 UI 套件
- 4 MAKO 延伸、各升頻版本、ANR、服務聚合
- 5 服務操作
- 6 前後端橋接
- 7 桌面 UI 與 Decky
- 8 接線、打包、文件
- 9 驗證

**G1 不會卡住後端**：D01 交付後就等你審核，後端各波次照常進行。T16 和 T60 以後的所有 GUI 任務，要等你核准 G1 才開始。

同一波次內的檔案互不重疊。共用的 `lib.rs` 由 T01 預先建好，只有 T40 能改 `fgsa-service/src/lib.rs`。

**模型分布**（共 47 個任務，含協調者的 T90）：
- haiku 5：T01、T17、T75、T82、T84
- sonnet 36
- opus 5：D01 設計、T30 installer、T33 MAKO Renderer 安裝、T40 資料模型、T51 組合矩陣與狀態機
- fable 0

## 執行規則（第二階段）
- 每次呼叫 Agent 都明確傳入 `model`。同一波次平行執行，每個任務用自己的 worktree 分支；整波通過整合關卡後合併回 `main`，再開始下一波。
- 任務說明必須自給自足：目標、檔案路徑、介面與慣例、禁止修改的範圍、驗收指令、回報格式（只回報修改檔案清單、驗收結果、未解決問題）。
- 驗收失敗 2 次就升一級模型，並在 PLAN.md 記錄。發現範圍膨脹就暫停並回報。
- 協調者逐行審查 T25、T30、T33、T40、T51（會改使用者設定、遊戲檔或系統 Vulkan layer）；其餘只看驗收結果與 diff 摘要。
- 開始前：把語言偏好（一律用台灣繁體中文提問）與 G1 審核規則寫進記憶；建立 GitHub repo 前再向使用者確認一次。

## Verification
- 每個任務：表中的驗收指令。每波次：整合關卡。
- G1：使用者審核 D01 的設計文件與概念圖。
- 最終：`cargo test --workspace`、`pnpm -r test`、`pnpm tauri build`，用 testkit 的假 Steam/Heroic/Lutris 樹跑完 E2E 流程：
  掃描 → 合併捷徑 → MAKO + FSR4 Lite 組合 → 確認啟動選項 → 切換到 OptiScaler+HelixSR → 全部移除後，檔案樹與設定逐位元組還原。
  再請使用者在 CachyOS 實機（含 Decky）驗證一次。

## 狀態
| 波次 | 任務 | 狀態 |
|---|---|---|
| 0 | T01 | ✅ 完成（22c83f2，haiku）|
| 1 | T10 T12 T13 T14 T15 T19 | ✅ 完成並合併（sonnet；合併後 94 項測試通過）|
| 1 | D01 | ✅ 完成並合併（opus）；等待 G1 審核 |
| 1 | T18 | ✅ 完成並合併（sonnet）|
| 2 | T20 T21 T22 T25 T26 T27 T28 T17 | ✅ 完成並合併（sonnet×7、haiku×1；合併後 260 項測試通過）|
| 3 | T23 T29 T30 T31 T33 T83 | ✅ 完成並合併（opus×1、sonnet×5；合併後 476 項測試通過；T30 已由協調者審查交易與回滾核心）|
| 3 | T16 | 進行中（G1 已核准）|
| 4 | T32 T34 T35 T36 T37 T38 T39 T41 T40 T42 T43 | ✅ 完成並合併（opus×1、sonnet×10；合併後 832 項測試通過）|
| 5a | T50 | ✅ 完成並合併（sonnet；合併後 917 項測試通過）|
| 5b | T53 | ✅ 完成並合併（sonnet；合併後 925 項測試通過）|
| 5b | T52 | ✅ 完成並合併（sonnet；合併後 975 項測試通過）|
| 5b | T51 | ✅ 完成並合併（opus；兩度因用量上限中斷後重新啟動，非驗收失敗；合併後 Rust 1074 項、前端 118 項測試通過）|
| 6a | T54 | ✅ 完成並合併（sonnet；第六項由協調者補完；合併後 1089 項測試通過）|
| 6a | T61 | ✅ 完成並合併（sonnet；合併後 Rust 1175 項、前端 135 項測試通過）|
| 6a | T44 | ✅ 完成並合併（sonnet；中途依協調者裁決採方案 A）|
| 6b | T60 T45 T55 | ✅ 完成並合併（sonnet×3；合併後 Rust 1267 項、前端 224 項測試通過）|
| 6c | T56 | ✅ 完成並合併（sonnet；合併後 Rust 1283 項、前端 253 項測試通過）|
| 7 | T70 T71 T72 T75d T76 T77 T73 | ✅ 完成並合併（sonnet×7；合併後 Rust 1283 項、桌面前端 531 項、Decky 150 項、共用套件 135 項、Decky Python 45 項測試通過）|
| 8a | T78a T80 T81 T82 | ✅ 完成並合併（sonnet×3、haiku×1；合併後 Rust 1306 項、前端 816 項測試通過）|
| 8b | T78b T84 | 完成（2026-12-01 合併；整合關卡通過：Rust 1308、桌面 536、Decky 150、UI 149、Decky Python 45） |

| 9 | T90 T90a | 完成（2026-12-01；協調者 + sonnet×1；整合關卡通過：Rust 1311、桌面 540、Decky 151、UI 150、Decky Python 45） |

G1（UI/UX 設計審核）：**已核准（2026-11-30）**。使用者回覆「設計可以，可以執行」；12 項待決定事項全部採用設計建議的做法。審核頁：https://claude.ai/artifact/RqL8hg4XYD9GmyuXqt93wN

## 升級紀錄
（無）

## 偏離規格之處
- 這台機器沒有 pnpm 與 corepack。為了不在系統上額外安裝工具，JS 端改用 **npm workspaces**。表中的 `pnpm -r typecheck`／`pnpm -r test`／`pnpm --filter X …` 分別對應 `npm run typecheck --workspaces --if-present`／`npm test --workspaces --if-present`／`npm run … -w X`。

## 後續任務須注意（來自各任務回報）
- T10：`read_appinfo` 回傳每個 app 的完整根節點，路徑要從 `appinfo` 開始（例如 `["appinfo","common","name"]`）；內容損毀會回傳錯誤而非空值。T20、T40 依此使用。
- T12：Flatpak 內的程序回報目前只有 MAKO 相關函式庫，沒有 exe、cmdline 與完整 maps。T41（升頻 DLL 載入偵測）與非 Steam 遊戲的執行中判斷需要在其範圍內擴充主機端腳本。
- T13：`detect_executables` 的 launch 項目須由呼叫端依 launch key 字串排序後傳入；`graphics_api` 接收 DLL 名稱清單，由呼叫端合併多個 exe 的匯入表。
- T14：`Store::install` 一次安裝一個 asset，由呼叫端依 `when.gpu_pack` 挑選；7z／bsdtar 的輸出未再檢查路徑穿越（依賴工具本身）。
- T19：Heroic 的假資料欄位來自其 TypeScript 型別，非實機樣本；T22 實作時若與實機不符，需回頭修正 testkit。
- T18 的發現（影響後續任務）：
  - MAKO 5.0.0 的 tarball 自帶安裝程式（`Install MAKO Renderer`，支援 `MAKO_INSTALLER_ASSUME_YES=1`、`MAKO_INSTALLER_NO_LAUNCH=1` 與 `--uninstall`）。T33 改為**驅動上游安裝程式**，不重寫約 2000 行的安裝邏輯；本工具只負責下載、驗證、呼叫、偵測與清點。
  - `mako-launch` 是 tarball 內的靜態腳本；`mako-cli` 沒有 `--version`，版本要從安裝狀態檔或 `libmako-render.so` 內的 `build=<ver>` 字串取得。
  - GitHub 的 `releases/latest` 回傳的是 plugin 標籤，Renderer 要篩選 `render-v*`。
  - 上游已有新版：OptiScaler 0.9.5、HelixSR 3.4.1、Cyboman `dll-2026-11-22`。manifest 初版（T17）以 T18 文件中驗證過的版本為準，新版相容性列為待驗證。
  - HelixSR 是閉源免費軟體：只能在使用者裝置上下載並執行它自己的 setup，不可鏡像。
- 第 2 波回報摘要：
  - T17：haiku 把版本填成上游最新（OptiScaler 0.9.5、HelixSR 3.4.1、FSR4 `dll-2026-11-22`），不符「用驗證過的版本」的指示。協調者直接修正為 0.9.4、3.3.0、`dll-2026-11-05`，並補上 `dxc`、`dxc-2609`、`7zip`（大小取自 GitHub release API，SHA-256 與舊工具的釘選值一致）。`amd-driver-lite` 因 AMD 安裝檔沒有公開 SHA-256 而未列入，留給 T38 處理（首次下載後記錄雜湊，或改為由使用者同意後僅核對大小與簽章）。
  - T25 與 T26 各自定義了 `PowerSet`（`fgsa_mako::config::PowerSet`、`fgsa_mako::settings::PowerSet`）。T50 接線時統一。
  - T25：非 Steam 遊戲的 key 存在 `profile-metadata.json` 的 `fgsa_game_key` 欄位；尚未確認 MAKO Decky 重寫該檔時是否保留未知欄位（遺留風險）。
  - T22：Heroic 的 Proton 遊戲實際 prefix 在 `<winePrefix>/pfx`，用 `LauncherGame::prefix_dir()`。`wrappers` 只是唯讀檢視，T23 寫入時必須直接編輯 `config_path`。Lutris 只讀遊戲層級設定，未套用 `system.yml` 的繼承。
  - T20：`localconfig.vdf` 的寫入是定點位元組編輯，其餘內容完全不動。
  - T27：因專案禁止 `unsafe`，exe 內容搜尋改用分塊串流，不用 memmap2。

## 計畫調整紀錄
- 2026-11-28：T33 由 opus／high 改為 **sonnet／high**。原因：T18 查明 MAKO tarball 自帶安裝程式，T33 改為下載、驗證、呼叫上游安裝程式並清點結果，不再重寫約 2000 行安裝邏輯，複雜度與風險都下降。驗收不過仍依升級規則處理。
- 2026-11-28：新增 **T42（第 4 波，sonnet／high）**：HelixSR 各安裝方式（1.x 的 direct／optiscaler／dlss，2.0+ 透過 bridge）。原計畫把它算在 T30 內，但它需要 T31 的 HelixSR 資料夾檢查與 bridge，而 T30、T31 同在第 3 波平行。T30 範圍縮為 OptiScaler／FSR 的安裝交易與狀態判定。檔案：`fgsa-scaler/src/hx_install.rs`（新模組）、`tests/hx_install.rs`。
- 2026-11-28：T34 範圍擴大：T33 查明 MAKO 獨立安裝程式不建立 `conf.toml`，也沒有名為 `mako` 的預設 profile（只有 MAKO UI 首次執行或 Decky 會建立）。T34 需依 `docs/upstream/mako.md` 2.6 建立初始設定檔（寫入後以 `mako-cli validate` 驗證）。
- 2026-11-28：協調者修正 testkit：`write_component` 另外寫出本專案元件庫的紀錄檔 `.fgsa-component.json`（T30 回報，原本只寫舊工具的 `.scaler-assistant.json`，導致假元件永遠不算「就緒」）。

### 第 3 波回報摘要
- T30：安裝失敗會完整回滾；被取代的檔案先移入 `ScalerAssistant/.fgsa-txn-*` 暫存，成功後才刪。若程式在交易中途當掉，暫存資料夾會留下（不會遺失資料，但需要清理）→ T51 啟動時應偵測並提示。遊戲上若有任何 HelixSR 標記，Scaler 安裝一律拒絕（舊工具會先移除 HelixSR）→ 切換由 T42／T51 以「先移除再安裝」組合。
- T30：FSR4 各 GPU 套件在元件庫的 key 是 `fsr4-<pack>`（例如 `fsr4-rx7000`），安裝紀錄的 `source` 為 `<key>-<version>`，與舊工具一致；manifest 的 `fsr4-dll` 元件由服務層依 `when.gpu_pack` 對應到這些 key。
- T31：HelixSR 預設搜尋位置為 `<data>/fg-scaler-assistant/helixsr`；T40 匯入舊資料時要納入舊的 `<data>/scaler-assistant/helixsr`。
- T23：Lutris 的遊戲 YAML 經寫入後註解會消失（已知限制，寫入前有備份）。Heroic／Lutris 的遊戲設定會繼承全域預設，寫入時已先帶入全域值。
- T29：只有證據完整的外部安裝會產生自動接手計畫；ANR FG、FSR4 Injector、無紀錄的 OptiScaler 一律列為手動。`apply_takeover` 只搬檔案，啟動選項與 ini 的還原步驟由呼叫端執行。
- T33：系統套件、Decky 管理、來源不明的 layer 一律拒絕安裝。實際執行上游安裝程式未經測試，須實機驗證（遺留風險）。Flatpak 下 staging 目錄必須是主機看得到的路徑。
- T83：自動 PR 只會改寫檔名可精確對應且有 digest 的元件，並標記 UNVERIFIED；不自動合併。
- 2026-11-28：新增 **T43（第 4 波，sonnet／medium）**：元件庫 `Store::install_all` 支援多檔案元件（T38 回報 Valve Deck 版需要三個檔案同一資料夾），並把 Proton 資料夾排序改為依版本數字（T32 沿用舊工具的字串排序，`Proton 9.0` 會排在 `Proton 10.0` 前）。
- 2026-11-28：第 5 波拆成 **5a（T50）→ 5b（T51、T52）**。原因：T51 寫入 `WINEDLLOVERRIDES` 需要 T50 的三啟動器啟動設定寫入層（`launch_apply`），且三個任務都會動到 `dto.rs`／`lib.rs`，同波平行會衝突。
- 2026-11-28：協調者整合修正：T40 的 DTO（`Fsr4Build`、`FsrUpscaler`）補上 T38 同波新增的 `ValveDeck`、`AmdLite`、`OptiHelix`。

### 第 4 波回報摘要
- T35：著色器啟用狀態寫在各 profile 的 vkBasalt `.conf` 的 `effects` 行，不寫 `conf.toml`（上游規格：MAKO UI 會丟棄 `conf.toml` 的未知鍵）。參數鍵名用效果別名（如 `makoVibrance`），為推定值，須實機確認（遺留風險）。
- T34：初始 `conf.toml` 依 MAKO Decky 的格式產生並以 `mako-cli validate` 驗證，失敗不留檔；已存在的檔案不動。`upsert_game` 需要範本參數（T50 處理）。
- T36：Flatpak「相關 app」清單為自選（Steam、Heroic、Lutris、Bottles、Dolphin、PCSX2、RPCS3、RetroArch），待設計審核時確認。
- T37：Remote Play 為自行實作（非呼叫 `mako-remote-play`），樣板只核對過 DMFG 帶的版本，須實機確認。診斷報告可能含路徑與程序名稱，介面須提醒使用者分享前先看過。
- T38：AMD Lite 從約 1.7 GB 的驅動安裝檔抽 DLL 的流程未用真檔試過；`LoadAsiPlugins` 的 ini 區段為推定；Valve Deck、AMD Lite、OptiHelix 的 catalogue 標為 `verified: false`。RDNA2 內顯上會有多個「推薦」，介面只標一個，待 G1 決定。OptiHelix 的 HelixSR 檔案放在 `<exe>/ScalerAssistant/HelixSR-OptiScaler/`（避免被當成 DMFG 的安裝）。
- T39：ANR FG 一律加 `WINEDLLOVERRIDES="dxgi=n,b"`（依其文件）；安裝前後以清點比對驗證，差異只回報不自動修。
- T41：Flatpak 主機回報已含 exe、cmdline 與完整 maps；非 Steam 遊戲的執行中判斷用 `procscan::scan_with(.., extra_dirs)`。T40 開發時尚無此功能，T50／T51 接線時改用。
- T42：測試用假 bridge 的 remove 是空操作，還原靠本工具的紀錄；真實 HelixSR bridge 行為須實機確認。
- T40：「可更新」目前只對舊的 `lossy2` 觸發，預期元件版本要由 T51 傳入 `DtoContext`。標題排序未做中文筆畫排序。Heroic 遊戲沒有封面（Heroic 只快取遠端網址）。
- 2026-11-28：新增 **T53（5b，sonnet／medium）**：Steam 捷徑的啟動選項改為可透過 Steam 用戶端即時寫入（`SetShortcutLaunchOptions`）。T50 回報目前捷徑只能在 Steam 關閉時寫檔，遊戲模式（Decky）下無法關閉 Steam，等於捷徑遊戲在 Decky 不能設定。

### 第 5a 波回報摘要
- T50：`GameDto`／`FgSlot` 未擴充（既有欄位已能表達受管、可匯入、僅保留 profile；執行中摘要由 `mako_runtime()` 提供）。Steam 執行中時卡片改讀本工具剛透過用戶端寫入的啟動選項，避免讀到過期的 `localconfig.vdf`。
- T50：`fgsa_scaler::dlloverride::remove` 在「MAKO 包裝先被移除」的順序下會留下多餘的 `%command%`；服務層以「移除一個片段時同步改寫另一個片段的紀錄」繞過，四種順序都有測試。底層函式本身未修（遺留）。
- T50：`update_native` 建立的初始 `conf.toml` 不含 Lossless Scaling 的 DLL 路徑；之後偵測到 Lossless Scaling 時需另行寫入（待 T52 或介面流程處理）。
- T50：服務層的 MAKO 安裝／移除只測了拒絕路徑，成功路徑的測試在 `fgsa-mako`。
- 2026-11-30：使用者核准 G1。使用者另提出「從 MAKO Assistant 的 GitHub 改名並發布」，取代原先「新建 `mosesmoon/fg-scaler-assistant`」的決定；執行細節：Rust 當新 `main`、Python 留在 `legacy-python`；現在就改名並推送；`mosesmoon/scaler-assistant` 等 v1 發布後再決定。
- T53：Steam 捷徑現在可透過 Steam 用戶端即時寫入（`SteamClient.Apps.SetShortcutLaunchOptions`，讀回 `strShortcutLaunchOptions`；呼叫名稱來自 DMFG 與 Heroic 的原始碼，兩處一致）。未對真實 Steam 用戶端驗證（遺留風險，須在遊戲模式實機確認）。
- T52：錄影開關只能讀不能寫（啟動設定層還沒有「寫入任意啟動選項字串」的函式；T51 接手外部安裝時若也需要，於 5b 之後補一個小任務）。Flatpak bundle 放在元件庫 key `mako-flatpak`。`MakoExtraError`／`MakoError` 沒有 serde 匯出，介面層需自行把變體對應到翻譯文字（T60 處理：統一的錯誤 DTO）。
- 2026-11-30：GitHub 已改名並推送：https://github.com/mosesmoon/fg-scaler-assistant （`main` = Rust，`legacy-python` = 舊 Python 版，舊 Releases 保留）。首次 CI 通過。

## Windows 版（v1 之後，尚未排程）
2026-11-30 與使用者討論後的方向，Linux 版 v1 完成並實機驗證後再規劃：
- **補幀欄位改由 OptiScaler 的補幀提供**（FSR 3 補幀、XeSS 補幀、把遊戲的 DLSS 補幀抽換成 FSR 3），取代 Linux 版的 MAKO。**這個功能只做在 Windows 版，不加進 Linux 版**（使用者決定）。
  - 需要：`optiscaler` 元件多取出 `libxess_fg.dll`、`libxell.dll`、`dlssg_to_fsr3_amd_is_better.dll`；安裝引擎納入這些檔案；`OptiScaler.ini` 的 `[FrameGen]`（0.9 起為 `FGInput`／`FGOutput`，可用值要對 ini 註解核對）。
  - 限制：只適用於有內建升頻的 DirectX 12 遊戲。
- **其他遊戲的補幀：管理 Lossless Scaling 本體的每款遊戲 profile**（2026-11-30 使用者要求納入 Windows 版）。範圍：偵測安裝、建立／修改 profile（補幀模式、倍數、縮放）、設定自動套用、啟動它；介面自行設計，不照抄其介面。
  - 做法：讀寫它的設定檔（沒有公開 API）。**格式與位置未查證**，需在裝有 Lossless Scaling 的 Windows 機器上確認，可能需要使用者提供設定檔樣本。
  - 限制：它執行中會覆寫設定檔（修改前需關閉或改完重啟）；沒有執行狀態可讀，卡片只能顯示「已設定」；它改版時格式可能變。
  - AMD AFMF、NVIDIA Smooth Motion 只做偵測與引導，不接管。
- **升頻**：沿用現有引擎。`WINEDLLOVERRIDES` 與啟動選項管理在 Windows 不需要。
- **不適用**：MAKO（Linux Vulkan layer，無 Windows 版；其工具不能管理 Lossless Scaling 本體）、lsfg-vk／decky-lsfg-vk（同為 Linux layer）、Lutris、Flatpak、Decky。
- **啟動器**：Steam、Heroic（路徑不同）。
- **前置重構**：把 `/proc` 程序掃描、sysfs GPU 偵測、Wine 路徑轉換、啟動器路徑抽成平台介面。
- **待查**：HelixSR 在 Windows 上是否可用與安裝方式。
- 使用者另有獨立構想「MAKO for Windows」（把 MAKO 引擎移植到 Windows），屬另一個專案，與本專案無相依。

### 第 5b 波回報摘要
- T51：`GameDto` 未加欄位（既有測試以完整 struct 字面值建構），細節改由 `upscale_info(game)` 提供；新增 `UpscaleSlot::AnrFg`、`WarningCode::InterruptedInstall`。「接手」的實際行為是還原對方的安裝並建議改用本工具重裝，不是沿用對方的檔案。
- T51 未測到的路徑（遺留風險）：HelixSR 2.0+ 的服務層流程（bridge 無法注入假物件）、完整的 HelixSR 下載建置、AMD Lite 下載（AMD 需要 Referer／User-Agent，服務層自行下載，未對真實伺服器測）、Lutris。
- T51 回報的底層缺口（待補，列為 T54）：
  1. `foreign::detect_foreign` 會把本工具裝的 HelixSR 1.x drop-in 與 ANR FG 當成外部安裝（服務層以 `foreign_is_ours` 繞過）。
  2. `layout::find_exe` 會把含 `OptiScaler.ini` 的 `fgsa-takeover-backup/` 當成 exe 資料夾（服務層以 `correct_layout` 繞過）。
  3. 啟動設定層對原本沒有 `LaunchOptions` 的 Steam 遊戲，加入再移除後會留下空的 `LaunchOptions ""`（內容等價但檔案非逐位元組相同）。
  4. 啟動設定層沒有「寫入任意啟動選項字串」的函式：接手時 fgmod 包裝等片段只能列為手動步驟；T52 的錄影開關也因此不能寫。
  5. `leftovers::remove_leftovers` 是永久刪除，設計文件要求移到垃圾桶。
  6. `variants::applicable` 把 AMD 原生 FSR 4 在 RDNA 1 以外都視為可用（設計與舊工具限 RX 9000；`combo` 已另行擋下）。
- 2026-11-30：第 6 波拆成 6a／6b。**T61** 改為兩個介面共用的 RPC 層（方法分派表、事件、stdio JSON-RPC、型別化 TS 客戶端），Tauri 殼（T60）在行程內呼叫同一個分派器，所以 T60 排在 T61 之後。
- 2026-11-30：新增 **T54（6a，sonnet／medium）**：補上 T51／T52 回報的六個底層缺口（外部安裝誤判、layout 誤認備份資料夾、空的 `LaunchOptions` 殘留、寫入任意啟動選項字串＋錄影開關可寫＋接手時移除 fgmod 包裝、殘留檔改移到垃圾桶、AMD 原生 FSR 4 的適用範圍）。
- 2026-11-30：使用者要求 **v1 就支援 HelixSR 3.4 的補幀**。新增 **T44（6a，sonnet／high）**：分析 3.4.1 發布檔並在 `fgsa-scaler` 支援 3.4（含補幀開關與 2x–6x 倍數）；**T45（6b）**：服務層與 RPC 接線。使用者同意下載 `HelixSR-3.4.1.zip`（294,792,182 位元組，SHA-256 已核對）供分析，只讀不執行。版本清單的 `helixsr` 升到 3.4.1 並標示未驗證。補幀來源因此有三個：MAKO（補幀欄位）、HelixSR 3.4 補幀（升頻欄位內 HelixSR 的子選項）、ANR FG（升頻欄位，實驗性）；MAKO 與後兩者同時開啟時比照 ANR FG：允許但警告。
- T54：六項缺口全部補上。第六項（AMD 原生 FSR 4 只在 RDNA 4 可用）需要動 `combo.rs`，不在該任務的檔案清單內，由協調者補完並更新 `tests/variants.rs` 的適用性對照表；同時移除 `foreign_is_ours`、`correct_layouts` 兩個空殼。殘留檔現在移到 XDG 垃圾桶（跨檔案系統且超過 64 MiB 的項目不刪除、另行回報）；錄影開關可寫（Steam 與捷徑）；接手時會移除其他工具的啟動包裝。
- T44（HelixSR 3.4）中途回報設計問題，協調者裁決採方案 A：3.4 的補幀開關與設定由本工具直接寫 `OptiScaler.ini`（`[FrameGen] FGInput=nvngxfg`、`FGNvngxReplacement=HelixSR-FG`、`[DLSSG]` 倍數與動態倍數），不呼叫 3.4.1 內附 bridge 的 `scaler-fg`（它仍在找舊版檔案，必定失敗）；安裝／更新／移除仍走 bridge。3.4 補幀不需建置也不需下載第三方檔案。**高度未驗證**：提供者名稱在發布檔中有三種寫法（`HelixFG`／`HelixSR`／`HelixSR-FG`），倍數編碼為推定；介面標示未驗證，須實機確認。規格見 `docs/upstream/helixsr-3.4.md`。
- 2026-11-30：依使用者要求查證 HelixSR Desktop 1.6.1 是否修好 3.4 的補幀開關。做法：下載官方 `.deb`（4,476,984 位元組，SHA-256 已核對），只解開閱讀，未安裝、未執行。結果：**未修好**，桌面版自帶的 bridge 比壓縮檔那份更舊（提供者 `HelixSR`、找 2.0 的 `helixsr-fg`）。但 HelixSR Scaler 的 DLL 字串（`Custom DLSSG from custom\%s\dlssg`、`ResolveFGNvngx ... isn't a replacement or a folder with dlssg`）證實 `FGNvngxReplacement` 可填 `custom/` 下的資料夾名稱，套件附的正是 `custom/HelixSR-FG/dlssg/`，所以方案 A 寫 `HelixSR-FG` 有依據。提供者名稱從「推定」改為「有佐證」；倍數編碼與動態倍數鍵名仍未驗證。遊戲內選單關閉補幀時會把 `FGInput`、`FGNvngxReplacement` 都設為 `auto`。

### 第 6a 波回報摘要（T61）
- RPC 層共 75 個方法（`area.verb`），分 read／write／task／poll 四類；task 類在背景執行緒跑、發送 `progress` 與 `task_finished` 事件。錯誤統一為 `RpcError { code, params, message_key, detail? }`（53 種 code，從各服務錯誤逐一對應，無萬用分支）。stdio JSON-RPC 一行一個物件。前端 `createClient(transport)` 為型別化客戶端，另有 `createLineTransport`（Decky 子行程用）與 `mockTransport`。
- 協調者整合修正：補上 T54 新增的 `LaunchError::NoOptionsString` 對應；`tools.remove_leftovers` 的說明改為「移到垃圾桶」。
- T61 回報的服務層缺口，交給 T45／T60 處理或列為已知限制：
  1. 服務層自己不會從版本清單設定 MAKO 元件與相容性資料，目前由 `Backend::open` 接線（Tauri 也必須透過 `Backend` 開啟服務）。
  2. 單一 `Mutex<Service>`：長時間任務執行中，其他讀取會等待；只有 `runtime.poll` 會回傳上一次結果（`stale: true`）。任務不能取消。
  3. 變更寫入目標要三步（`games.set_write_target` → `games.scan` → `launch.migrate_target` 帶舊目標），介面需自行串起來。
  4. `games.scan` 之後要另外呼叫 `mako.sync`。
  5. `runtime.poll` 一次會掃兩遍 `/proc`（MAKO 與升頻各一次）。
  6. `uninstall`、`repair`、`update`、`scan` 等沒有進度回呼，只有開始與結束事件。
  7. HelixSR 建置的進度文字是 HelixSR 自己輸出的英文，不是翻譯鍵。
  8. MAKO 設定 schema 與執行狀態的巢狀型別沒有 ts-rs 匯出，前端型別是手寫的 `runtime-types.ts`（有測試比對實際序列化結果）。
- 2026-11-30：新增 **T55（6b，sonnet／medium）**：`fgsa-steam` 的 CEF 測試偶發失敗（連跑 8 次約 1 次，失敗的測試不固定，都在連線模擬用戶端時）。合併 T44 後的整合關卡發現，與 T44 無關。需判斷問題在通訊程式還是測試的模擬伺服器，並修正。
- T44：HelixSR 3.4 的底層支援完成。補幀設定為有型別的 `FgConfig`（倍數 2–6、動態倍數與目標幀率、上限、場景切換、延遲節奏、選單中暫停），每項帶 `verified` 標記。3.4 的補幀不需建置與下載，建置時只下載 NVIDIA 的 DLSS DLL 與 DXC。未新增 `FgBlock` 變體（服務層有完整比對），「遊戲內缺補幀檔案」暫用 `NotBuilt`，由 T45 一併處理。
- T55：偶發失敗的原因全在測試檔，通訊程式 `cef.rs` 沒有問題、未修改。三個測試缺陷：(1) 模擬伺服器沒把 HTTP 請求讀完就關閉連線，核心因此送出 RST，客戶端有時還沒讀到回應；(2) 「已關閉的埠」測試釋放埠後被平行的其他測試佔用；(3) 寫出假 `steam` 腳本後立刻執行，平行測試 fork 時繼承了寫入中的檔案描述元，exec 得到 ETXTBSY。修正後預設執行緒數連跑 500 次、單執行緒 60 次、64 執行緒 150 次全過（修正前約 10% 失敗）。真實 Steam 用戶端不受影響。

### 第 6b 波回報摘要
- T60：Tauri 2 桌面殼完成。單一 `rpc` 指令在行程內呼叫 `Backend`；事件以 `fgsa://event` 轉送；執行狀態輪詢只在視窗使用中才跑（浮水印開啟時視窗隱藏仍以 5 秒慢速輪詢，否則浮水印永遠不會出現：這是對原規格的唯一偏離）。在 Wayland 工作階段會自動以 XWayland 重新啟動整個程式，浮水印才能定位、置頂、點穿；代價是主視窗在分數縮放下可能較模糊，`FGSA_NATIVE_WAYLAND=1` 可關閉（浮水印隨之停用）。實測：以空的暫時 HOME 啟動 15 秒未當掉，畫面正常、偵測到 GPU、首次啟動頁出現。**未驗證**：浮水印視窗本身（建立、位置、點穿）、多螢幕、封面圖的 asset 協定、單一實例、視窗狀態還原。
- T60 回報的後端缺口（列為 T56）：沒有「啟動器是否執行中／寫入方式」的 RPC；首次啟動旗標只存在 webview 的 localStorage。
- T45：HelixSR 3.4 補幀接線完成（78 個 RPC 方法）。新增 `scaler.hx_frame_generation`、`scaler.hx_set_frame_generation_config`、`games.change_write_target`；MAKO 與 HelixSR 補幀同時開啟回傳警告、不擋。`Service::open` 自行載入內建版本清單與相容性資料；`scan()` 自動做 MAKO 路徑同步；`runtime()` 只掃一次程序。`helixsr.build` 改為先下載並解開發布檔才詢問第三方下載同意（清單取決於發布檔內容），未同意前不建置。
- T45 回報的既有缺陷（列為 T56）：`foreign::detect_foreign` 把經由上游 bridge 安裝的 HelixSR Scaler（紀錄寫「installed by HelixSR Desktop」等）當成外部安裝，導致之後的計畫／套用／更新全被 `ForeignInstall` 擋下。舊 Scaler 助手的行為是與 HelixSR 自己的 setup／App 互通，這類安裝應視為原生可管理。
- 協調者整合修正：T60 的假資料與兩個測試補上 T45 新增的 `ScanSummaryDto.mako_sync`。
- T55：見上（CEF 測試偶發失敗，原因在測試檔）。

### T56 與第 7 波的安排
- T56：修正「經上游 bridge 安裝的 HelixSR 被當成外部安裝」（HelixSR 自己紀錄格式的安裝一律視為原生可管理）；新增 `launch.launchers`（各啟動器是否執行中與寫入方式）、`app.gpu`、設定欄位 `first_run_done`（有舊資料的使用者視為已完成）；前端改為每個畫面區域各自的文字檔（`apps/desktop/src/i18n/<area>.{en,zh-TW}.ts`，以 glob 自動載入）與面板檔（`apps/desktop/src/panels/*`）。RPC 方法共 80 個。
- 協調者整合：假後端也改成每區域一個檔案（`apps/desktop/src/dev-fixtures/<area>.ts`，glob 自動載入）。
- 第 7 波調整（2026-11-30）：畫面任務依檔案歸屬重新劃分，互不重疊：
  - **T70** 遊戲列表頁與卡片（`pages/GamesPage.tsx`、`games/*`）
  - **T72** 補幀與升頻面板（`panels/UpscalePanel.tsx`、`upscale/*`）
  - **T71** MAKO 完整設定面板（`panels/MakoPanel.tsx`、`mako/*`）
  - **T75d** 詳細資訊與記錄檔面板（`panels/DetailsPanel.tsx`、`panels/LogsPanel.tsx`）
  - **T76** 元件與更新頁、首次啟動精靈（`pages/ComponentsPage.tsx`、`pages/FirstRunPage.tsx`）
  - **T77**（新增）工具頁與設定頁（`pages/ToolsPage.tsx`、`pages/SettingsPage.tsx`）
  - **T73**（併入原 T74）Decky 外掛：後端轉接與面板（`apps/decky/*`）
  原 T75（把面板接進列表）不再需要：面板以固定的 props 合約由 T56 預先建立，T70 直接匯入。

### 第 7 波進行中的紀錄
- 第一次啟動時七個任務全部在讀資料階段被用量上限中斷（未寫出程式，worktree 被清除），非驗收失敗。重新啟動時改為把任務說明存檔（scratchpad `briefs/T7*.md`，另備份於 `.claude/briefs-backup/`），並要求一有成果就先提交。
- T71 ✅ 完成並合併（sonnet；前端測試 340 項通過）。著色器變更與設定共用同一個未套用變更列，按「套用」才寫入。未做：自訂著色器、著色器總開關、拖曳排序（改用上下移動按鈕）——後端沒有對應功能。
- **待辦（第 7 波合併後）**：開發用假後端（`apps/desktop/src/dev-fixture.ts` 與相關測試）用了真實遊戲名稱，要一次替換成設計稿的虛構名稱。這份假資料會被打包進前端（在瀏覽器中開啟時使用），不該含真實遊戲名稱。

### 第 7 波回報摘要
- 桌面六個畫面與 Decky 外掛全部完成。成品截圖在 `docs/design/implemented/`。
- 協調者整合修正：(1) `panels.test.tsx` 的合併衝突，最後整個移除（四個面板都已是真的）；(2) T76 的測試預設資料對齊 T77 的假後端；(3) 假後端方法歸屬衝突（協調者的任務說明讓 T72／T76 都定義 `mako.status`、T72／T77 都定義 `lossless.status`），改為每個方法只有一個區域擁有，並新增 `dev-fixtures/overlap.test.ts` 防止再發生；(4) CI 自合併 Tauri 殼起就失敗（Ubuntu runner 缺 WebKitGTK 等系統函式庫），已補上系統套件安裝，並加入前端建置、Decky 轉接測試、Decky 打包檢查、版本清單驗證。
- T73（Decky）：以 Rust 後端子行程方式運作，實際以真的 `fgsa-backend` 跑過端對端（非在 Decky 內）。完整打包成功，zip 7.7 MB，連續兩次建置雜湊相同。**完全未在真實的 Decky Loader／Steam 遊戲模式執行過**：用到的 Decky 與 Steam 介面名稱及出處列在該任務回報（`@decky/ui` 的 `SliderField`、`Focusable.onButtonDown`、L1/R1 換頁等只見於型別定義，未見於參考外掛）。遊戲模式中一律不提供「關閉 Steam」。
- 各畫面共同回報的缺口，交給第 8 波的整合任務：
  - T78a（後端）：`games.details`（exe 資料夾、Wine prefix、各入口的啟動設定）、`mako.status` 的下載大小、上游警告文字的讀取、`scaler.log` 的型別化摘要、遊戲模式用的「不可關閉 Steam」模式、缺少的進度事件、進度與記錄鍵的完整清單。
  - T78b（前端）：假資料的真實遊戲名稱改為虛構名稱；系統資料夾選擇對話框（詳細資訊、設定、元件頁都在用文字欄位）；錯誤與進度文字集中到共用字典（各區域目前各自定義了重複的 `error.*`）；`backend.<id>` 標籤；用語統一（例如「DLSS 影格生成」）與英文單複數；所有頁面的繁中成品截圖。
- 設計與實作的差異（已知、暫不處理）：沒有「選擇執行檔」；沒有自訂著色器與著色器總開關；著色器排序用上下按鈕；下載不能取消；離線時下載按鈕未停用；首次啟動精靈不含 HelixSR；Decky 的 HelixSR 建置只建預設選項。

### 第 8a 波回報摘要
- T78a：新增 `games.details`、`scaler.warning_text`；`mako.status` 加下載大小；`scaler.log` 加型別化摘要；「不可關閉 Steam」模式（`FGSA_NO_STEAM_CLOSE=1`，`steam_must_close` 帶 `can_close`）；`games.scan` 與修復／更新／改檔名有階段進度；進度與記錄鍵的完整清單（`message-keys.generated.ts`）。RPC 方法共 82 個。`scaler.uninstall` 與 `mako.uninstall` 仍只有開始與結束事件（服務呼叫是單一步驟）。協調者整合修正：新增的回傳欄位在 TS 中改為選填的一般數字（原本產生成必填的 `bigint`，導致現有畫面型別檢查失敗）。
- T80：圖示（原創標誌）、桌面項目、AppStream metainfo、AppImage 與 `.bin` 的建置腳本。**`.bin` 實際建置並測試通過**（11.7 MB；自我檢查、安裝到暫時目錄、原地升級、移除、重建後位元組相同、竄改一位元組會被拒絕）。**AppImage 未能產出**：這台機器沒有 `mksquashfs`（squashfs-tools），AppDir 已備妥但未封裝也未執行。應用程式識別碼統一為 `io.github.mosesmoon.FGScalerAssistant`。`.desktop` 的 `StartupWMClass` 為推定值。程式沒有 `--version` 參數，安裝檔的自我檢查只檢查執行檔與相依函式庫，不啟動程式。
- T81：Flatpak 的兩份 manifest（包裝預建執行檔／從原始碼）與建置腳本，GNOME 51 執行環境。**完全未實際建置或執行**。權限等同無沙盒隔離（必須讀寫 Steam、Heroic、Lutris、MAKO 的檔案並在主機執行指令）。
- T82（haiku）：AUR `fg-scaler-assistant-bin`。校驗碼與維護者為佔位符，發布時以 `packaging/aur/update.sh <版本>` 填入；AUR 是獨立 repo，須由使用者自行推送。`mako-renderer-bin` 的 AUR 套件名稱未查證。
- 協調者整合修正：圖示補上 freedesktop 標準目錄結構（Flatpak 與 AUR 預期的 `icons/hicolor/<尺寸>/apps/`，T80 產出的是平鋪結構）。
- CI：修正後 Rust 與打包檢查都通過；剩一個前端測試只在 GitHub runner 上失敗（`HxFrameGeneration.test.tsx` 的範圍錯誤測試，本機重跑皆通過），交給 T78b 找出時序原因。

### 波次 8b 回報摘要（2026-12-01）
- **T84（文件）**：README 中英文、功能介紹、實機驗證清單（67 項）、CREDITS 已合併。
- **T78b（前端整合，opus／high，未升級）**：
  - 假資料全改虛構遊戲名稱，新增 `invented-names.test.ts` 防止真實名稱回流。
  - 系統資料夾選擇對話框（`tauri-plugin-dialog`，走 xdg-desktop-portal；只開放自家 `pick_folder` 指令）。尚未在實機殼內執行過。
  - 錯誤、進度、紀錄、`backend.<id>` 文字集中到 `packages/ui/src/i18n/{errors,tasks,labels}`；桌面與 Decky 共用。
  - 確認對話框與「需關閉 Steam／啟動器」流程各合併成一份（`ConfirmationDialog.tsx`、`changeFlow.tsx`）。
  - CI 上才失敗的 `HxFrameGeneration` 測試：原因在元件（`NumberField` 用 `useEffect` 同步文字，負載高時把舊值寫回），已改成渲染時同步；壓力測試 500 次 0 失敗。
  - 成品截圖 21 張在 `docs/design/implemented/final/`；含真實遊戲名稱的 7 張舊截圖已刪除。
- **偏離**：英文介面仍用「GPU」而非改寫（約 70 處，未動）。T78b 的提交尾註寫的是 Opus 5.5（實際執行的模型）。
- **仍缺（後端）**：接手安裝與 MAKO 啟用／匯入沒有 `progress.*` 鍵（卡片顯示「處理中…」）；`OptiScaler.log` 沒有摘要。
- **未驗證**：`StartupWMClass=fgsa-desktop` 為依原始碼推導，未實機確認。

### 打包補強（協調者，2026-12-01）
- 新增 `packaging/tarball/build.sh`：產生 AUR 套件要下載的 `fg-scaler-assistant-<版本>-x86_64.tar.gz` 與 `.sha256`（已實際建置，11.9 MB）。
- 用本機壓縮檔跑過 `makepkg`：發現並修正 `PKGBUILD` 把圖示裝到 `/usr/share/icons/<尺寸>`（少了 `hicolor`）的錯誤；另把 `CREDITS.md` 與 7-Zip 授權檔一併裝入。
- Flatpak（預建版 manifest）已實際建置成功（7.0 MB）；沙盒內 `ldd` 無缺少的函式庫（runtime glibc 2.44）。尚未安裝執行。
- 仍未做：AppImage 需要 `squashfs-tools`；Flatpak `--from-source` 版未建置；`PKGBUILD` 的維護者與 checksum 待發行時填入。

### 使用者追加的三項（2026-12-01）
- **舊工具授權**：`legacy-python` 分支與 `mosesmoon/scaler-assistant` 已加 `LICENSE`（GPL-3.0-or-later）與 README 聲明並推送；`CREDITS.md` 已更新。
- **「GPU」用語**（協調者）：13 個訊息檔共 43 行，英文統一為 "graphics card"、中文統一為「顯示卡」（含 MAKO 的 "GPU Headroom" → "Graphics card headroom"／「顯示卡餘裕」，與上游名稱不同）。新增 `packages/ui/src/i18n/terms.test.ts` 防止回流。
- **T85（sonnet，未升級）**：接手安裝、MAKO 啟用、MAKO 匯入的專屬進度文字。這三個是一般 `write` 方法，沒有進度事件通道；改成 `long` 會動到線上參數與十個以上檔案，所以採較小做法：在 `keys.rs` 登記 `progress.<method>.start` 三個鍵，由介面在呼叫時自行顯示。**未涵蓋**：升頻面板、詳細資訊與工具頁裡的同三個呼叫（各有自己的忙碌顯示）、Decky 的 MAKO 頁。
- 合併後整合關卡通過：Rust 1309、桌面 539、Decky 151、UI 150、Decky Python 45。受用語影響的 6 張成品截圖已重拍。

### 波次 9 最終驗證（2026-12-01）
- **T90a（sonnet／high，未升級）**：`crates/fgsa-backend/tests/e2e.rs`，只透過 `Backend::call` 在假資料樹上跑完整流程：掃描 → Heroic 遊戲與 Steam 捷徑合併 → MAKO + FSR 4.1 Lite → 換成 OptiScaler+HelixSR → Heroic 遊戲套用 FSR 3（寫入 Heroic 設定，不寫捷徑）→ 全部移除後逐位元組還原。未發現產品缺陷，沒有 `#[ignore]`。
  - 逐位元組比對排除：工具自己的狀態與資料目錄、設定檔旁的 `.fgsa.bak` 備份、MAKO 的 `profile-metadata.json`（建立第一個設定檔時產生，移除後只剩預設 `mako`）。
  - 未涵蓋：Steam 執行中（CEF 即時寫入）、Flatpak、Lutris；遊戲在 `localconfig.vdf` 原本沒有項目時，移除後會留下一個空的 `LaunchOptions`（既有行為，非逐位元組還原）。
- **實機啟動（協調者）**：release 版在 Xvfb、隔離的空白家目錄下啟動成功，真實後端；偵測到顯示卡與系統套件安裝的 MAKO Renderer 4.6.0；首次啟動引導走到第 3 步；X11 視窗類別 `fgsa-desktop` 與 `StartupWMClass` 一致。
- **啟動時發現並修正**：
  - 介面語言取自 WebKit 的 `navigator.languages`（跟 `LC_CTYPE`），在 `LANG=zh_TW`、`LC_CTYPE=en_US` 的桌面顯示英文。改為由殼層回報訊息語系（`LANGUAGE`→`LC_ALL`→`LC_MESSAGES`→`LANG`），浮水印視窗經共用儲存取得。
  - `log.mako.sync.ok` 在沒有變更時仍顯示「已更新」，改為「已檢查 MAKO 設定檔」。
- **未做**：未以使用者真實家目錄啟動（會觸發一次性舊資料匯入）；未按下載；Wayland 原生、浮水印實際顯示、Decky 實機、AppImage（缺 `squashfs-tools`）皆未驗證。見 `docs/verification-checklist.zh-TW.md`。

### MAKO 5.5.0 支援與 AppImage（2026-12-05）
使用者要求：安裝 `squashfs-tools` 後建置 AppImage；比對上游 MAKO／HelixSR 的新功能；做 MAKO 5.5.0 支援。HelixSR 上游最新仍是 3.4.1（與清單一致），未動。

- **AppImage（協調者）**：`squashfs-tools` 由使用者授權安裝。本機的 appimagetool（2023 版）自己傳 `-mkfs-time` 給 mksquashfs，與 `SOURCE_DATE_EPOCH` 衝突；`packaging/appimage/build.sh` 改為只在輸出含該衝突訊息時，去掉變數重新打包（檔案時間已先正規化）。連續建置兩次雜湊相同。AppImage 已建出並可解開，尚未實際執行。
- **清單與設定（協調者）**：
  - `manifest.json` 的 `mako-renderer` 改為 5.5.0；三個檔案的 SHA-256 與 GitHub 的 asset digest 一致。下載主壓縮檔比對：安裝清單（`inventory.rs`）的每個路徑都在；`mako-cli` 內含 `prepare-mako-fg`、`launch-profile`。**未在實機安裝執行**，清單標記 `[UNVERIFIED]`。
  - 設定世代新增 `V5_5`：`anti_lag`（需重啟，放在「節奏與限制」）與 MAKO 監控介面 6 個鍵（新區段 `overlay`；位置與水平列位置依樣式擇一顯示）。規則新增 `overlay_on`／`overlay_bar`／`overlay_not_bar`（Rust、桌面、Decky 三處同步）。只在安裝的 Renderer ≥ 5.5 時出現。未納入：`zink_gamescope_composition`（屬啟動腳本設定，本工具不產生該腳本）。
- **T96（sonnet／high，未升級）**：Remote Play 覆寫跟上 5.5 的 CLI。新增 `steamrt64` 用戶端（優先於 `ubuntu12_64`）、容器進入點前置腳本（與上游逐字相同，協調者以程式比對確認）、經主機 loader 的直譯器檢查、`ld-linux*` 串流偵測、`steam_updated` 狀態、`remote_play.reapply`（搬到新用戶端／Steam 更新後重新套用）。
  - 與上游不同：先寫新包裝再退役舊的；失敗時全部復原（上游會停在「已移除未重套」）；`disable` 仍只還原第一次 `enable` 做的事。
  - 以安裝的 `remote_play_core.py` 是否含 `CONTAINER_CLIENT_DIRECTORY` 判斷是否啟用新邏輯；5.0.x 行為不變。
  - 未做：啟動時自動重新套用（上游 Qt／Decky 會做）；目前只在使用者按「重新套用」或再次啟用時進行。
- **T95（sonnet／high，未升級）**：
  - MAKO FG 著色器準備：讀 `~/.cache/mako-render/mako-fg/prepared.json` 與鎖檔判斷狀態；`mako.fg_shaders`／`mako.prepare_fg_shaders`；由本工具安裝或更新 Renderer 成功後自動開始一次（失敗只記錄）。桌面在「元件與更新」的 MAKO 區塊，Decky 在 MAKO 頁。啟動方式為 `env -i PATH=… HOME=… setsid mako-cli prepare-mako-fg --background`。
  - 重設設定檔：`mako.reset_settings`。與上游不同：只把本工具 schema 擁有的鍵寫回預設值（不刪鍵），並移除 `handheld`／`docked`；只關掉本工具管理的著色器效果，其他 `effects` 項目保留。預設值是引擎預設（目標 120 FPS），不是 Decky 的 90 FPS。
- **流程問題**：兩個 worktree 都從 `origin/main`（b12a801）而非本機 `main` 分出，T95 的說明卻以本機新提交為前提；中途通知 T95 先合併 `main`，最後兩者皆乾淨合併。之後分派前要先推送，或在說明中指定基底。
- **整合關卡通過**：Rust 1362、桌面 562、Decky 162、UI 161、Decky Python 45；後端自我檢查 86 個方法。升級紀錄：無。
- **未驗證**：以上全部未在真實的 MAKO 5.5、Steam、Steam Runtime 容器或 Decky 上執行。
- **另外發現**：每日上游檢查排程自 12/1 起失敗，原因是 repo 設定不允許 GitHub Actions 建立 PR（更新內容已在 `upstream-update` 分支）；需使用者到 repo 設定開啟。

### 「由 Decky 管理」判定修正（協調者，2026-12-05）
使用者實機回報：只裝了 MAKO Decky 2.0.0 外掛資料夾、它的 Renderer 從未安裝，本工具卻顯示「由系統管理」且不給安裝。使用者核准放寬原決策（「偵測到 MAKO Decky 只使用、不覆蓋」）如下：
- 只有外掛資料夾、沒有它的 payload，且圖層不屬於 Decky：不算第二個管理者，政策回到 `CanInstall`／`CanUpdate`；`mako_status().installed` 與 `mako_installed` 改用 `Detection::has_renderer()`（先前只要偵測到外掛就當成已安裝）。Remote Play 的檢查同步放寬（上游 CLI 本來就不看外掛資料夾）。
- 外掛已裝自己的 Renderer：維持只使用、不覆蓋；與獨立安裝並存仍判定為衝突。
- 介面：Decky 管理時標籤改為「由 Decky 外掛管理」（桌面與 Decky 更新頁）；只有外掛時顯示提示「之後若用該外掛自己的安裝按鈕會蓋掉這一份」，偵測列寫「尚未安裝它的 Renderer」。
- 已用使用者機器的真實狀態呼叫唯讀的 `mako.status` 確認：`can_install`、未安裝、可安裝 5.5.0。實際安裝仍未執行。

### AMD FSR 4.1.2 Lite 無法下載（協調者，2026-12-05）
使用者實機回報。兩個原因，都在 `fgsa-updater/src/fetch.rs` 的真實下載器：
- 沒送 AMD 驅動伺服器要求的 `Referer`／`User-Agent`（常數寫在 `amd_driver.rs` 卻沒人用），伺服器回 302 轉到網頁。改為對 `drivers.amd.com` 送出這兩個標頭（`request_headers`，有測試）。
- `timeout_recv_body` 是整個回應的總時限，原本 120 秒，1.7 GB 不可能下完（MAKO Flatpak 190 MB 在慢線路也會超時）。ureq 沒有閒置逾時，改為 6 小時。
- 實機驗證：以新下載器連線讀到 `MZ` 開頭；另用 curl 完整下載 1,782,243,424 位元組，用內附 7zzs 抽出兩個同名 DLL，大小 85,684,104 的那個 SHA-256 與記錄一致（先前標為未驗證的「7-Zip 能否開啟安裝檔」已確認可行，約 3 秒）。應用程式內的完整流程仍未實際按過。

### 接手沒有紀錄的 OptiScaler（協調者，2026-12-05）
使用者實機回報「接手都失效」。原因：他機器上被標為其他工具安裝的遊戲（4 款）都是沒有任何工具紀錄的 OptiScaler（`dxgi.dll` + `OptiScaler.ini`），原規則一律 `Manual`，但介面仍顯示「接手」，後端回 `NothingToTakeOver`。使用者核准「保守接手」：
- `foreign.rs`：`account_unrecorded` 只把可證明的檔案列入 `created`：帶 OptiScaler 特徵的代理 DLL、只有 OptiScaler 會用的檔名（`OWN_FILES`）、`OptiScaler/` 與 `D3D12_Optiscaler/` 資料夾、`plugins/OptiPatcher.asi`、位元組帶特徵的 `nvngx.dll` 類檔案；有 `.b` 備份則還原。遊戲也可能自帶的 FSR／XeSS 函式庫列入 `left_in_place` 不動。
- `takeover_plan`：理由**只有** `NoRecord`、種類是 OptiScaler／HelixSR Scaler、且 `created` 非空時給步驟；其他疑慮（檔案被換、紀錄衝突、未驗證的配置、只有 ini 沒有 build）仍為 `Manual`。信心等級仍標為 `Low`。
- **與向使用者說明時不同的一點**：`amdxc64.dll` + `amdxcffx64.dll`（FSR 4 注入器那一對，AMD 驅動檔，遊戲不會自帶）兩個都在時一併移走。若留下，接手後會立刻被偵測成另一個「FSR 4 注入器」外部安裝（只能手動），遊戲仍被擋住。已在回報中告知使用者。
- 全程只「移到 `fgsa-takeover-backup/`」，不刪除；`WINEDLLOVERRIDES` 經啟動選項層移除。
- 已用使用者四款遊戲的真實資料夾唯讀預覽計畫（各 6 步，留下的都是 `amd_fidelityfx_*`／`libxess*`）；實際接手未替使用者執行。
- 仍缺：DTO 沒有「可否自動接手」旗標，其餘只能手動的情況（ANR FG、單獨的 FSR 4 注入器等）按鈕仍會顯示；這次只把錯誤訊息改成說明原因與下一步。
- 另：`hxsetup::dxc_wrapper_turns_paths_into_drive_z` 在平行負載下偶發失敗一次（寫完腳本立刻執行），重跑三次皆過，未處理。

### 單獨的 FSR 4 注入器檔案也可保守接手（協調者，2026-12-06）
使用者回報空之軌跡顯示「由 DMFG 安裝」且無法接手。資料夾裡只有 `amdxc64.dll` + `amdxcffx64.dll`、`OptiScaler/` 資料夾與改名停用的 `dxgi.dll.old`，沒有任何紀錄。
- `detect_injector` 原本一律標為 Decky MultiFrameGen：這一對檔案本身不指向任何工具（手動放入同樣常見），改標 `Unknown`。
- 給保守計畫：移走這一對與旁邊的 `OptiScaler/` 資料夾；理由只有 `UnverifiedLayout` 時才給步驟，另有疑慮仍為手動。`dxgi.dll.old` 不動。
- 使用者前一版已成功接手 Forza Horizon 6 等四款（資料夾內已有 `fgsa-takeover-backup/`）；全部 Steam 遊戲唯讀掃描後，只剩空之軌跡被判為外部安裝，且新版可接手。
- AMD Lite 在使用者機器上已能下載（觀察到暫存檔成長到 1.46 GB）。暫存資料夾 `.download-amd-lite` 在抽取後（成功或失敗）都會刪除；但下載途中關閉程式會留下不完整的檔案，直到下次重試時被覆寫。未處理。

## 掃描快取沿用舊的外部安裝判定（2026-12-06）

- 現象：空之軌跡在修正版仍顯示「由 DMFG 安裝」。
- 原因：`LayoutCacheEntry` 把 `detect_foreign` 的結果連同版面一起快取，只在資料夾時間戳或 `LAYOUT_VERSION` 變動時重掃；偵測規則改了但資料夾沒動，舊結果就一直被沿用。
- 修正：新增 `fgsa_scaler::foreign::DETECTION_VERSION`（目前 2），快取項目多記 `foreign_version`，不一致就重掃。舊快取沒有此欄位（讀成 0），升級後第一次掃描會全部重新偵測。
- 規則：日後只要 `detect_foreign` 對同一批檔案可能給出不同答案，就要調高 `DETECTION_VERSION`。
- 測試：`layout_cache_hit_and_invalidation` 增加此情境；Rust 1370 全數通過。

## 偵測並修正重複的 %command%（2026-12-06）

- 起因：空之軌跡的 Steam 啟動選項是 `WINEDLLOVERRIDES="xinput1_4=n,b" %command% ~/.local/bin/mako-launch %command%`。我們自己寫入時只會保留一個 `%command%`，但看到已有 `mako-launch` 就判定為已套用，所以不會發現這種錯誤。
- 規則（`launch_apply::single_command`）：只保留最後一個 `%command%`；第一個與最後一個之間的字詞，以 `-` 開頭的（`--` 除外）視為遊戲參數，移到 `%command%` 後面，其餘（包裝器、`KEY=值`、`--`）留在前面；第一個之前與最後一個之後的內容不動。引號內的 `%command%` 不算。
- 後端：`LaunchView.command_fix`、`GameDto.launch_command_repeated`（只看寫入目標）、RPC `launch.fix_command`（透過 `set_raw` 寫回，沿用 Steam 執行中改走即時寫入、否則改檔的路線；已只有一個時不寫入）。
- 介面：桌面版詳細資料「啟動選項」區塊顯示警告、修正後的文字與「修正啟動選項」按鈕（走 `useChangeFlow`，Steam 必須關閉時會詢問）；遊戲頁 MAKO 欄位也有同樣的警告與按鈕；Decky 遊戲頁顯示警告與按鈕。沿用既有的警告／動作樣式，沒有新版面。
- 實機（唯讀）：整個遊戲庫只有空之軌跡被標記，建議的修正為 `WINEDLLOVERRIDES="xinput1_4=n,b" ~/.local/bin/mako-launch %command%`。實際寫入未代為執行。
- 測試：Rust 1372、桌面 567、Decky 163、UI 161、Decky Python 全數通過。

## 發布 2.0.0（2026-12-08）

- 使用者決定以 `v2.0.0` 發布：儲存庫既有的 Release 是舊 Python 版 MAKO 助手的 1.0.1 到 1.3.0，版本號延續下去。
- 版本號位置：`Cargo.toml`（workspace 與各 crate 的 path 相依）、三個 `package.json`、`tauri.conf.json`、AppStream metainfo；README 兩種語言改寫「狀態」與「安裝」段落（仍保留未在實機驗證的項目清單）。
- AUR：`packaging/aur/` 的 `pkgver` 與檢查碼要等 Release 上線後用 `update.sh 2.0.0` 更新；推送到 AUR 由使用者執行。

## Upstream versions 排程（2026-12-08）

- 現象：每日排程把更新推到 `upstream-update` 分支後，在 `gh pr create` 失敗（儲存庫不允許 Actions 建立 pull request）。
- 修正：`.github/workflows/upstream.yml` 在這種拒絕時改為開啟或更新 issue「Upstream versions (unverified)」，附上 compare 連結；其他錯誤仍然失敗。儲存庫的安全設定沒有更動。
- 驗證：手動觸發一次成功，開出 issue #1（`fsr4-dll: dll-2026-11-05 -> dll-2026-11-22`，未合併、未驗證）。

## README 截圖（2026-12-09）

- `docs/screenshots/{en,zh-TW}/` 各 10 張（1280×800、深色、2.0.0）：遊戲頁、補幀與升頻、FSR 4.1 有損版提醒、MAKO 設定、詳細資訊、接手管理、元件與更新、工具、設定、首次設定。
- 來源是桌面版開發預覽的示範資料（`npm run dev -w fgsa-desktop`，虛構的遊戲與路徑），以無頭 Chromium 擷取；不是實機畫面。
- 兩份 README 的首圖改用新的遊戲頁，並在「狀態」之後加上截圖段落。`docs/design/implemented/` 的舊圖保留為設計紀錄，功能指南仍引用其中兩張。
- 另加 Decky 面板兩張（`11-decky-upscaling`、`12-decky-frame-generation`，兩種語言）：以外掛的 `Panel` 搭配仿 Steam 控制項的暫時預覽頁算出，不是遊戲模式實機畫面，README 有註明。預覽頁未放進儲存庫。
