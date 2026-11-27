# FG-Scaler 助手 — 設計 token

> D01 交付物。共用 UI 套件（`packages/ui/src/theme.css`，T16）直接採用文末的 CSS 區塊。
> 概念圖（`mockups/*.html`）用的就是同一份 token。深色是預設主題；淺色以 `[data-theme="light"]` 覆寫。
> 半透明顏色一律寫成 8 位 hex（`#RRGGBBAA`），括號內是對應的 rgba 透明度，方便對照舊專案 `theme.py`。

## 1. 顏色角色

### 1.1 底色與表面

| 角色 | Token | 深色 | 淺色 | 用途 |
|---|---|---|---|---|
| 背景 | `--bg` | `#0a0a0c` | `#eef0f3` | 視窗底色，上面疊三團光暈 |
| 實心表面 | `--surface-solid` | `#131317` | `#ffffff` | 不能透明的地方（下拉選單內容、捲動陰影） |
| 浮層 | `--popover` | `#1a1a20` | `#ffffff` | 對話框、選單、tooltip、待套用列 |
| 面板 | `--panel` | `#ffffff09`（.035） | `#ffffffb8`（.72） | 遊戲卡片、活動紀錄 |
| 面板 2 | `--panel-2` | `#ffffff0d`（.05） | `#ffffffd9`（.85） | 卡片裡的區塊、狀態 pill |
| 欄位 | `--field` | `#ffffff0f`（.06） | `#ffffffa6`（.65） | 輸入框、分段控制的凹槽、選項底色 |
| 欄位 hover | `--field-hover` | `#ffffff1a`（.10） | `#fffffff2`（.95） | |
| 邊框 | `--border` | `#ffffff17`（.09） | `#15171c1a`（.10） | 髮絲邊框 |
| 強邊框 | `--border-strong` | `#ffffff38`（.22） | `#15171c3d`（.24） | hover、選取、虛線框 |
| 上緣反光 | `--edge` | `#ffffff42`（.26） | `#ffffff` | 玻璃上緣 |
| 軌道 | `--track` | `#ffffff24`（.14） | `#15171c24`（.14） | 開關、滑桿、進度條底 |
| 遮罩 | `--scrim` | `#050508a6`（.65） | `#15171c66`（.40） | 對話框背後 |

### 1.2 文字

| 角色 | Token | 深色 | 淺色 | 對比（卡片上） | 規則 |
|---|---|---|---|---|---|
| 主要文字 | `--text` | `#f5f5f5` | `#15171c` | 17.0 / 17.3 | |
| 次要文字 | `--text-muted` | `#f5f5f5a3`（.64） | `#15171ca8`（.66） | 7.4 / 5.6 | 說明、metadata；可放任何資訊 |
| 淡文字 | `--text-faint` | `#f5f5f56b`（.42） | `#15171c70`（.44） | 3.9 / 2.8 | **只用於停用狀態或裝飾**，不可承載必要資訊 |
| 漸層上的文字 | `--on-gradient` | `#ffffff` | `#ffffff` | ≥ 4.5 | 只放在 `--grad-primary` 上 |

### 1.3 兩個概念色（全產品固定，不可挪作他用）

| 概念 | Token | 深色 | 淺色 | 底色 `-bg` | 邊框 `-border` |
|---|---|---|---|---|---|
| 補幀（frame generation） | `--fg` | `#b79cff` | `#6a46d6` | `#946eff29` / `#946eff1f` | `#b79cff66` / `#6a46d666` |
| 升頻（upscaling） | `--sr` | `#5cc8ff` | `#1670b8` | `#46a8f626` / `#46a8f61f` | `#5cc8ff66` / `#1670b866` |

概念色永遠搭配各自的圖示（補幀：兩張疊起來的畫格加箭頭；升頻：小方塊放大到虛線大框）與文字標籤「補幀」「升頻」，不能只靠顏色辨識。

### 1.4 狀態色

| 狀態 | Token | 深色 | 淺色 | 用途 |
|---|---|---|---|---|
| 正常／執行中 | `--ok` | `#27d4b3` | `#09705d` | 已載入、已是最新、執行中、安裝類按鈕 |
| 注意／可更新 | `--warn` | `#f2c14e` | `#855600` | 可更新、尚未套用、需重啟、反作弊 |
| 錯誤／需要修復 | `--danger` | `#ff8a87` | `#c23a37` | 需要修復、未載入、移除 |
| 資訊 | `--info` | `#7cc0ff` | `#2364b8` | 外部安裝、提示列、連結 |
| 中性 | `--idle-bg` | `#ffffff0f` | `#15171c0f` | 「未設定」標籤（虛線框） |

每個狀態色都有 `-bg`（標籤底色，約 12–14% 透明度）與 `-border`（約 40–45%）。數值見 CSS 區塊。

### 1.5 漸層

| Token | 值 | 用途 |
|---|---|---|
| `--grad-primary` | `#0b7d5a → #0a7391 → #2563eb → #4f46e5 → #7c3aed` | 有白字的表面：主要按鈕、分段控制的選取項。每個色標與白字對比都 ≥ 4.5 |
| `--grad-primary-hover` | `#0e8a64 → #0b809f → #3b74ee → #5d55ea → #8a4cf0` | 上者的 hover |
| `--grad-accent` | `#22c98a → #1fb8d8 → #3b82f6 → #5b5ce2 → #9b5cf0` | MAKO 助手原本的亮漸層，用在**沒有文字**的表面：開關、勾選框、進度條、Logo、區塊圓點 |
| `--grad-slider` | `#27d4b3 → #946eff` | 滑桿填色 |

> 調整理由：MAKO 助手的亮漸層在綠、青色段與白字只有 2.2–2.4 的對比。為了保留同一組色相又讓按鈕文字可讀，有字的表面改用加深的版本；沒有字的地方繼續用原本的亮色。

### 1.6 水晶按鈕（Liquid Glass）

| Token | 深色 | 淺色 | 說明 |
|---|---|---|---|
| `--glass` / `--glass-hover` | `#6ebeff29` / `#6ebeff42` | `#469ef624` / `#469ef638` | 藍色「切換」按鈕的色調 |
| `--glass-border` | `#96d2ff66` | `#2b74d066` | |
| `--glass-fg` | `#eaf6ff` | `#1d5fae` | |
| `--glass-base` | `#0a0a0c8c` | `#ffffffb3` | 色調下面的實心底，讓按鈕在光暈上仍可讀 |
| `--specular` / `--specular-hover` | `#ffffff13` / `#ffffff1f` | `#ffffff4d` / `#ffffff80` | 上半部弧形反光 |
| `--glint` | `#ffffff29` | `#ffffff8c` | 下緣內側一道微光 |

按鈕色調對應動作：青綠＝安裝／修復、藍＝切換／接手、琥珀＝更新、紅＝移除；主要動作（每個畫面最多一個）用 `--grad-primary`。

### 1.7 背景光暈

| Token | 深色 | 淺色 | 位置 |
|---|---|---|---|
| `--glow-teal` | `#27d4b333` | `#27d4b329` | 18% / 28%，半徑 55% |
| `--glow-blue` | `#469ef633` | `#469ef629` | 88% / 30%，半徑 50% |
| `--glow-coral` | `#f8646133` | `#f8646129` | 55% / 102%，半徑 55% |

## 2. 字體

- 標題：**Onest**（500／600／700），中文退回 Noto Sans CJK TC。
- 內文：**Inter**（400／500／600），中文退回 Noto Sans CJK TC。
- 等寬：JetBrains Mono → DejaVu Sans Mono → Noto Sans Mono（路徑、啟動選項）。
- 字型檔隨 App 附帶（OFL），見 `mockups/fonts/`。

| 層級 | Token | 大小 / 行高 | 字重 | 用途 |
|---|---|---|---|---|
| Display | `--text-display` | 22 / 28 | Onest 700 | App 名稱 |
| Title | `--text-title` | 18 / 24 | Onest 600 | 頁面標題、對話框標題 |
| Heading | `--text-heading` | 16 / 22 | Onest 600 | 遊戲名稱、補幀／升頻欄標題 |
| Subhead | `--text-subhead` | 14 / 20 | Onest 600 | 面板標題 |
| Body | `--text-body` | 13 / 20 | Inter 400/500 | 一般文字、按鈕 |
| Small | `--text-small` | 12 / 18 | Inter 400/500 | 說明、標籤、metadata |
| Caption | `--text-caption` | 11 / 16 | Inter 500/600 | 啟動器徽章、版本附註、等寬路徑 |

Decky 面板整體放大一級：內文 14 px、遊戲名稱 17 px、說明 12 px（Steam 快速存取選單本身的尺寸）。

## 3. 間距（4 px 格線）

| Token | 值 | 常見用途 |
|---|---|---|
| `--space-0` | 2 px | 分段控制內距 |
| `--space-1` | 4 px | 圖示與文字 |
| `--space-2` | 8 px | 標籤之間、按鈕之間 |
| `--space-3` | 12 px | 卡片之間、面板內欄位 |
| `--space-4` | 16 px | 面板內距、欄與欄 |
| `--space-5` | 20 px | 對話框內距 |
| `--space-6` | 24 px | 視窗左右邊界 |
| `--space-8` | 32 px | 區段 |
| `--space-10` | 40 px | 空狀態 |

## 4. 圓角

| Token | 值 | 用途 |
|---|---|---|
| `--radius-xs` | 6 px | 徽章、tag |
| `--radius-sm` | 8 px | 槽位（slot）、Decky 列 |
| `--radius-md` | 12 px | 選項、提示列、區塊 |
| `--radius-lg` | 16 px | 遊戲卡片 |
| `--radius-xl` | 20 px | 對話框、精靈 |
| `--radius-pill` | 999 px | 按鈕、pill、分段控制 |

## 5. 尺寸

| Token | 值 | 說明 |
|---|---|---|
| `--control-h` | 34 px | 桌面版按鈕、輸入框 |
| `--control-h-sm` | 28 px | 篩選 chip、卡片內小按鈕 |
| `--target-min` | 32 px | 桌面版最小點擊目標（寬與高） |
| `--target-decky` | 40 px | Decky 最小列高（實際用 44 px） |
| `--cover-w` × `--cover-h` | 168 × 94 px（≤1100 px 視窗：132 × 74） | 遊戲封面 |

## 6. 陰影、模糊

| Token | 深色 | 淺色 | 用途 |
|---|---|---|---|
| `--shadow-crystal` | `0 1px 0 #0000004d, 0 2px 0 #00000029, 0 3px 0 #00000012` | 透明度約 1/3 | 水晶按鈕、選取的分段：三層平移、不模糊 |
| `--shadow-card` | `0 8px 24px #00000040` | `0 6px 18px #15171c14` | 浮起的列（待套用列） |
| `--shadow-dialog` | `0 24px 64px #00000080` + 1 px 邊 | `0 24px 64px #15171c33` + 1 px 邊 | 對話框、精靈 |
| `--shadow-toast` | `0 12px 32px #00000073` | `0 12px 32px #15171c2e` | 遊戲啟動提示 |
| `--blur-glass` | 20 px | 20 px | 對話框、選單、提示的 `backdrop-filter` |
| `--blur-scrim` | 6 px | 6 px | 對話框背後遮罩 |

## 7. 動態

| Token | 值 | 用途 |
|---|---|---|
| `--dur-instant` | 80 ms | 按下 |
| `--dur-fast` | 120 ms | hover、焦點 |
| `--dur-base` | 180 ms | 卡片展開、分段切換 |
| `--dur-slow` | 260 ms | 對話框進出 |
| `--dur-toast-in` / `--dur-toast-out` | 240 / 600 ms | 遊戲啟動提示淡入、淡出 |
| `--toast-hold` | 10 s | 提示停留時間 |
| `--ease-standard` | `cubic-bezier(.2,.8,.2,1)` | 進場 |
| `--ease-exit` | `cubic-bezier(.4,0,1,1)` | 離場 |

`prefers-reduced-motion: reduce` 時所有時長歸零；執行中的脈動圓點改為靜止。

## 8. CSS custom properties（可直接複製）

字型的 `url()` 是相對於 `mockups/`；搬進 `packages/ui` 時請改成套件內的路徑。

```css
/* FG-Scaler Assistant design tokens (D01). Dark is the default; light via [data-theme="light"]. */
@font-face { font-family: "Inter"; font-weight: 400; src: url("fonts/Inter-400.ttf") format("truetype"); }
@font-face { font-family: "Inter"; font-weight: 500; src: url("fonts/Inter-500.ttf") format("truetype"); }
@font-face { font-family: "Inter"; font-weight: 600; src: url("fonts/Inter-600.ttf") format("truetype"); }
@font-face { font-family: "Onest"; font-weight: 500; src: url("fonts/Onest-500.ttf") format("truetype"); }
@font-face { font-family: "Onest"; font-weight: 600; src: url("fonts/Onest-600.ttf") format("truetype"); }
@font-face { font-family: "Onest"; font-weight: 700; src: url("fonts/Onest-700.ttf") format("truetype"); }

:root {
  /* ---- fonts ---- */
  --font-display: "Onest", "Noto Sans CJK TC", "Noto Sans TC", "PingFang TC", "Microsoft JhengHei", sans-serif;
  --font-body: "Inter", "Noto Sans CJK TC", "Noto Sans TC", "PingFang TC", "Microsoft JhengHei", sans-serif;
  --font-mono: "JetBrains Mono", "DejaVu Sans Mono", "Noto Sans Mono", monospace;

  /* ---- type scale: size / line-height ---- */
  --text-display: 22px;  --lh-display: 28px;
  --text-title: 18px;    --lh-title: 24px;
  --text-heading: 16px;  --lh-heading: 22px;
  --text-subhead: 14px;  --lh-subhead: 20px;
  --text-body: 13px;     --lh-body: 20px;
  --text-small: 12px;    --lh-small: 18px;
  --text-caption: 11px;  --lh-caption: 16px;
  --weight-regular: 400; --weight-medium: 500; --weight-semibold: 600; --weight-bold: 700;

  /* ---- spacing (4 px grid) ---- */
  --space-0: 2px; --space-1: 4px; --space-2: 8px; --space-3: 12px; --space-4: 16px;
  --space-5: 20px; --space-6: 24px; --space-8: 32px; --space-10: 40px;

  /* ---- radii ---- */
  --radius-xs: 6px; --radius-sm: 8px; --radius-md: 12px; --radius-lg: 16px; --radius-xl: 20px; --radius-pill: 999px;

  /* ---- sizes ---- */
  --control-h: 34px;      /* desktop buttons, inputs */
  --control-h-sm: 28px;   /* chips that act as filters */
  --target-min: 32px;     /* smallest pointer target on desktop */
  --target-decky: 40px;   /* smallest row height in the Decky panel */
  --cover-w: 168px; --cover-h: 94px;

  /* ---- motion ---- */
  --dur-instant: 80ms; --dur-fast: 120ms; --dur-base: 180ms; --dur-slow: 260ms;
  --dur-toast-in: 240ms; --dur-toast-out: 600ms; --toast-hold: 10s;
  --ease-standard: cubic-bezier(.2, .8, .2, 1); --ease-exit: cubic-bezier(.4, 0, 1, 1);

  /* ---- brand gradient ----
     --grad-primary: surfaces that carry white text (primary button, selected segment); every stop >= 4.5:1 with #fff.
     --grad-accent: MAKO's bright gradient, for surfaces without text (switch on, progress, slider, logo, bullets). */
  --grad-primary: linear-gradient(90deg, #0b7d5a 0%, #0a7391 25%, #2563eb 50%, #4f46e5 75%, #7c3aed 100%);
  --grad-primary-hover: linear-gradient(90deg, #0e8a64 0%, #0b809f 25%, #3b74ee 50%, #5d55ea 75%, #8a4cf0 100%);
  --grad-accent: linear-gradient(90deg, #22c98a 0%, #1fb8d8 25%, #3b82f6 50%, #5b5ce2 75%, #9b5cf0 100%);
  --grad-slider: linear-gradient(90deg, #27d4b3, #946eff);

  /* ---- colour roles: dark ---- */
  --bg: #0a0a0c;
  --surface-solid: #131317;
  --popover: #1a1a20;
  --panel: #ffffff09;        /* rgba(255,255,255,.035) */
  --panel-2: #ffffff0d;      /* .05 */
  --field: #ffffff0f;        /* .06 */
  --field-hover: #ffffff1a;  /* .10 */
  --border: #ffffff17;       /* .09 */
  --border-strong: #ffffff38;/* .22 */
  --edge: #ffffff42;         /* .26 top highlight */
  --track: #ffffff24;        /* .14 */
  --scrim: #050508a6;        /* .65 */
  --text: #f5f5f5;
  --text-muted: #f5f5f5a3;   /* .64 */
  --text-faint: #f5f5f56b;   /* .42 disabled / decorative only */
  --on-gradient: #ffffff;

  --fg: #b79cff;  --fg-bg: #946eff29;  --fg-border: #b79cff66;      /* 補幀 frame generation */
  --sr: #5cc8ff;  --sr-bg: #46a8f626;  --sr-border: #5cc8ff66;      /* 升頻 upscaling */
  --ok: #27d4b3;  --ok-bg: #27d4b321;  --ok-border: #50e6c86b;
  --warn: #f2c14e; --warn-bg: #f2c14e21; --warn-border: #f2c14e73;
  --danger: #ff8a87; --danger-bg: #f864611f; --danger-border: #ff8a8766;
  --info: #7cc0ff; --info-bg: #469ef624; --info-border: #96d2ff66;
  --idle-bg: #ffffff0f;

  /* crystal buttons */
  --glass: #6ebeff29; --glass-hover: #6ebeff42; --glass-border: #96d2ff66; --glass-fg: #eaf6ff;
  --glass-base: #0a0a0c8c;  /* solid base under the tint (.55) */
  --specular: #ffffff13;    /* .075 */
  --specular-hover: #ffffff1f;
  --glint: #ffffff29;       /* .16 */
  --shadow-crystal: 0 1px 0 #0000004d, 0 2px 0 #00000029, 0 3px 0 #00000012;
  --shadow-card: 0 8px 24px #00000040;
  --shadow-dialog: 0 24px 64px #00000080, 0 0 0 1px #ffffff17;
  --shadow-toast: 0 12px 32px #00000073;
  --blur-glass: 20px;
  --blur-scrim: 6px;

  /* backdrop glows */
  --glow-teal: #27d4b333; --glow-blue: #469ef633; --glow-coral: #f8646133;
  --cover-shade: linear-gradient(180deg, #0000 40%, #000a 100%);
  color-scheme: dark;
}

[data-theme="light"] {
  --bg: #eef0f3;
  --surface-solid: #ffffff;
  --popover: #ffffff;
  --panel: #ffffffb8;        /* .72 */
  --panel-2: #ffffffd9;      /* .85 */
  --field: #ffffffa6;
  --field-hover: #fffffff2;
  --border: #15171c1a;
  --border-strong: #15171c3d;
  --edge: #ffffff;
  --track: #15171c24;
  --scrim: #15171c66;
  --text: #15171c;
  --text-muted: #15171ca8;   /* .66 */
  --text-faint: #15171c70;
  --fg: #6a46d6;  --fg-bg: #946eff1f;  --fg-border: #6a46d666;
  --sr: #1670b8;  --sr-bg: #46a8f61f;  --sr-border: #1670b866;
  --ok: #09705d;  --ok-bg: #0f9e841f;  --ok-border: #0f9e846b;
  --warn: #855600; --warn-bg: #f2c14e38; --warn-border: #a76d0066;
  --danger: #c23a37; --danger-bg: #f864611c; --danger-border: #d2423f66;
  --info: #2364b8; --info-bg: #469ef624; --info-border: #2b74d066;
  --idle-bg: #15171c0f;
  --glass: #469ef624; --glass-hover: #469ef638; --glass-border: #2b74d066; --glass-fg: #1d5fae;
  --glass-base: #ffffffb3;
  --specular: #ffffff4d; --specular-hover: #ffffff80; --glint: #ffffff8c;
  --shadow-crystal: 0 1px 0 #0000001f, 0 2px 0 #00000012, 0 3px 0 #00000008;
  --shadow-card: 0 6px 18px #15171c14;
  --shadow-dialog: 0 24px 64px #15171c33, 0 0 0 1px #15171c1a;
  --shadow-toast: 0 12px 32px #15171c2e;
  --glow-teal: #27d4b329; --glow-blue: #469ef629; --glow-coral: #f8646129;
  color-scheme: light;
}

@media (prefers-reduced-motion: reduce) {
  :root { --dur-instant: 0ms; --dur-fast: 0ms; --dur-base: 0ms; --dur-slow: 0ms; --dur-toast-in: 0ms; --dur-toast-out: 0ms; }
}
```
