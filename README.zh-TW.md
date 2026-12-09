# FG-Scaler 助手

[English](README.md) · 台灣正體中文

![遊戲頁：Steam、Heroic、Lutris 的所有遊戲，各自顯示補幀與升頻的選擇](docs/screenshots/zh-TW/01-games.png)

## 這是什麼

FG-Scaler 助手（FG-Scaler Assistant）是一套 Linux 桌面應用程式，另有給 Steam 遊戲模式用的 Decky Loader 外掛，讓你替每款遊戲設定**補幀**（在真實畫格之間插入生成的畫格，畫面更流暢）與**升頻**（以較低解析度算圖，再放大成高解析度）。它會找出 Steam、Heroic、Lutris 裡的遊戲，替你安裝並更新負責實際工作的上游工具，而且在你移除時，把每個檔案都放回原本的樣子。

它把先前的兩個工具，MAKO 助手（補幀）與 Scaler 助手（升頻），整合成同一個程式、同一個視窗。

## 適合誰使用

在 Linux 上透過 Proton 或 Wine 玩 Windows 遊戲的玩家，不論用桌面電腦或 Steam Deck 這類掌機，想要更好的幀率，卻不想手動編輯 DLL、`OptiScaler.ini` 或啟動選項。你不需要知道什麼是啟動選項或 Vulkan 圖層；想看細節的人可以到每款遊戲的「詳細資訊」分頁。

## 目前狀態

**2.0.0 是以這個名稱發布的第一個版本，版本號延續它所取代的 MAKO 助手（1.x）。** 這裡介紹的功能都已實作，並以測試資料做過自動化測試，但有很大一部分還沒在真實硬體或真實的 Decky Loader 上試過：透過 MAKO 自己的安裝程式安裝 MAKO Renderer、透過真實 bridge 安裝 HelixSR、HelixSR 3.4 補幀、Valve 的 Steam Deck 版、AMD FSR 4.1.2 Lite、ANR FG、遊戲啟動提示、Decky 外掛與各種安裝包。程式裡把這些標示為**未驗證**或**實驗性**。還需要在實機上逐項確認的事項，列在[實機驗證清單](docs/verification-checklist.zh-TW.md)。

## 畫面截圖

2.0.0 版，深色主題。畫面中的遊戲與路徑都是虛構的示範資料。

| | | |
|---|---|---|
| ![遊戲的補幀與升頻兩欄，含重複 `%command%` 的修正](docs/screenshots/zh-TW/02-frame-generation-and-upscaling.png)<br>遊戲的補幀與升頻兩欄，含重複 `%command%` 的修正 | ![使用有損的 FSR 4.1 版本前的提醒](docs/screenshots/zh-TW/03-fsr4-warning.png)<br>使用有損的 FSR 4.1 版本前的提醒 | ![遊戲的 MAKO 設定：補幀、自適應、著色器](docs/screenshots/zh-TW/04-mako-settings.png)<br>遊戲的 MAKO 設定：補幀、自適應、著色器 |
| ![遊戲的詳細資訊分頁：路徑、啟動選項與 HelixSR 設定](docs/screenshots/zh-TW/05-details.png)<br>遊戲的詳細資訊分頁：路徑、啟動選項與 HelixSR 設定 | ![接手管理其他工具的安裝](docs/screenshots/zh-TW/06-take-over.png)<br>接手管理其他工具的安裝 | ![元件與更新](docs/screenshots/zh-TW/07-updates.png)<br>元件與更新 |
| ![工具：Flatpak 應用程式、Steam Remote Play、診斷、清理](docs/screenshots/zh-TW/08-tools.png)<br>工具：Flatpak 應用程式、Steam Remote Play、診斷、清理 | ![設定：語言、主題、FSR 4.1 版本、啟動器](docs/screenshots/zh-TW/09-settings.png)<br>設定：語言、主題、FSR 4.1 版本、啟動器 | ![首次設定](docs/screenshots/zh-TW/10-first-run.png)<br>首次設定 |

Decky 外掛的面板：「遊戲」頁的升頻選擇，以及「MAKO」頁的補幀設定。這兩張是用外掛本身的程式碼搭配仿 Steam 的控制項算出來的，不是在遊戲模式裡擷取的，實際面板會是 Steam 自己的外觀。

<p>
  <img src="docs/screenshots/zh-TW/11-decky-upscaling.png" alt="Decky 面板的遊戲頁：MAKO 開關，以及遊戲的升頻方式與版本" width="300">
  <img src="docs/screenshots/zh-TW/12-decky-frame-generation.png" alt="Decky 面板的 MAKO 頁：遊戲的補幀設定" width="300">
</p>

## 功能

完整說明請看[功能介紹](docs/features/zh-TW.md)。

### 補幀（MAKO／MAKO FG）

- 每款遊戲用一個開關開啟或關閉 **MAKO**。程式會替你安裝 MAKO Renderer，在遊戲的啟動選項加入 `mako-launch`（不動其餘內容），並建立這款遊戲專屬的 MAKO 設定檔。
- 可選補幀模型（MAKO FG；若你有 Lossless Scaling，還有 LSFG 模型）、固定倍數或自適應目標 FPS、空間縮放與著色器；MAKO 支援時，電池與接電源可以各用一套設定。
- 支援 Flatpak 版啟動器與模擬器、Steam Remote Play，以及診斷報告。
- 補幀也可以來自升頻那一欄：HelixSR 3.4 補幀（未驗證）與 ANR FG（實驗性）。

### 升頻

每款遊戲只能選一種升頻，清單會寫出無法使用的原因，而不是把選項藏起來：

- **OptiScaler** 搭配 **FSR 4.1**（Lite Lossy、Lite、Exact、Lossy、Steam Deck 版、AMD Lite，Radeon RX 9000 則用 AMD 原生版）或 **FSR 3**
- **HelixSR**（HelixSR Scaler 的 HLX DLSS 或 HLX FSR 4、FSR 方式，以及較舊的 1.8.x 方式）
- **OptiScaler + HelixSR**（HelixSR 1.9.3）
- **ANR FG**（實驗性）

安裝、切換、更新、修復、移除都是一個動作；見下方「安全設計」。

### 遊戲偵測

Steam（含非 Steam 捷徑）、Heroic（Epic、GOG、Amazon、側載）與 Lutris。同一款遊戲出現在多個啟動器時會合併成一筆，啟動設定寫到遊戲實際使用的入口。遊戲執行時，卡片顯示的是實際載入了什麼，而不只是設定了什麼。

### 下載與更新

本專案維護一份版本清單，記錄每個上游套件要用哪個版本。你同意之前不會下載任何東西，每個檔案使用前都會核對大小與 SHA-256。「全部更新」一次更新元件，以及使用舊版複本的遊戲。如果其他工具（Decky Framegen、HelixSR Manager、MAKO Decky 等）已在遊戲裡裝了東西，可以接手管理。

### Decky 外掛

同一套程式放進遊戲模式的快速存取選單：目前的遊戲、MAKO 開關、升頻方式、MAKO 設定、更新，以及遊戲啟動時的通知。需要長篇說明、檔案選擇器或很少用到的功能，留在桌面版。

## 安裝

安裝包請到 [GitHub Releases 頁面](https://github.com/mosesmoon/fg-scaler-assistant/releases)下載。那裡的 1.0.1 到 1.3.0 屬於舊的 Python 版「MAKO 助手」，它的程式碼已移到 `legacy-python` 分支。你也可以自己建置安裝包（見「從原始碼建置」）。下表檔名裡的 `<version>` 是發布的版本號，例如 `2.0.0`。

| 安裝包 | 檔名 | 備註 |
|---|---|---|
| AppImage | `FG-Scaler_Assistant-<version>-x86_64.AppImage` | 需要 FUSE 2，或加上 `--appimage-extract-and-run` 執行 |
| 單一安裝檔 | `FG-Scaler_Assistant-<version>-x86_64.bin` | 不需 root、不需 FUSE；安裝到 `~/.local` |
| Flatpak | `FG-Scaler_Assistant-<version>-x86_64.flatpak` | 執行環境從 Flathub 下載；幾乎沒有沙盒，見下方 |
| AUR | `fg-scaler-assistant-bin` | 尚未上架 AUR；配方在 `packaging/aur/` |
| Decky 外掛 | `FG-Scaler-Assistant-Decky-<version>.zip` | 給 Steam Deck 遊戲模式 |

`.AppImage` 與 `.bin` 建置後都附帶 `.sha256` 檔。

**AppImage**

```bash
chmod +x FG-Scaler_Assistant-*-x86_64.AppImage
./FG-Scaler_Assistant-*-x86_64.AppImage
```

**單一安裝檔（`.bin`）**

```bash
sh FG-Scaler_Assistant-<version>-x86_64.bin              # 安裝，或原地升級
sh FG-Scaler_Assistant-<version>-x86_64.bin --uninstall  # 移除程式；設定與下載檔會保留
sh FG-Scaler_Assistant-<version>-x86_64.bin --self-test  # 只檢查檔案，不安裝
sh FG-Scaler_Assistant-<version>-x86_64.bin --prefix DIR # 安裝到 DIR，而不是 ~/.local
```

它會安裝程式本體、`fg-scaler-assistant` 指令與選單項目。缺少 WebKitGTK 4.1 時，它會告訴你要裝哪個套件，但不會自己安裝別的東西。

**Flatpak**

```bash
flatpak install --user FG-Scaler_Assistant-<version>-x86_64.flatpak
flatpak run io.github.mosesmoon.FGScalerAssistant
```

本程式要修改 Steam 與 MAKO 的檔案，並偵測主機上執行中的程式，所以 Flatpak 版有很廣的檔案權限，並透過 `flatpak-spawn --host` 在主機上執行指令，實際上沒有沙盒隔離。放在常見位置以外的遊戲資料夾，需要執行 `flatpak override --user --filesystem=PATH io.github.mosesmoon.FGScalerAssistant`。

**AUR**（等套件上架 AUR 之後）

```bash
yay -S fg-scaler-assistant-bin
```

**Decky 外掛**

先在 Steam Deck 安裝 Decky Loader，在它的設定中開啟開發者模式，再用「Install plugin from ZIP」選 `FG-Scaler-Assistant-Decky-<version>.zip`（或解壓縮到 `~/homebrew/plugins/`）。它還沒有在真實的 Decky Loader 上試過。

## 系統需求

- x86_64 的 Linux，並安裝系統的 **WebKitGTK 4.1**：`webkit2gtk-4.1`（Arch、Manjaro、SteamOS）、`webkit2gtk4.1`（Fedora、Nobara、Bazzite）、`libwebkit2gtk-4.1-0`（Debian、Ubuntu、Mint）。
- 至少有 Steam、Heroic 或 Lutris 其中之一，並裝了遊戲。升頻是給透過 **Proton 或 Wine** 執行的 Windows 遊戲用的；原生 Linux 遊戲不會提供升頻選項。
- MAKO 需要支援 Vulkan 的顯示卡。升頻方面，AMD 顯示卡的選擇最多：
  - FSR 4.1 的修改版（Lite Lossy、Lite、Exact、Lossy）是為 Radeon RX 7000、RX 6000 與包含 Steam Deck 在內的 Radeon 內建顯示晶片製作的。其他顯示卡可能也能用，但原作者沒有測試過。
  - Radeon RX 5000（RDNA 1）使用 FSR 4.1 會是黑畫面，所以程式會把它反灰；仍可使用 FSR 3 與 HelixSR。
  - Radeon RX 9000（RDNA 4）使用驅動程式內 AMD 原生的 FSR 4.1，絕不會用修改版。
  - HelixSR 的 DLSS 方式只能用於 NVIDIA 顯示卡。
- 在你的電腦上建置 HelixSR 需要 Proton 或 Wine；其他需要的工具，會在你同意後由程式下載。
- Steam Deck：桌面版在桌面模式使用；遊戲模式使用 Decky 外掛。

## 從 MAKO 助手與 Scaler 助手搬過來

可以和舊工具並存安裝。第一次啟動時，程式會讀取一次 `~/.config/mako-assistant/state.json` 與 `~/.config/scaler-assistant/state.json`（以及 Scaler 助手更早的名稱 `helixsr-assistant` 留下的檔案），匯入語言、主題、遊戲啟動提示、HelixSR 資料夾、FSR 4.1 版本選擇、各款遊戲的 MAKO 設定、OptiScaler 檔名與已接受的警告。舊檔案只會被讀取，絕不會被更動。匯入結果顯示在「設定」，「工具」頁可以重新匯入。Scaler 助手的下載檔（`~/.local/share/scaler-assistant`）會直接在原處找到並使用，不會複製。

舊工具安裝的內容也會被辨識，因為遊戲資料夾裡的檔案（`ScalerAssistant/`、`scaler-install.json`、HelixSR 的紀錄）格式沒有改。同一款遊戲請一次只用一個工具，最好只用本工具：它新增了舊的 Python 工具看不懂的選項（Steam Deck 版、AMD Lite、OptiScaler + HelixSR）。Decky Framegen、HelixSR Manager、MAKO Decky 與 DMFG 的安裝同樣會被辨識，也可以接手管理。

## 從原始碼建置

需要 Rust（stable，edition 2024）、Node.js 22；桌面版還需要 WebKitGTK 4.1、GTK 3、libsoup 3 的開發套件（Debian、Ubuntu：`libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev librsvg2-dev pkg-config build-essential`），以及 `7z` 指令。

```bash
git clone https://github.com/mosesmoon/fg-scaler-assistant.git
cd fg-scaler-assistant
npm install
cargo test --workspace                         # Rust 測試
npm run typecheck && npm test                  # 前端測試
npm run tauri -- dev                           # 從原始碼執行桌面版

bash packaging/appimage/build.sh               # dist/...AppImage（需要 appimagetool 與 squashfs-tools）
bash packaging/bin/build.sh                    # dist/...bin
bash packaging/flatpak/build.sh                # dist/flatpak/...flatpak（需要 flatpak-builder）
bash packaging/decky/build.sh                  # dist/decky/...zip
bash packaging/bin/build.sh --check            # 只做離線檢查（每個打包腳本都有 --check）
cargo run -p xtask -- validate-manifest        # 檢查 manifest/manifest.json
```

打包腳本只會下載一個東西：`manifest/manifest.json` 裡網址指向的靜態版 7-Zip，並核對它的 SHA-256。更多說明在 [packaging/README.md](packaging/README.md)。

## 資料存放位置

| 位置 | 內容 |
|---|---|
| `~/.config/fg-scaler-assistant/state.json` | 本程式的設定與紀錄 |
| `~/.config/fg-scaler-assistant/diagnostics/` | MAKO 診斷報告 |
| `~/.local/share/fg-scaler-assistant/` | 下載的元件（`components/`）、HelixSR（`helixsr/`）與它的建置工具、快取 |
| `~/.config/mako-render/conf.toml`、`profile-metadata.json` | MAKO 自己的設定檔與各遊戲的設定組 |
| `<Steam>/userdata/<id>/config/localconfig.vdf`、`shortcuts.vdf` | Steam 啟動選項（寫入前先備份） |
| `~/.config/heroic/GamesConfig/<遊戲>.json` | Heroic 每款遊戲的啟動設定（Flatpak 版在 `~/.var/app/com.heroicgameslauncher.hgl/` 底下） |
| `~/.config/lutris/games/<遊戲>.yml` | Lutris 每款遊戲的啟動設定 |
| `<遊戲資料夾>/ScalerAssistant/` | 升頻的安裝內容：DLL、安裝紀錄、放遊戲原檔的 `backup/` |
| `<遊戲資料夾>`：`OptiScaler.ini`、`OptiScaler.log`、`helixsr.ini`、`helixsr.log` | 升頻的設定與記錄檔 |
| `<遊戲資料夾>/fgsa-takeover-backup/` | 你接手其他工具的安裝時，被移開的檔案 |
| `*.fgsa.bak` | 本程式編輯過的檔案，旁邊留下的備份 |
| `~/homebrew/plugins/FG-Scaler-Assistant/` | Decky 外掛 |

用 `FGSA_LOG=info`（或 `debug`）啟動，可以在終端機看到更多訊息。其他開關：`FGSA_NATIVE_WAYLAND=1`（見「已知限制」）與 `FGSA_7Z`（指定要用的 7-Zip 路徑）。

## 安全設計

- **備份與完整還原。** 編輯任何檔案之前先備份（`.fgsa.bak`），並以原子寫入的方式寫入。升頻取代的檔案會移到 `backup/` 資料夾，每次複製都逐位元組比對，移除時把每個檔案放回去。以測試用遊戲資料夾做的自動化測試，確認安裝後再移除會得到完全相同的檔案；真實遊戲的測試列在驗證清單中。做到一半失敗的變更會被還原。
- **啟動選項。** 只會插入本程式加的那一小段，之後也只移除那一段；你自己寫的內容一律保留。
- **確認。** 以下情況會先問你：下載、使用畫面和 AMD 不完全相同的版本（Lossy、Lite Lossy；第一次使用時）、有反作弊的遊戲、實驗性功能、第三方檔案的下載，以及要關閉 Steam 時。只有在你同意、而且啟動選項無法即時寫入時才會關閉 Steam；Heroic 與 Lutris 絕不會代你關閉。
- **你同意之前不會下載任何東西。** 同意不會被記住；整批操作（首次設定、全部更新）只問一次。每個檔案都會核對大小與 SHA-256。有一個檔案例外：從 AMD 驅動程式安裝檔取出的 AMD FSR 4.1.2 Lite 沒有公布雜湊值，程式會問你要保留還是捨棄。
- **反作弊。** 升頻會在遊戲資料夾放入修改過的 DLL。在線上遊戲中，反作弊可能把它當成作弊而停權帳號。請只在單人或離線模式使用。
- **執行中的遊戲。** 執行中的遊戲，升頻絕不會被更動。

下載了什麼、從哪裡下載：

| 內容 | 來源 |
|---|---|
| MAKO Renderer（Flatpak 用的話，還有 MAKO 的 Flatpak 檔案） | `eugeniosegala/MAKO` 的 GitHub Releases |
| OptiScaler（0.9.4）、OptiScaler nightly | `optiscaler/OptiScaler`、`optiscaler/OptiScaler-nightly` 的 GitHub Releases |
| FSR 4.1 DLL 修改版 | `zgauthier2000/fsr4-shader-performance-overrides` 的 GitHub Releases |
| Valve 的 Steam Deck FSR 4.1.1 檔案、OptiPatcher | `xXJSONDeruloXx/OptiScaler-Bleeding-Edge` 的 GitHub Releases |
| AMD FSR 4.1.2 Lite | `drivers.amd.com` 上 AMD 的驅動程式安裝檔，你接受 AMD 授權之後才下載 |
| HelixSR（3.4.1；OptiScaler + HelixSR 用 1.9.3） | `lonewolf0622/HelixSR` 的 GitHub Releases，只下載到你的電腦 |
| 建置 HelixSR 用：NVIDIA 的 DLSS 檔案、Microsoft 的 DirectX 著色器編譯器、可攜式 Python，某些版本還有 AMD 的 FSR 4 驅動程式套件 | 各自的製作者（NVIDIA、Microsoft、`astral-sh/python-build-standalone`、AMD），另外再確認一次 |
| ANR FG | `apex-compute/ANR` 的 GitHub Releases |
| 7-Zip（安裝包內附） | `ip7z/7zip` 的 GitHub Releases |
| 版本清單與遊戲相容性資料 | 本專案的儲存庫（`raw.githubusercontent.com/mosesmoon/fg-scaler-assistant`），都是小檔案；離線時使用內建副本 |

HelixSR 是閉源的免費軟體：只會下載到你的電腦並在本機建置，它的檔案絕不會被分享或轉存。Lossless Scaling 只偵測、絕不下載。

## 已知限制

- 有很大一部分還沒在真實硬體上驗證：見「目前狀態」與驗證清單。
- 尚未做的功能：手動選擇遊戲執行檔、自訂著色器、拖曳排序著色器（改用上移與下移按鈕）、取消下載。首次設定不含 HelixSR，Decky 外掛建置 HelixSR 時只用預設選項。
- MAKO 可以和 HelixSR 3.4 補幀或 ANR FG 同時開啟；程式允許並提出警告，因為畫面可能變差。
- 遊戲啟動提示需要 X11 或 XWayland。在遊戲模式（Gamescope）下，改由 Decky 外掛顯示通知。以原生 Wayland 獨佔全螢幕執行的遊戲，可能蓋住提示。
- 在 Wayland 桌面上，程式會自動以 XWayland 重新啟動，提示才能放在遊戲上方；在分數縮放下，視窗可能稍微模糊。設定 `FGSA_NATIVE_WAYLAND=1` 可以關閉這個行為，提示也會隨之停用。
- Lutris 的遊戲檔案在本程式第一次寫入時會失去註解（寫入前會先備份）。
- 寫入設定時，Heroic 與 Lutris 必須關閉，包括系統匣圖示。
- 介面語言有台灣正體中文與英文。

## 文件

- [功能介紹](docs/features/zh-TW.md)（[English](docs/features/en.md)）
- [實機驗證清單](docs/verification-checklist.zh-TW.md)
- [打包說明](packaging/README.md)與 [Decky 外掛](apps/decky/README.md)
- [設計文件](docs/design/UIUX.md)與[上游研究](docs/upstream/mako.md)

## 授權與獨立聲明

FG-Scaler 助手是以 **GPL-3.0-or-later** 授權的自由軟體，見 [LICENSE](LICENSE)。它是**獨立的非官方工具**，與 MAKO、OptiScaler、AMD、NVIDIA、HelixSR、Apex、Valve、Heroic、Lutris 或任何搭配使用的專案都沒有隸屬或背書關係，也不包含它們的檔案：這些檔案是依你的要求才下載的。它們各自的授權適用於它們提供的內容。

## 致謝

本程式所依據的上游專案，以及各自的授權，列在 [CREDITS.md](CREDITS.md)。
