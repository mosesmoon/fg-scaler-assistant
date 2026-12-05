# 實機驗證清單

這份清單是專案負責人在發布第一個版本之前，要在真實硬體上逐項確認的事。程式到目前為止都只用測試資料做過自動化測試；下面每一項，都是 `PLAN.md` 標為未驗證、須實機確認、遺留風險，或是「依參考資料推定」的事，再加上最後的端對端流程。請從上到下依序做完。

- **測試機：** 一台 CachyOS 桌面電腦（建議 AMD 顯示卡；如果能再借到 NVIDIA 或 Intel 的機器，在 F、H、K 各項多測一次更好），以及一台 Steam Deck（遊戲模式與桌面模式都要用）。每一項開頭的標記表示在哪裡做：【桌面】【Deck】【兩者】。
- **測試遊戲：** 準備幾款不重要的遊戲：一款 Direct3D 12（最好有 DLSS 補幀）、一款 Direct3D 11、一款 Vulkan，一款有 FSR 3.1 DLL 的，再加一款 Heroic 的與一款 Lutris 的。不要拿有反作弊的線上遊戲來試。
- **版本：** 以 `manifest/manifest.json` 為準（MAKO Renderer 5.5.0、OptiScaler 0.9.4、HelixSR 3.4.1、FSR 4.1 DLL `dll-2026-11-05`、ANR FG V.B20）。上游已有較新的版本（OptiScaler 0.9.5、FSR 4 `dll-2026-11-22` 等），那些不在這份清單的範圍。

## 事前準備與回報方式

**每一項都要這樣記錄。** 在要測的遊戲資料夾做「前後快照」，確認還原是逐位元組相同的：

```bash
# 動手之前
find "<遊戲資料夾>" -type f -print0 | sort -z | xargs -0 sha256sum > ~/before.sha256
# 做完安裝、再移除之後
find "<遊戲資料夾>" -type f -print0 | sort -z | xargs -0 sha256sum > ~/after.sha256
diff ~/before.sha256 ~/after.sha256 && echo "完全相同"
```

Steam 的設定也先備份：`cp -a <Steam>/userdata/<id>/config ~/steam-config-before`（Heroic 備份 `~/.config/heroic`，Lutris 備份 `~/.config/lutris`）。

**取得記錄。**

- 從終端機啟動程式並保留輸出：`FGSA_LOG=debug fg-scaler-assistant 2> ~/fgsa.log`（AppImage 就執行 AppImage 檔）。
- 程式的狀態檔：`~/.config/fg-scaler-assistant/state.json`。
- 畫面下方「活動紀錄」抽屜的內容（展開後複製）。
- 遊戲資料夾裡的 `OptiScaler.log`、`helixsr.log`（也可以在遊戲的「記錄檔」分頁看）。
- MAKO：`~/.config/mako-render/conf.toml`，以及「工具 > 診斷 > 建立報告」產生的 `~/.config/fg-scaler-assistant/diagnostics/` 內的檔案（分享前先看過內容）。
- Steam Deck 上的 Decky：Decky 自己的記錄資料夾（慣例是 `~/homebrew/logs/FG-Scaler-Assistant/`）與 `journalctl -u plugin_loader`。

**回報格式。** 每一項回報：項目編號、通過或失敗、機器與顯示卡、遊戲名稱與繪圖 API（可以只寫 DX12、DX11 或 Vulkan）、失敗時附上上面列的檔案。失敗之後不要手動修，先留著現場。

---

## A　MAKO Renderer 透過上游安裝程式安裝

背景：MAKO 5.5.0 的壓縮檔自帶安裝程式；本程式只負責下載、驗證、呼叫它，再清點結果。實際呼叫上游安裝程式，從來沒有在真實機器上試過。

### A1　全新安裝並顯示版本【桌面】【Deck】

- **做什麼：** 先確認機器上沒有 MAKO（沒有 `~/.local/bin/mako-launch`、沒有 `~/.local/share/mako-render`）。在「元件與更新」頁按 MAKO Renderer 的下載或安裝，同意下載，等它完成。
- **通過的樣子：** 進度依序顯示下載與驗證、安裝、設定；完成後顯示「MAKO Renderer 5.5.0 已安裝」。`~/.local/bin/mako-launch`、`mako-cli` 存在；`~/.local/lib/libmako-render.so` 存在；`~/.local/share/vulkan/implicit_layer.d/VkLayer_MAKO_render.json` 存在；`~/.local/share/mako-render/installer/installed-files.sha256` 存在。全程沒有要求 root。頁面顯示的版本等於實際安裝的版本（`mako-cli` 沒有 `--version`，版本是從安裝狀態檔或 `libmako-render.so` 取得的）。`vulkaninfo` 能列出 MAKO 的圖層。
- **失敗時回報：** `~/fgsa.log`、活動紀錄、上面那幾個路徑的 `ls -lR` 結果、`~/.local/share/mako-render/installer/` 底下的檔案、`vulkaninfo --summary` 的輸出。

### A2　解除安裝【桌面】

- **做什麼：** 在已安裝的狀態按「解除安裝」，第一次不勾「同時移除 MAKO 的設定」。再重新安裝一次，第二次勾選。
- **通過的樣子：** 第一次：MAKO 的檔案與 Vulkan 圖層都被移除，`~/.config/mako-render/` 仍在，並顯示「設定已保留」；仍把已移除啟動器寫在啟動選項裡的遊戲被列出。第二次：設定資料夾也一併移除。除了 MAKO 自己的檔案之外，沒有任何其他檔案消失（用 `~/.local` 的前後 `find` 清單比對）。
- **失敗時回報：** 前後的 `find ~/.local ~/.config/mako-render` 清單、`~/fgsa.log`。

### A3　由別人管理的 MAKO：只使用、不覆蓋【桌面】【Deck】

- **做什麼：** 依序製造四種情況再開啟程式：(1) 以 `mako-renderer-bin` 系統套件安裝；(2) 以 MAKO Decky 外掛安裝（Deck）；(3) 本程式安裝的，同時裝了 MAKO Decky 外掛；(4) 找一份不是這些方式安裝的 MAKO。
- **通過的樣子：** 情況 1、2、4：元件頁與「補幀」槽位說明「只使用、不更動」，沒有安裝或解除安裝的按鈕可以覆蓋它。情況 3：顯示「兩份安裝」的衝突警告，且本程式不碰另一份。四種情況下已有的 MAKO 都還能正常使用。MAKO 自己的雙安裝（標準安裝與 Decky 的路徑不同、但寫同一份公開 manifest）實際上如何載入，在這一項一併觀察（`docs/upstream/mako.md` 第 12 節第 3 點）。
- **失敗時回報：** 活動紀錄、`state.json`、`ls ~/.local/share/vulkan/implicit_layer.d/ ~/homebrew/plugins/`、`pacman -Qi mako-renderer-bin`（若有）。

## B　初始設定檔與設定檔中繼資料

### B1　初始 `conf.toml`【桌面】【Deck】

- **做什麼：** 在沒有 `~/.config/mako-render/conf.toml` 的乾淨狀態安裝 MAKO Renderer（MAKO 的獨立安裝程式不會建立它）。完成後看「元件與更新」頁 MAKO 的「設定」一行，再用 MAKO 自己的介面（`mako-ui`）打開設定。再做一次：先放一個自己編輯過的 `conf.toml`，確認程式不動它。
- **通過的樣子：** 程式依 MAKO Decky 的格式建立 `conf.toml`（含預設設定檔 `mako`），並用 `mako-cli validate` 驗證通過；頁面顯示「已就緒（找到預設設定檔）」。`mako-ui` 打得開、沒有抱怨。驗證失敗時不留下檔案。已存在的 `conf.toml` 完全不被改動（比對 sha256）。
- **失敗時回報：** `conf.toml`（若有）、`mako-cli validate` 的輸出、活動紀錄、`~/fgsa.log`。

### B2　非 Steam 遊戲的 `fgsa_game_key` 會不會被 MAKO 洗掉【桌面】【Deck】

- **做什麼：** 替一款 Heroic 或 Lutris 遊戲開啟 MAKO，確認 `~/.config/mako-render/profile-metadata.json` 裡出現它的 `fgsa_game_key` 欄位。然後用 MAKO 自己的介面（`mako-ui`）改這款遊戲的任何一個設定並儲存；在 Deck 上則用 MAKO Decky 外掛改一次。再回到本程式重新掃描。
- **通過的樣子：** `fgsa_game_key` 還在，遊戲仍然顯示為「已設定」，沒有被當成沒有設定檔。如果 MAKO 把未知欄位丟掉了：這是遺留風險成真，程式要不要改用別的辦法記住對應關係，由你決定，先回報。
- **失敗時回報：** MAKO 改設定前後的 `profile-metadata.json` 與 `conf.toml`（兩份都留）、活動紀錄。

### B3　偵測到 Lossless Scaling 之後的 DLL 路徑【桌面】

- **做什麼：** 在 Steam 安裝 Lossless Scaling。原本已經用「初始 `conf.toml`」建立 MAKO 設定檔的話，到「設定 > Lossless Scaling」按「在 MAKO 中設定」，再把某款遊戲的補幀模型換成「LSFG 品質」。
- **通過的樣子：** MAKO 的 `conf.toml` 寫入 Lossless Scaling 的 DLL 路徑，遊戲啟動後 MAKO 實際使用 LSFG 模型（卡片的實際狀態顯示 LSFG）。（初始設定檔不含這個路徑，所以必須由這個按鈕補上。）
- **失敗時回報：** `conf.toml`、遊戲的活動紀錄與實際狀態文字、診斷報告。

## C　MAKO 核心流程（實機遊戲）

### C1　開啟、顯示實際狀態、關閉【桌面】【Deck】

- **做什麼：** 在一款 Steam 遊戲開啟 MAKO，啟動遊戲，在遊戲中觀察卡片；關閉 MAKO 後比對啟動選項；最後在詳細資訊用「移除這款遊戲的所有設定」。
- **通過的樣子：** 啟動選項只多了 `mako-launch` 那一段，你原本的內容不變；遊戲中卡片顯示 MAKO 的實際狀態（固定倍數或自適應、目標 FPS），遊戲畫面確實補幀；關閉後啟動選項與原本逐字相同（若原本沒有 `LaunchOptions`，檔案內容等價）；`conf.toml` 仍通過 `mako-cli validate`。
- **失敗時回報：** `localconfig.vdf` 前後差異（`diff`）、`conf.toml`、活動紀錄、卡片的實際狀態截圖。

## D　MAKO Remote Play 樣板

### D1　啟用、串流、移除【桌面】

- **做什麼：** Steam 用原生版（不是 Flatpak、不是系統套件）。在「工具 > Steam Remote Play」按「啟用 Remote Play」，用另一台裝置以 Steam Remote Play 串流一款遊戲，之後按「移除」。另外在 Steam 更新並換掉串流用戶端之後再按一次「移除」。
- **通過的樣子：** 啟用後串流客戶端被換成 MAKO 的包裝程式，串流中的遊戲載入 MAKO（卡片顯示實際狀態）；移除後 Steam 自己的用戶端放回來；Steam 先自己換掉用戶端的情況，顯示「Steam 已經換掉用戶端」並清掉本程式的檔案。本程式的樣板只和 DMFG 帶的版本核對過，這一項要確認它和真實的 MAKO 與 Steam 相容。
- **失敗時回報：** 啟用前後 Steam 資料夾的 `find` 清單（串流用戶端所在處）、活動紀錄、診斷報告、Steam 的串流記錄。

## E　著色器參數

### E1　參數鍵名【桌面】

- **做什麼：** 在一款啟用 MAKO 的遊戲，於 MAKO 設定分頁打開著色器，勾選至少五個效果（含 Vibrance、Clarity、Levels、Colourfulness、Technicolor 2 與 FakeHDR），調整各自的參數，套用，啟動遊戲。再用 MAKO 自己的介面打開同一個設定檔。
- **通過的樣子：** 遊戲內的畫面確實出現效果，參數改動有對應的變化；MAKO 自己的介面顯示同樣的效果與參數值；程式寫入的參數鍵名（例如 `makoVibrance` 這類效果別名）被 vkBasalt 接受。著色器清單是寫在這款遊戲設定檔的 vkBasalt `.conf`（不在 `conf.toml`）。
- **失敗時回報：** 該遊戲設定檔的 vkBasalt `.conf`、`conf.toml`、`mako-cli validate` 輸出、活動紀錄、遊戲畫面前後截圖。

### E2　去色帶效果【桌面】

- **做什麼：** 只勾選「去色帶」並套用，啟動遊戲。
- **通過的樣子：** 遊戲啟動、沒有錯誤，效果確實運作（`docs/upstream/mako.md` 推測它是 vkBasalt 內建的 `deband`，檔案不在 MAKO 的著色器資料夾裡）。
- **失敗時回報：** vkBasalt 的 `.conf`、遊戲啟動記錄、活動紀錄。

## F　HelixSR 透過真實 bridge 安裝

背景：自動化測試用的是假的 bridge（它的 remove 什麼都不做，還原靠本程式自己的紀錄）。HelixSR 2.0 以上的服務流程與完整的「下載並建置」，都沒有對真實的 HelixSR 跑過。

### F1　安裝、更新、移除 HelixSR Scaler【桌面】

- **做什麼：** 用 F2 建好 HelixSR 3.4.1（或先用 3.3.0）。在一款 Direct3D 12 遊戲先做遊戲資料夾快照，選「HelixSR Scaler」安裝，啟動遊戲，在遊戲中選 DLSS；之後切換到 FSR 方式、再切回，最後移除。
- **通過的樣子：** 每次切換的計畫列與實際結果一致；遊戲內卡片顯示「HelixSR Scaler 已載入」；真實 bridge 的 `remove` 動作之後，遊戲資料夾與快照逐位元組相同（`diff` 無差異）；失敗時整個變更被還原。
- **失敗時回報：** 前後的 `after.sha256`、HelixSR 資料夾裡 bridge 的輸出（活動紀錄）、遊戲資料夾的 `HelixSR/` 內容（`ls -lR`）、`helixsr.log`、`~/fgsa.log`。

### F2　完整的「下載並建置 HelixSR」【桌面】【Deck】

- **做什麼：** 按「下載並建置 HelixSR」，先不勾選用項目；在第三方檔案的確認對話框同意。完成後再試一次：勾選 Preset K（要 3.2.1 以上的版本）與 Vulkan 核心（3.3 以上）。Deck 上則從 Decky 外掛的「更新」頁啟動一次。
- **通過的樣子：** 步驟依序顯示；第三方檔案的清單與實際下載的相符；建置完成後元件頁顯示「已建置」與各部分（網路、HLX FSR 4、補幀、Preset K、Vulkan 核心）；系統的 Python 無法解開 NVIDIA 套件時會取得可攜式 Python；著色器編譯器透過 Proton 或 Wine 執行；拒絕第三方下載時什麼都不建置、發布檔仍保留。
- **失敗時回報：** 活動紀錄（HelixSR 自己的輸出是英文原文）、`~/.local/share/fg-scaler-assistant/helixsr/` 與 `helixsr-tools/` 的目錄清單、`~/fgsa.log`。

### F3　HelixSR 自己的 setup 或 App 安裝的遊戲【桌面】

- **做什麼：** 用 HelixSR 自己的 `helixsr-setup.sh` 或 HelixSR Desktop 替一款遊戲安裝 HelixSR，再回到本程式重新掃描，並嘗試「更新」、「移除」。反過來：用本程式安裝，再用 HelixSR 自己的工具移除。
- **通過的樣子：** 本程式把這類安裝視為原生可管理（不是「由其他工具安裝」），可以更新與移除；HelixSR 自己的工具也認得本程式的安裝並能移除。HelixSR 的 setup 把遊戲 `ScalerAssistant` 資料夾中的 FSR DLL 換成 HelixSR 時，卡片顯示「需要修復」，修復後恢復。
- **失敗時回報：** 遊戲資料夾前後快照、`HelixSR/` 裡的紀錄檔（`helixsr-install.json` 或 `HelixSR-Scaler.files`）、活動紀錄。

### F4　HelixSR 3.4.1 本身與 3.4 的設定【桌面】

- **做什麼：** 安裝 3.4.1 的 HelixSR Scaler；到詳細資訊分頁看 HelixSR 設定表單，改變 DeepReuse、網路解析度、Wave 大小與銳利化各一項，套用，啟動遊戲。
- **通過的樣子：** 表單只顯示 3.4.1 讀得懂的設定；改的值寫進 `helixsr.ini`，其他行與註解不變；遊戲中效果與設定相符；「未驗證」標籤只出現在 3.4 才有的設定。（3.4 新設定的最低版本，是依 README 推定的，要確認 3.4.1 的範本確實有這些鍵。）
- **失敗時回報：** 前後的 `helixsr.ini`、`helixsr.log`、HelixSR 資料夾裡的範本 `helixsr.ini`。

## G　HelixSR 3.4 補幀

背景：這項功能的所有細節都從發布檔讀出來，從來沒有實際執行過。程式選擇直接寫 `OptiScaler.ini`（不呼叫 bridge 的 `scaler-fg`）。需要在有 DLSS 補幀的 Direct3D 12 遊戲測，並先裝好 HelixSR Scaler 3.4.1。

### G1　提供者名稱與開關【桌面】

- **做什麼：** 打開「使用 HelixSR 補幀」，在遊戲中開啟 DLSS 補幀，看畫面與 `OptiScaler.ini`。再從遊戲裡的 HelixSR Scaler 選單（Insert 鍵）把補幀關掉，回到本程式看開關狀態。
- **通過的樣子：** 程式寫入 `[FrameGen] FGInput = nvngxfg` 與 `FGNvngxReplacement = HelixSR-FG`，遊戲中確實出現 HelixSR 的補幀；選單關閉後，`FGInput` 與 `FGNvngxReplacement` 都變成 `auto`，本程式讀出「關」。提供者名稱在發布檔裡有 `HelixFG`、`HelixSR`、`HelixSR-FG` 三種寫法，確認 `HelixSR-FG` 在真實環境確實能啟用；它依賴遊戲資料夾裡的 `OptiScaler/custom/HelixSR-FG/dlssg/nvngx_dlssg.dll`。
- **失敗時回報：** 開關前後的 `OptiScaler.ini`、`OptiScaler.log`、`helixsr.log`、遊戲資料夾的 `OptiScaler/custom/` 清單。

### G2　倍數的編碼方式【桌面】

- **做什麼：** 依序設定倍數 2×、3×、4×、5×、6× 與「自動」，每次啟動遊戲，在遊戲內或用 FPS 顯示確認實際倍數。
- **通過的樣子：** 程式寫入 `[DLSSG] OverrideInterpolationCount = 倍數 - 1`（1 到 5），實際補幀倍數與選的一致；「自動」沿用遊戲自己的設定。需要確認：覆寫值的編碼是不是和 `InterpolationCount` 一樣、`0` 是否代表關閉、覆寫值是否被「最多生成畫格數」限制。
- **失敗時回報：** 每個倍數的 `OptiScaler.ini` `[DLSSG]` 區段、實測的幀率與倍數、`OptiScaler.log`。

### G3　動態倍數與其他補幀設定【桌面】

- **做什麼：** 打開「動態倍數」並設定目標 FPS（試 60、120，再試 10 與 600，以及「自動」）、「最多生成畫格數」、「場景切換偵測」、「延遲節奏調整」、「選單中暫停」。
- **通過的樣子：** 寫進 `[DLSSG]` 的鍵名（`OverrideForceDMFG`、`FramerateTargetDMFG`、`MaxGeneratedFrames`）被 HelixSR 接受，行為符合：動態倍數依目標 FPS 調整，「自動」跟隨螢幕更新率；10 到 600 的範圍確實被接受；`SceneChange`、`LatencyPacing`、`PauseFGInMenu` 有作用。要確認 `OverrideForceDMFG` 與 `ForceDMFG` 哪一個才對這個提供者生效，以及 QuickFlow 是否還影響 3.4 的補幀。這些設定在程式裡都標示「未驗證」。
- **失敗時回報：** `OptiScaler.ini` 與 `OptiScaler/custom/HelixSR-FG/dlssg/helixsr.ini`、`OptiScaler.log`、各設定值對應的實測行為。

### G4　與 MAKO 同時開啟的警告【桌面】

- **做什麼：** 在同一款遊戲開 MAKO 補幀，再開 HelixSR 補幀。
- **通過的樣子：** 程式允許，顯示「兩種補幀同時開啟」的警告而不是擋下；關閉 MAKO 的「啟用補幀」之後警告消失。
- **失敗時回報：** 活動紀錄、截圖。

## H　AMD FSR 4.1.2 Lite

背景：Lite 要從約 1.7 GB 的 AMD 驅動程式安裝檔抽出 DLL，這個流程從來沒有用真的安裝檔試過；AMD 沒有公布雜湊值。

### H1　下載與授權流程【桌面】

- **做什麼：** 在 AMD 顯示卡（最好是內建 RDNA 2）選「FSR 4.1 AMD Lite」。先在同意 AMD 授權的對話框按取消一次，再同意。
- **通過的樣子：** 授權必須先同意才能下載；下載使用 AMD 要求的 Referer 與 User-Agent，能從 `drivers.amd.com` 下載成功；沒有雜湊可核對時，顯示「要保留一個無法驗證的檔案嗎」，預設是「捨棄」。
- **失敗時回報：** `~/fgsa.log`（含 HTTP 狀態）、活動紀錄、下載到一半的檔案大小。

### H2　從驅動程式安裝檔抽出 DLL【桌面】

- **做什麼：** 下載完成後看抽出的 `amdxcffx64.dll`。
- **通過的樣子：** 7-Zip 能解開安裝檔，抽出的檔案大小與 SHA-256 與文件記錄的一致（`docs/upstream/scaler-variants.md` 第 2 節），並有「核對失敗時整批作廢、不安裝」的行為。如果 AMD 重新發布了安裝檔，核對會失敗（fail closed），要重新取得位移值。
- **失敗時回報：** 元件庫目錄（`~/.local/share/fg-scaler-assistant/components/`）清單、抽出檔案的 `sha256sum`、`~/fgsa.log`。

### H3　安裝到遊戲與 `LoadAsiPlugins`【桌面】

- **做什麼：** 在 Direct3D 12 遊戲安裝 AMD Lite，啟動遊戲，在遊戲中選 DLSS、FSR 或 XeSS。
- **通過的樣子：** 遊戲中載入 FSR 4.1.2 Lite；OptiPatcher 被載入。`OptiScaler.ini` 的 `LoadAsiPlugins` 所在的區段，程式寫的是 `[Plugins]`，要確認這個區段名稱對真實的 OptiScaler nightly 是對的。移除後遊戲資料夾與快照逐位元組相同。
- **失敗時回報：** `OptiScaler.ini`、`OptiScaler.log`、前後快照、`plugins/` 目錄清單。

### H4　nightly 與 OptiScaler 0.9.5 的搭配【桌面】

- **做什麼：** 在同一台機器上，用目前釘選的 OptiScaler nightly（`nightly-20261108`）測 H3；如果上游已經移除了這個版本（約三個月後），觀察程式的反應。再試試較新的 OptiScaler 0.9.5 是否還需要 nightly 與 pre10 注入器。
- **通過的樣子：** 釘選的版本可下載、可使用；版本消失時程式回報「下載失敗」而不是安裝錯的東西。0.9.5 的相容性有結論：這個結論決定 manifest 要不要升級。
- **失敗時回報：** 下載的記錄、使用的 OptiScaler 檔案版本、`OptiScaler.log`。

## I　Valve 的 Steam Deck 版

### I1　安裝與三個檔案【Deck】【桌面（RDNA 2）】

- **做什麼：** 在 Steam Deck 的桌面模式，對一款 Direct3D 12 遊戲選「FSR 4.1 Steam Deck 版」。
- **通過的樣子：** `amdxcffx64.dll`、`amdxc64.dll` 與 pre10 注入器三個檔案放在同一個資料夾，`OptiScaler.ini` 設定 `Fsr4ForceModel=2`；遊戲中載入並有升頻效果；移除後遊戲資料夾與快照逐位元組相同。`Dx12Upscaler` 的拼法（`fsr31` 或 `ffx`）要看真實的 `OptiScaler.ini` 註解，確認程式選對。
- **失敗時回報：** `OptiScaler.ini`、`OptiScaler.log`、遊戲資料夾 `ScalerAssistant/` 與 exe 資料夾的清單。

### I2　RDNA 2 內建顯示晶片上的「推薦」標示【Deck】

- **做什麼：** 在 Steam Deck 看升頻清單。
- **通過的樣子：** 清單只有一個項目標示「推薦」。這台機器可能有不只一個適用的選項（Lite Lossy、Steam Deck 版、AMD Lite），哪一個該標推薦，由你決定。
- **失敗時回報：** 清單截圖。

## J　OptiScaler + HelixSR

### J1　安裝與檔案位置【桌面】

- **做什麼：** 先準備好 HelixSR 1.9.3 與一個設定好的 HelixSR 1.x，對一款 Direct3D 12 遊戲選「OptiScaler + HelixSR」。
- **通過的樣子：** HelixSR 的檔案放在 `<exe>/ScalerAssistant/HelixSR-OptiScaler/`（所以不會被 DMFG 當成它的安裝），遊戲中載入；`Dx12Upscaler` 的拼法正確；移除後與快照逐位元組相同。
- **失敗時回報：** `OptiScaler.ini`、`OptiScaler.log`、`ScalerAssistant/` 的清單、前後快照。

## K　ANR FG 的真實安裝程式

背景：ANR FG 是閉源測試版，本程式只透過它自己的 `install.sh` 與 `uninstall.sh` 使用它；它的內容與行為都是第二手資料。需要一款有 DLSS 補幀的 Direct3D 12 遊戲。

### K1　下載、安裝與 `WINEDLLOVERRIDES`【桌面】

- **做什麼：** 在「元件與更新」頁下載 ANR FG，同意實驗性的確認，對測試遊戲安裝，啟動遊戲，開啟 DLSS 補幀。
- **通過的樣子：** 啟動選項只多了 `WINEDLLOVERRIDES="dxgi=n,b"` 一項；`OptiScaler/nr_fg_install.json` 存在；遊戲中補幀運作。程式在安裝前後做檔案清點比對，差異只會回報、不會自動修。
- **失敗時回報：** 遊戲資料夾前後快照、`OptiScaler/nr_fg_install.json`、`nr_fg.ini`、活動紀錄中的清點差異。

### K2　移除與備份配置【桌面】

- **做什麼：** 從卡片移除 ANR FG。
- **通過的樣子：** 透過 Apex 自己的 `uninstall.sh` 移除；遊戲資料夾與快照逐位元組相同；本程式把 `WINEDLLOVERRIDES` 那一項拿掉。ANR FG 備份檔的名稱與位置（文件中未知）記錄下來。如果發布檔被刪除而無法解除安裝，程式拒絕並說明。
- **失敗時回報：** 前後快照差異、Apex `uninstall.sh` 的輸出、`<runtime>/anrfg/package/` 的目錄清單。

### K3　模型大小與其他細節【桌面】

- **做什麼：** 在卡片改「ANR FG 模型大小」（自動、小、大），並測 Vulkan 遊戲與 MAKO 同開。
- **通過的樣子：** 模型大小寫進 `nr_fg.ini` 且遊戲中有差異；DX12 以外的遊戲，選項是否反灰與實際相符（上游說法不一）；MAKO 與 ANR FG 同時開啟時顯示警告並可運作。
- **失敗時回報：** `nr_fg.ini`、活動紀錄、遊戲畫面。

## L　Steam 啟動選項的寫入方式

### L1　Steam 未執行：直接寫檔（遊戲與捷徑）【桌面】

- **做什麼：** 關閉 Steam，替一款一般遊戲與一個非 Steam 捷徑設定升頻與 MAKO，再開啟 Steam 檢查。
- **通過的樣子：** `localconfig.vdf` 與 `shortcuts.vdf` 先被備份（`.fgsa.bak`），只改動需要的位元組；開啟 Steam 後啟動選項正確。對原本沒有 `LaunchOptions` 的遊戲，加入再移除之後檔案內容等價。
- **失敗時回報：** 前後的 `localconfig.vdf` 與 `shortcuts.vdf`、`.fgsa.bak`。

### L2　Steam 執行中：即時寫入一般遊戲【桌面】【Deck】

- **做什麼：** Steam 開著（桌面上先裝 Decky Loader 讓它開放本機除錯連接埠），替一款遊戲設定升頻。
- **通過的樣子：** 不必關閉 Steam，頂列顯示 Steam「即時寫入」，遊戲的啟動選項立刻更新並讀回一致。
- **失敗時回報：** `~/fgsa.log`、Steam 的啟動選項畫面截圖、活動紀錄。

### L3　Steam 執行中：即時寫入非 Steam 捷徑【桌面】【Deck】

- **做什麼：** 對一個非 Steam 捷徑做 L2。程式使用 `SteamClient.Apps.SetShortcutLaunchOptions` 寫入，並以讀回 `strShortcutLaunchOptions` 確認；這個呼叫名稱取自 DMFG 與 Heroic 的原始碼，從未對真實的 Steam 用戶端驗證過。
- **通過的樣子：** 寫入成功且讀回與寫入相同；Steam 重新啟動後啟動選項仍在。
- **失敗時回報：** `~/fgsa.log`、`shortcuts.vdf`、Steam 版本。

### L4　Steam 執行中而且無法連線：關閉 Steam 流程【桌面】

- **做什麼：** 在沒有 Decky Loader 的桌面機器，Steam 開著，設定一款遊戲。分別試「關閉 Steam 並套用」與「我自己關閉 Steam」。
- **通過的樣子：** 對話框列出所有待寫入項目；程式關閉 Steam（最多等 90 秒）、寫入、重新開啟 Steam；自己關閉時偵測到後自動繼續；整個過程發生在動到任何遊戲檔案之前。
- **失敗時回報：** `~/fgsa.log`、活動紀錄、`localconfig.vdf` 前後差異。

### L5　遊戲模式：Steam 不能關閉【Deck】

- **做什麼：** 在遊戲模式用 Decky 外掛，替一款遊戲與一個捷徑設定升頻；再做一個需要關閉 Steam 才能寫入的情況（例如讓即時寫入失敗）。
- **通過的樣子：** 一律走即時寫入；需要關閉 Steam 的變更會顯示「請用桌面版」而且什麼都不改。
- **失敗時回報：** Decky 記錄、活動紀錄、截圖。

## M　Heroic 與 Lutris

### M1　Heroic（原生版）寫入【桌面】

- **做什麼：** 對 Epic、GOG 各一款 Heroic 遊戲開啟 MAKO，並安裝升頻（要加 `WINEDLLOVERRIDES` 的檔名）。先在 Heroic 全域設定放一個包裝指令與一個環境變數。關閉 Heroic 再操作；另外試著在 Heroic 開著時操作。
- **通過的樣子：** `~/.config/heroic/GamesConfig/<遊戲>.json` 只有 `wrapperOptions` 與 `enviromentOptions` 兩個陣列被改動，其餘欄位與縮排不變；全域的包裝與環境變數被帶入、沒有遺失；移除後檔案與備份相同；Heroic 開著時程式要求你先關閉（包括系統匣）而且不代為關閉；Heroic 啟動遊戲時確實帶有 MAKO 包裝與 DLL 覆寫。Heroic 的假資料來自它的 TypeScript 型別、不是實機樣本，這裡要確認遊戲清單、安裝路徑與設定檔都和真實的一致。
- **失敗時回報：** 前後的 `GamesConfig/<遊戲>.json`、`~/.config/heroic/` 內相關的 `installed.json` 與 library 檔（去除個人資料後）、活動紀錄。

### M2　Heroic（Flatpak 版）【桌面】

- **做什麼：** 安裝 Flatpak 版 Heroic，重複 M1 的一個遊戲。
- **通過的樣子：** 程式從 `~/.var/app/com.heroicgameslauncher.hgl/config/heroic` 找到遊戲並正確寫入。
- **失敗時回報：** 同 M1，路徑改為 Flatpak 的。

### M3　Proton 前綴與「執行中」的判斷【桌面】

- **做什麼：** 對 Heroic 的 Proton 遊戲看詳細資訊的資料夾與 Wine 前綴，啟動遊戲，觀察卡片是否顯示「執行中」與實際狀態。
- **通過的樣子：** 實際的前綴是 `<winePrefix>/pfx`；非 Steam 遊戲（Heroic、Lutris）被偵測為執行中（依遊戲安裝資料夾與前綴比對程序）；升頻載入偵測在這些啟動器也有效。
- **失敗時回報：** 詳細資訊分頁截圖、`ps` 的遊戲程序清單、活動紀錄。

### M4　Lutris【桌面】

- **做什麼：** 對一款 Lutris 遊戲開啟 MAKO 並安裝升頻；關閉 Lutris 再操作。
- **通過的樣子：** 遊戲的 `.yml` 只有 `system.prefix_command` 與 `system.env` 被改動；從 `runners/<runner>.yml` 與 `system.yml` 繼承來的值被帶入、沒有遺失；Lutris 啟動遊戲時帶有包裝與覆寫；移除後值回到繼承狀態。Lutris 只有單元測試，沒有實機驗證過；檔案裡的註解在第一次寫入後消失，確認備份存在。
- **失敗時回報：** 前後的 `~/.config/lutris/games/<遊戲>.yml`、備份檔、`runners/*.yml`、活動紀錄。

### M5　合併的遊戲與寫入處【桌面】

- **做什麼：** 把一款 Heroic 遊戲用 Heroic 的「加到 Steam」加成捷徑，重新掃描。
- **通過的樣子：** 只有一張卡片，兩個徽章，寫入處是遊戲實際使用的入口；在詳細資訊改成另一個入口後，程式加的內容跟著搬過去；「啟動」透過寫入處的啟動器開啟。
- **失敗時回報：** 兩個入口的啟動設定前後內容、`state.json`、詳細資訊截圖。

## N　遊戲啟動提示

背景：提示視窗本身（建立、位置、置頂、點穿）、多螢幕，沒有在真實桌面上驗證過。

### N1　X11 工作階段【桌面】

- **做什麼：** 在 X11 工作階段，用程式的「顯示測試提示」，再啟動一款遊戲（全螢幕與視窗各試一次）。
- **通過的樣子：** 右下角出現寬約 340 px 的卡片，停留約 10 秒淡出；每次啟動只出現一次；不搶鍵盤與滑鼠焦點，可以點穿；蓋得過全螢幕的 Proton 遊戲。
- **失敗時回報：** 截圖、`FGSA_LOG=info` 的輸出（有 `overlay support` 那一行）、桌面環境與版本。

### N2　Wayland 工作階段（透過 XWayland）【桌面】

- **做什麼：** 在 Wayland 工作階段（KDE Plasma 或 GNOME）啟動程式與遊戲；再用 `FGSA_NATIVE_WAYLAND=1` 啟動一次。
- **通過的樣子：** 預設情況程式自動以 XWayland 重新啟動，提示能定位、置頂、點穿；分數縮放下主視窗可能稍微模糊（已知）；設定 `FGSA_NATIVE_WAYLAND=1` 後提示停用，並在設定頁說明原因。
- **失敗時回報：** 截圖、`FGSA_LOG=info` 輸出、`echo $XDG_SESSION_TYPE`、縮放比例。

### N3　多螢幕與 90 秒警告【桌面】

- **做什麼：** 接兩個螢幕，遊戲在副螢幕；另外故意讓 MAKO 沒載入（例如移除遊戲啟動選項裡的 `mako-launch`）。
- **通過的樣子：** 提示出現在遊戲所在的螢幕（或至少是一個合理的位置，並記下行為）；啟動 90 秒後仍未載入時顯示紅框警告「啟動 90 秒後仍未載入」。
- **失敗時回報：** 截圖、螢幕排列（`xrandr` 或 `kscreen-doctor` 輸出）。

### N4　遊戲模式（Gamescope）【Deck】

- **做什麼：** 在遊戲模式啟動一款遊戲。
- **通過的樣子：** 沒有桌面提示；Decky 外掛顯示通知（見 P4）；桌面版在這種工作階段的設定頁說明「提示無法放在遊戲上方」，內容寫進活動紀錄。
- **失敗時回報：** 截圖、活動紀錄。

## O　視窗狀態、單一實例、封面圖

### O1　視窗狀態與單一實例【桌面】

- **做什麼：** 調整視窗大小與位置並最大化，關閉再開啟；程式開著時再次啟動它（從選單與從終端機各一次）。
- **通過的樣子：** 視窗大小、位置、最大化狀態被還原（不含提示視窗）；第二次啟動不會開第二個視窗，而是把原視窗帶到前景。
- **失敗時回報：** `~/.local/share/` 或 `~/.config/` 下視窗狀態的檔案、`FGSA_LOG=info` 輸出。

### O2　封面圖【桌面】

- **做什麼：** 看 Steam 遊戲、非 Steam 捷徑、Heroic、Lutris 的卡片封面。
- **通過的樣子：** Steam 遊戲顯示 Steam 封面（透過程式的 asset 協定載入）；沒有封面的（Heroic 只快取遠端網址）顯示以遊戲名稱雜湊出的漸層加名稱。
- **失敗時回報：** 截圖、`FGSA_LOG=debug` 輸出中的 asset 錯誤、Tauri 的 `scope` 設定相關訊息。

## P　Decky 外掛

背景：外掛從沒有在真實的 Decky Loader 與 Steam 遊戲模式執行過；只在測試用的假環境與真的 `fgsa-backend` 上跑過。

### P1　安裝與載入【Deck】

- **做什麼：** 用 `packaging/decky/build.sh` 建出 ZIP，在 Decky 設定的開發者選項用「Install plugin from ZIP」安裝（再試一次解壓縮到 `~/homebrew/plugins/`）。
- **通過的樣子：** 外掛出現在快速存取選單，開啟不當機，四個分頁（遊戲、MAKO、更新、設定）都能顯示；後端連得上（設定頁顯示「後端 版本」）。
- **失敗時回報：** `~/homebrew/logs/FG-Scaler-Assistant/`、`journalctl -u plugin_loader`、`~/homebrew/plugins/FG-Scaler-Assistant/` 的目錄清單。

### P2　程式用到的 Steam 與 Decky 介面名稱【Deck】

這些名稱都是取自參考外掛，只在型別定義裡看過，沒有在真實環境呼叫過。逐項確認它們存在而且行為如預期（可在 Decky 的開發者工具或外掛的記錄看到呼叫結果）：

| 介面 | 用在哪裡 | 通過的樣子 |
|---|---|---|
| `Router.MainRunningApp` | 判斷執行中的遊戲 | 遊戲執行時外掛的「遊戲」頁顯示它（來源「執行中」） |
| `Router.WindowStore.GamepadUIMainWindowInstance.m_history.location.pathname`（`/library/app/<id>`） | 遊戲庫開著哪一款遊戲的頁面 | 沒有遊戲執行、開著某款遊戲的庫頁面時，外掛切到它（來源「遊戲庫頁面」） |
| `SteamClient.GameSessions.RegisterForAppLifetimeNotifications` | 遊戲啟動與結束 | 啟動遊戲時外掛收到通知並開始顯示通知 |
| `SteamClient.Settings.GetCurrentLanguage` | 語言跟隨 Steam | Steam 語言為繁體中文時外掛顯示繁體中文，其他語言顯示英文 |
| `ConfirmModal`、`showModal` | 確認對話框 | 對話框能開啟、手把能操作、按取消或 B 關閉並回傳結果 |
| `openFilePicker` | 設定頁選 HelixSR 資料夾 | 檔案選擇器開啟、選到的資料夾被使用 |
| `toaster.toast` | 遊戲啟動通知 | 見 P4 |
| `SliderField`、`Focusable` 的 `onButtonDown` | MAKO 滑桿、L1 與 R1 換頁 | 見 P5 |

- **失敗時回報：** 失敗的介面名稱、Decky Loader 與 Steam 用戶端版本、外掛記錄、前端主控台錯誤（Decky 的 CEF 偵錯畫面）。

### P3　目前遊戲的決定【Deck】

- **做什麼：** (1) 啟動一款遊戲，打開外掛；(2) 結束遊戲，在遊戲庫打開另一款遊戲的頁面，再打開外掛；(3) 手動選一款遊戲，再回到目前遊戲。
- **通過的樣子：** 依序是「執行中」、「遊戲庫頁面」、「手動選擇」；非 Steam 捷徑的遊戲 ID（32 位元的 app id）也被正確辨識。
- **失敗時回報：** 外掛記錄、截圖。

### P4　遊戲啟動通知（toast）【Deck】

- **做什麼：** 開啟「遊戲啟動時通知」，啟動一款已設定的遊戲；再關閉並重做；再故意讓 MAKO 沒載入。
- **通過的樣子：** Steam 通知出現，文字像「補幀 MAKO FG ×3 · 升頻 FSR 4.1 Lite Lossy，都已載入」；沒載入時說明哪一項沒載入；關閉後不出現。
- **失敗時回報：** 截圖、外掛記錄。

### P5　手把操作、L1 與 R1【Deck】

- **做什麼：** 只用手把操作：切換分頁、開關、下拉選單、MAKO 滑桿、對話框；按 L1 與 R1。
- **通過的樣子：** 焦點順序合理（分頁列 → 遊戲 → 主要按鈕 → 補幀區 → 升頻區），每列夠大；L1 與 R1 能換頁（只在 Steam 把按鈕傳給外掛時）；滑桿能用左右鍵調整；B 返回。不能用的情況，記下實際行為。
- **失敗時回報：** 螢幕錄影或描述，以及 Steam 用戶端版本。

### P6　以 root 還是使用者身分執行【Deck】

- **做什麼：** 在 Decky 以預設方式載入外掛（可能以 root 執行 Python），開啟外掛並替一款遊戲設定升頻；看寫出的檔案的擁有者。
- **通過的樣子：** 後端以 deck 使用者身分執行（`ps -o user,cmd -C fgsa-backend`），寫入的檔案（`~/.config/fg-scaler-assistant/`、遊戲資料夾裡的檔案）擁有者是 deck，不是 root；`HOME`、`XDG_*` 指向 deck 使用者。
- **失敗時回報：** `ps` 輸出、`ls -l` 擁有者、外掛記錄。

### P7　長時間任務與桌面版共用狀態【Deck】

- **做什麼：** 在外掛啟動「下載並建置 HelixSR」，關閉面板，過幾分鐘再打開；之後在桌面模式開啟桌面版。
- **通過的樣子：** 任務在面板關閉後繼續，重新打開時顯示進度；桌面版看到同樣的元件、設定與啟動選項紀錄（共用 `state.json` 與下載檔）。
- **失敗時回報：** 外掛記錄、`state.json`、元件庫目錄清單。

## Q　舊工具與其他工具的互通

### Q1　匯入真實的舊狀態檔【桌面】

- **做什麼：** 在一台裝過 MAKO 助手 1.3.0 與 Scaler 助手 1.0.8（或 HelixSR 助手的舊檔）並設定過遊戲的機器，第一次啟動本程式。
- **通過的樣子：** 設定頁顯示匯入了哪些項目與略過哪些（語言、主題、啟動提示、HelixSR 資料夾、FSR 4.1 版本、各遊戲的 MAKO 設定、OptiScaler 檔名、啟動選項紀錄、已接受的警告）；兩個舊的 `state.json` 沒有被改動（比對 sha256）；舊的下載資料夾被找到並使用。兩者的語言或主題不同時，較新的檔案勝出。
- **失敗時回報：** 兩個舊的 `state.json`（去除個人資料）、新的 `state.json`、設定頁的匯入摘要截圖。

### Q2　舊工具安裝的內容被辨識【桌面】

- **做什麼：** 用 Scaler 助手 1.0.8 替遊戲安裝 FSR 4.1，再用本程式開啟；反過來，用本程式安裝後再用舊工具移除。
- **通過的樣子：** 本程式把舊工具的安裝視為原生可管理，能更新、修復、移除；舊工具能移除本程式安裝的 FSR 4.1 與 FSR 3；本程式新增的選項（Steam Deck 版、AMD Lite、OptiScaler + HelixSR）被舊的 Python 工具看成過時或 FSR 3（已知，它不會移除它們的額外檔案，所以不要交叉使用）。
- **失敗時回報：** 遊戲資料夾前後快照、`ScalerAssistant/scaler-install.json`、活動紀錄。

### Q3　其他工具留下的安裝（接手）【Deck】【桌面】

- **做什麼：** 分別用 Decky Framegen、HelixSR Manager、MAKO Decky、DMFG 在遊戲裡裝東西，再用本程式掃描並「接手管理」。
- **通過的樣子：** 卡片顯示「由 … 安裝」；接手前的說明與實際行為一致（對方的檔案移到 `fgsa-takeover-backup/`、`OptiScaler.ini` 還原、啟動選項移除，並建議對應的選項）；無法辨識完整配置的情況只提供手動說明；沒有任何不屬於對方的檔案被動到。
- **失敗時回報：** 前後快照、對方工具留下的紀錄檔與資料夾（Decky 外掛資料夾名稱依慣例是 `~/homebrew/plugins/<名稱>`，只有 `~/homebrew/plugins/Mako/plugin.json` 有上游程式碼佐證）、活動紀錄。

### Q4　多個管理工具同時存在【Deck】

- **做什麼：** 同時裝 MAKO Decky、DMFG、Decky Framegen 與 HelixSR Manager 其中數個，再開本程式。
- **通過的樣子：** 程式偵測並警告衝突、不與它們爭奪（它們的啟動選項處理彼此不協調；DMFG 會在 Steam 更新後重新修補遊戲）。
- **失敗時回報：** 已安裝的外掛清單、警告截圖。

## R　打包

### R1　AppImage【桌面】

- **做什麼：** 在一台乾淨的（最好是較舊的）發行版建置，執行 `bash packaging/appimage/build.sh`，在你的桌面啟動；無 FUSE 的環境用 `--appimage-extract-and-run`。
- **通過的樣子：** 啟動後視窗正常，能掃描遊戲；內附的 `7zzs` 可解開 OptiScaler 的 `.7z`；在 Wayland 工作階段會以 XWayland 重新啟動；選單項目與圖示正常。`.sha256` 檔正確。
- **失敗時回報：** 終端機輸出（`FGSA_LOG=debug`）、`ldd` 缺少的函式庫、發行版與 glibc 版本。

### R2　`.bin` 安裝【桌面】

- **做什麼：** `sh FG-Scaler_Assistant-<version>-x86_64.bin --self-test`，再不加參數安裝，從選單與 `fg-scaler-assistant` 指令啟動。
- **通過的樣子：** 自我測試通過、不安裝任何東西；安裝後 `~/.local/opt/fg-scaler-assistant/`、`~/.local/bin/fg-scaler-assistant`、選單項目與圖示都在；缺少 WebKitGTK 4.1 時，會顯示該裝哪個套件。
- **失敗時回報：** 安裝程式輸出、`ls -lR ~/.local/opt/fg-scaler-assistant`、`ls ~/.local/share/applications`。

### R3　`.bin` 升級【桌面】

- **做什麼：** 先裝舊版（可用把版本號改小的自建版本），再用新版 `.bin` 原地升級。
- **通過的樣子：** 只替換本安裝程式寫入的檔案（標記為 `fgsa-installer`），你自己放在那裡的檔案不動；設定與下載檔保留。
- **失敗時回報：** 升級前後的 `find ~/.local/opt/fg-scaler-assistant` 清單、安裝程式輸出。

### R4　`.bin` 移除【桌面】

- **做什麼：** `sh ….bin --uninstall`。
- **通過的樣子：** 程式、指令、選單項目移除；`~/.config/fg-scaler-assistant`、`~/.local/share/fg-scaler-assistant`、`~/.cache/fg-scaler-assistant` 保留，並有說明。
- **失敗時回報：** 移除前後的 `find ~/.local` 差異。

### R5　Flatpak 建置【桌面】

- **做什麼：** `bash packaging/flatpak/build.sh`，`flatpak install --user` 後執行。
- **通過的樣子：** 能建出 `.flatpak`、安裝（GNOME 51 執行環境從 Flathub 取得）、啟動；`appstreamcli validate` 通過。預先建好的二進位使用建置機的 glibc：在不比執行環境新的機器建置，否則改用 `--from-source`。
- **失敗時回報：** `flatpak-builder` 輸出、`flatpak run` 的錯誤。

### R6　Flatpak 的沙盒路徑與主機指令【桌面】

- **做什麼：** 用 Flatpak 版掃描 Steam（原生與 Flatpak 版）、Heroic、Lutris，並設定遊戲；在設定頁看資料位置。
- **通過的樣子：** 能看到 `~/.local/share/Steam`、`~/.steam`、`/run/media` 與 `~/.config/heroic`、`~/.config/lutris` 等路徑；`flatpak-spawn --host` 能執行 Steam、`mako-cli`、程序掃描；本程式自己的狀態與元件庫在主機的真實路徑（`~/.config/fg-scaler-assistant`、`~/.local/share/fg-scaler-assistant`），不是 `~/.var/app/…` 底下；`HOST_XDG_CONFIG_HOME`、`HOST_XDG_DATA_HOME` 正確。遊戲資料夾在清單以外的位置時，要 `flatpak override` 才看得到。
- **失敗時回報：** `flatpak info --show-permissions io.github.mosesmoon.FGScalerAssistant`、`~/fgsa.log`、哪個路徑看不到。

### R7　Flatpak 下安裝 MAKO Renderer【桌面】

- **做什麼：** 用 Flatpak 版安裝 MAKO Renderer。
- **通過的樣子：** MAKO 的安裝程式在主機上執行，暫存資料夾在主機看得到的路徑（`~/.local/share/fg-scaler-assistant`），不是沙盒的 `/tmp`；安裝成功。
- **失敗時回報：** 活動紀錄、`~/fgsa.log`、暫存資料夾位置。

### R8　AUR 套件【Arch 系】

- **做什麼：** 發布版本後，依 `packaging/aur/README.md` 準備好 release 壓縮檔與 `.sha256`，在乾淨的 chroot（`extra-x86_64-build`）以 `makepkg` 建置，並跑 `namcap PKGBUILD` 與 `namcap` 檢查套件；再用 `makepkg -si` 安裝並啟動。
- **通過的樣子：** 建置與檢查沒有錯誤；安裝後 `/usr/lib/fg-scaler-assistant/fgsa-desktop`、`7zzs`、`/usr/bin/fg-scaler-assistant`、選單項目、授權檔都在；啟動正常。（目前 `PKGBUILD` 的 `sha256sums` 是未填的值，必須由 `update.sh` 填入；release 壓縮檔的建置流程尚未存在。）
- **失敗時回報：** `makepkg` 與 `namcap` 的輸出、`pacman -Ql fg-scaler-assistant-bin`。

### R9　Decky ZIP 的建置與內容【桌面】

- **做什麼：** `bash packaging/decky/build.sh` 兩次。
- **通過的樣子：** 兩次建出的 ZIP 雜湊相同；ZIP 的頂層資料夾是 `FG-Scaler-Assistant/`，含 `plugin.json`、`main.py`、`dist/index.js`、`bin/fgsa-backend`、`bin/7zzs`、`licenses/`；`--check` 通過。
- **失敗時回報：** 兩個 ZIP 的 `sha256sum`、`unzip -l` 的清單。

### R10　發布前的人工項目【桌面】

- **做什麼：** 依 `packaging/README.md` 的「A release still needs」逐項做：版本號在 `Cargo.toml`、`apps/desktop/package.json`、`apps/desktop/src-tauri/tauri.conf.json` 與 metainfo 的 `<release>`（附真實日期）一致；AppImage 與 `.bin` 在較舊的發行版建置；上傳檔案與 `.sha256`；metainfo 文字與截圖檢查。
- **通過的樣子：** `--check` 在各打包腳本都通過；新的 GitHub Release 建立之後，AUR 的 `update.sh` 能取得並填入雜湊。
- **失敗時回報：** `--check` 的輸出。

## S　Flatpak 應用程式（MAKO 的 Flatpak 支援）

### S1　準備與還原【桌面】

- **做什麼：** 在已安裝 MAKO Renderer 的機器，到「工具 > Flatpak 應用程式」，對一個 Flatpak 版的啟動器（例如 Heroic 或 Lutris）按「準備」，執行一款遊戲，再按「還原」。檢查清單是否列出你的 Flatpak 啟動器與模擬器。
- **通過的樣子：** 清單依你安裝的 Flatpak 列出（目前是自選的清單：Steam、Heroic、Lutris、Bottles、Dolphin、PCSX2、RPCS3、RetroArch，這份清單的取捨由你決定）；準備時下載符合 MAKO Renderer 版本的 Flatpak 檔案、安裝擴充並加入權限；遊戲中 MAKO 載入；還原只移除本程式加的權限，擴充保留。
- **失敗時回報：** `flatpak override --user --show <app-id>`、`flatpak list --runtime | grep -i mako`、活動紀錄、`~/fgsa.log`。

## T　最終端到端

### T1　完整流程【桌面】【Deck】

- **做什麼：** 依序：掃描 → 合併一個捷徑與 Heroic 的遊戲 → 開啟 MAKO 並選 FSR 4.1 Lite（或 Lite Lossy）→ 確認啟動選項 → 切換到 OptiScaler + HelixSR（或 HelixSR Scaler）→ 全部移除。每個階段前後都做 `sha256` 快照。
- **通過的樣子：** 啟動選項只多了本程式加的那些段落，移除後與一開始逐字相同；遊戲資料夾與 `OptiScaler.ini`、`localconfig.vdf` 等設定，在「全部移除」之後與最初快照逐位元組相同（唯一的例外是原本沒有 `LaunchOptions` 的 Steam 遊戲，內容等價）；Deck 上同樣的流程透過 Decky 走完。
- **失敗時回報：** 每個階段的快照與 `diff`、活動紀錄、`~/fgsa.log`。

---

## 涵蓋範圍對照

下表列出 `PLAN.md` 中每個標為未驗證、須實機確認、遺留風險或推定的項目，以及清單裡對應的項目。共 **28** 項，全部都有對應。

| # | `PLAN.md` 的項目 | 對應 |
|---|---|---|
| 1 | T33：實際執行上游 MAKO 安裝程式，須實機驗證；Flatpak 下暫存目錄須為主機路徑 | A1、A2、R7 |
| 2 | T33／T34：初始 `conf.toml` 的產生與驗證 | B1 |
| 3 | T25：非 Steam 遊戲的 `fgsa_game_key` 是否被 MAKO 保留 | B2 |
| 4 | T50：初始 `conf.toml` 不含 Lossless Scaling 的 DLL 路徑 | B3 |
| 5 | T35：著色器參數鍵名為推定值 | E1、E2 |
| 6 | T37：Remote Play 樣板只核對過 DMFG 的版本 | D1 |
| 7 | T38：AMD Lite 從驅動程式安裝檔抽出 DLL 的流程未用真檔試過 | H1、H2 |
| 8 | T38：`LoadAsiPlugins` 的 ini 區段為推定 | H3 |
| 9 | T38：Valve Deck、AMD Lite、OptiHelix 的 catalogue 標為 `verified: false`（OptiScaler 0.9.5 搭配、nightly 釘選期限、`Dx12Upscaler` 拼法） | H4、I1、J1 |
| 10 | T38：RDNA 2 內顯上有多個「推薦」，介面只標一個 | I2 |
| 11 | T38：OptiHelix 的 HelixSR 檔案位置 | J1 |
| 12 | T39：ANR FG 的真實安裝程式、`WINEDLLOVERRIDES="dxgi=n,b"`、清點比對 | K1、K2、K3 |
| 13 | T42：真實 HelixSR bridge 的行為（假 bridge 的 remove 是空操作） | F1、F3 |
| 14 | T44／T45：HelixSR 3.4 補幀的提供者名稱（三種寫法） | G1 |
| 15 | T44／T45：倍數編碼為推定 | G2 |
| 16 | T44／T45：動態倍數的鍵名與範圍、QuickFlow | G3 |
| 17 | T45：與 MAKO 同時開啟的警告 | G4 |
| 18 | T51：HelixSR 2.0 以上的服務層流程、完整的下載並建置 | F1、F2 |
| 19 | T51：AMD Lite 的下載（需要 Referer 與 User-Agent，未對真實伺服器測） | H1 |
| 20 | T51：Lutris（只有單元測試） | M4 |
| 21 | T53：Steam 捷徑即時寫入（`SetShortcutLaunchOptions`、讀回 `strShortcutLaunchOptions`） | L2、L3、L4、L5 |
| 22 | T19／T22：Heroic 的假資料來自 TypeScript 型別、Proton 前綴 `pfx`，以及非 Steam 遊戲執行中的判斷（T41） | M1、M2、M3、M5 |
| 23 | T60：提示視窗（建立、位置、點穿）、多螢幕 | N1、N2、N3、N4 |
| 24 | T60：封面圖的 asset 協定、單一實例、視窗狀態還原 | O1、O2 |
| 25 | T73：Decky 外掛從未在真實 Decky Loader 執行；各個介面名稱、手把焦點與 L1／R1、toast、以 root 還是使用者身分執行 | P1 至 P7 |
| 26 | T80／T81／T82：打包的人工煙霧測試（AppImage、`.bin`、Flatpak、AUR） | R1 至 R10 |
| 27 | T18／T29：互通的未驗證項目（Decky 外掛資料夾名稱、真實的 HelixSR 紀錄、同時存在的管理工具、雙份 MAKO 安裝）與 T36 的 Flatpak 應用程式清單 | A3、F3、Q1 至 Q4、S1 |
| 28 | 最後驗證：在 CachyOS 實機（含 Decky）跑完整流程，檔案與設定逐位元組還原 | C1、T1 |
