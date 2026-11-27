//! Fake Steam roots: libraries, games, users, shortcuts, `appinfo.vdf` and Proton tools.

use std::path::{Path, PathBuf};

use crate::pe::pe_exe;
use crate::{fake_dll, mkdir, write};

/// Offset between a 64-bit SteamID and the account id used for `userdata/<id>`.
pub const STEAM_ID64_BASE: u64 = 76_561_197_960_265_728;

/// What to put in one fake game folder under `steamapps/common/<install_dir>`.
#[derive(Debug, Clone)]
pub struct GameSpec {
    /// Steam app id (names `appmanifest_<id>.acf`).
    pub app_id: u32,
    /// Display name (the manifest's `name`).
    pub name: String,
    /// Folder under `steamapps/common`.
    pub install_dir: String,
    /// Relative path of the main executable (default `<install_dir>.exe`).
    pub exe: String,
    /// DLLs the executable imports.
    pub imports: Vec<String>,
    /// DLLs the executable delay-imports.
    pub delay_imports: Vec<String>,
    /// Zero bytes appended to the executable.
    pub exe_padding: usize,
    /// Extra files: relative path and bytes.
    pub files: Vec<(String, Vec<u8>)>,
    /// Anti-cheat folders to create (e.g. `EasyAntiCheat`), relative to the install dir.
    pub anticheat: Vec<String>,
    /// Index into [`FakeSteam::add_library`] order (0 = the Steam root itself).
    pub library: usize,
}

impl GameSpec {
    /// A game whose install dir equals its name, with one tiny executable.
    pub fn new(app_id: u32, name: &str) -> Self {
        Self {
            app_id,
            name: name.to_string(),
            install_dir: name.to_string(),
            exe: format!("{name}.exe"),
            imports: Vec::new(),
            delay_imports: Vec::new(),
            exe_padding: 0,
            files: Vec::new(),
            anticheat: Vec::new(),
            library: 0,
        }
    }

    /// Sets the relative executable path.
    pub fn exe(mut self, relative: &str) -> Self {
        self.exe = relative.to_string();
        self
    }

    /// Sets the DLLs the executable imports.
    pub fn imports(mut self, imports: &[&str]) -> Self {
        self.imports = imports.iter().map(|s| s.to_string()).collect();
        self
    }

    /// Sets the DLLs the executable delay-imports.
    pub fn delay_imports(mut self, imports: &[&str]) -> Self {
        self.delay_imports = imports.iter().map(|s| s.to_string()).collect();
        self
    }

    /// Pads the executable with zero bytes.
    pub fn padding(mut self, bytes: usize) -> Self {
        self.exe_padding = bytes;
        self
    }

    /// Adds a file with the given bytes.
    pub fn file(mut self, relative: &str, bytes: impl Into<Vec<u8>>) -> Self {
        self.files.push((relative.to_string(), bytes.into()));
        self
    }

    /// Adds a fake upscaler DLL carrying `markers` (see [`fake_dll`]).
    pub fn dll(self, relative: &str, markers: &[&str]) -> Self {
        self.file(relative, fake_dll(markers))
    }

    /// Adds the game's own `dxgi.dll` next to the executable's folder.
    pub fn own_dxgi(self, dir: &str) -> Self {
        let relative = if dir.is_empty() {
            "dxgi.dll".to_string()
        } else {
            format!("{dir}/dxgi.dll")
        };
        self.dll(&relative, &["the game's own dxgi"])
    }

    /// Adds an anti-cheat folder (`EasyAntiCheat`, `BattlEye`, ...).
    pub fn anticheat(mut self, folder: &str) -> Self {
        self.anticheat.push(folder.to_string());
        self
    }

    /// Puts the game in the n-th extra library (1-based; 0 is the Steam root).
    pub fn in_library(mut self, index: usize) -> Self {
        self.library = index;
        self
    }
}

/// One Steam login (`config/loginusers.vdf`).
#[derive(Debug, Clone)]
pub struct LoginUser {
    /// 64-bit SteamID.
    pub steam_id64: u64,
    /// Account name.
    pub account_name: String,
    /// Display name.
    pub persona_name: String,
    /// `MostRecent` flag.
    pub most_recent: bool,
}

impl LoginUser {
    /// The `userdata/<id>` account id.
    pub fn account_id(&self) -> u32 {
        (self.steam_id64 - STEAM_ID64_BASE) as u32
    }
}

/// A non-Steam shortcut (`shortcuts.vdf`).
#[derive(Debug, Clone, Default)]
pub struct Shortcut {
    /// `appid` (stored as int32; pass the unsigned value, the bits are kept).
    pub app_id: u32,
    /// `AppName`.
    pub app_name: String,
    /// `Exe` (usually quoted).
    pub exe: String,
    /// `StartDir`.
    pub start_dir: String,
    /// `LaunchOptions`.
    pub launch_options: String,
    /// `icon`.
    pub icon: String,
    /// `tags`.
    pub tags: Vec<String>,
}

/// A node of binary KeyValues.
#[derive(Debug, Clone, PartialEq)]
pub enum Kv {
    /// Type 0x01.
    Str(String),
    /// Type 0x02.
    Int(i32),
    /// Type 0x00: a map of children.
    Map(Vec<(String, Kv)>),
}

impl Kv {
    /// A map from `(key, value)` pairs.
    pub fn map<const N: usize>(entries: [(&str, Kv); N]) -> Kv {
        Kv::Map(
            entries
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        )
    }

    /// A string value.
    pub fn str(value: &str) -> Kv {
        Kv::Str(value.to_string())
    }
}

/// How the keys of a binary KeyValues tree are written.
enum KeyStyle<'a> {
    /// NUL-terminated inline names (`shortcuts.vdf`).
    Inline,
    /// Indices into the `appinfo.vdf` v29 string table.
    Table(&'a mut Vec<String>),
}

fn put_key(out: &mut Vec<u8>, key: &str, style: &mut KeyStyle) {
    match style {
        KeyStyle::Inline => {
            out.extend_from_slice(key.as_bytes());
            out.push(0);
        }
        KeyStyle::Table(strings) => {
            let index = match strings.iter().position(|s| s == key) {
                Some(index) => index,
                None => {
                    strings.push(key.to_string());
                    strings.len() - 1
                }
            };
            out.extend_from_slice(&(index as u32).to_le_bytes());
        }
    }
}

/// Writes the children of a map followed by the 0x08 terminator.
fn put_children(out: &mut Vec<u8>, children: &[(String, Kv)], style: &mut KeyStyle) {
    for (key, value) in children {
        match value {
            Kv::Map(inner) => {
                out.push(0x00);
                put_key(out, key, style);
                put_children(out, inner, style);
            }
            Kv::Str(text) => {
                out.push(0x01);
                put_key(out, key, style);
                out.extend_from_slice(text.as_bytes());
                out.push(0);
            }
            Kv::Int(number) => {
                out.push(0x02);
                put_key(out, key, style);
                out.extend_from_slice(&number.to_le_bytes());
            }
        }
    }
    out.push(0x08);
}

/// Serialises `appinfo.vdf` version 29 (magic `0x07564429`, universe 1, string table at the
/// end) for these `(app id, appinfo tree)` entries.
pub fn appinfo_v29_bytes(apps: &[(u32, Kv)]) -> Vec<u8> {
    let mut strings: Vec<String> = Vec::new();
    let mut body = Vec::new();
    for (app_id, info) in apps {
        let mut payload = vec![0u8; 60];
        payload.push(0x00);
        let mut style = KeyStyle::Table(&mut strings);
        put_key(&mut payload, "appinfo", &mut style);
        let children: &[(String, Kv)] = match info {
            Kv::Map(children) => children,
            _ => &[],
        };
        put_children(&mut payload, children, &mut style);
        payload.push(0x08);
        body.extend_from_slice(&app_id.to_le_bytes());
        body.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        body.extend_from_slice(&payload);
    }
    body.extend_from_slice(&0u32.to_le_bytes());
    let table_offset = 16 + body.len() as i64;
    let mut out = Vec::new();
    out.extend_from_slice(&0x0756_4429u32.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&table_offset.to_le_bytes());
    out.extend_from_slice(&body);
    out.extend_from_slice(&(strings.len() as u32).to_le_bytes());
    for string in &strings {
        out.extend_from_slice(string.as_bytes());
        out.push(0);
    }
    out
}

/// What the tests need from one app in `appinfo.vdf`.
#[derive(Debug, Clone, Default)]
pub struct AppInfoEntry {
    /// App id.
    pub app_id: u32,
    /// `common.name`.
    pub name: String,
    /// `common.type` (`Game`, `Tool`, ...).
    pub app_type: String,
    /// `common.name_localized`: (language, name).
    pub name_localized: Vec<(String, String)>,
    /// `config.installdir`, when set.
    pub install_dir: Option<String>,
    /// `config.launch`: (executable, oslist).
    pub launch: Vec<(String, Option<String>)>,
}

impl AppInfoEntry {
    /// An entry with the given name and type.
    pub fn new(app_id: u32, name: &str, app_type: &str) -> Self {
        Self {
            app_id,
            name: name.to_string(),
            app_type: app_type.to_string(),
            ..Self::default()
        }
    }

    /// Adds a localized name.
    pub fn localized(mut self, language: &str, name: &str) -> Self {
        self.name_localized
            .push((language.to_string(), name.to_string()));
        self
    }

    /// Sets `config.installdir`.
    pub fn install_dir(mut self, dir: &str) -> Self {
        self.install_dir = Some(dir.to_string());
        self
    }

    /// Adds a `config.launch` entry.
    pub fn launch(mut self, executable: &str, oslist: Option<&str>) -> Self {
        self.launch
            .push((executable.to_string(), oslist.map(str::to_string)));
        self
    }

    fn to_kv(&self) -> Kv {
        let mut common = vec![
            ("name".to_string(), Kv::str(&self.name)),
            ("type".to_string(), Kv::str(&self.app_type)),
        ];
        if !self.name_localized.is_empty() {
            common.push((
                "name_localized".to_string(),
                Kv::Map(
                    self.name_localized
                        .iter()
                        .map(|(lang, name)| (lang.clone(), Kv::str(name)))
                        .collect(),
                ),
            ));
        }
        let mut root = vec![("common".to_string(), Kv::Map(common))];
        let mut config = Vec::new();
        if let Some(dir) = &self.install_dir {
            config.push(("installdir".to_string(), Kv::str(dir)));
        }
        if !self.launch.is_empty() {
            let launch = self
                .launch
                .iter()
                .enumerate()
                .map(|(index, (exe, oslist))| {
                    let mut entry = vec![("executable".to_string(), Kv::str(exe))];
                    if let Some(oslist) = oslist {
                        entry.push(("config".to_string(), Kv::map([("oslist", Kv::str(oslist))])));
                    }
                    (index.to_string(), Kv::Map(entry))
                })
                .collect();
            config.push(("launch".to_string(), Kv::Map(launch)));
        }
        if !config.is_empty() {
            root.push(("config".to_string(), Kv::Map(config)));
        }
        Kv::Map(root)
    }
}

/// Writes `<steam>/appcache/appinfo.vdf` (v29) for these entries.
pub fn write_appinfo(steam: &Path, entries: &[AppInfoEntry]) -> PathBuf {
    let apps: Vec<(u32, Kv)> = entries.iter().map(|e| (e.app_id, e.to_kv())).collect();
    let path = steam.join("appcache").join("appinfo.vdf");
    write(&path, appinfo_v29_bytes(&apps));
    path
}

/// Serialises `shortcuts.vdf` (binary KeyValues: 0x00 map, 0x01 string, 0x02 int32, 0x08 end).
pub fn shortcuts_bytes(shortcuts: &[Shortcut]) -> Vec<u8> {
    let entries = shortcuts
        .iter()
        .enumerate()
        .map(|(index, s)| {
            let tags = s
                .tags
                .iter()
                .enumerate()
                .map(|(i, tag)| (i.to_string(), Kv::str(tag)))
                .collect();
            (
                index.to_string(),
                Kv::Map(vec![
                    ("appid".to_string(), Kv::Int(s.app_id as i32)),
                    ("AppName".to_string(), Kv::str(&s.app_name)),
                    ("Exe".to_string(), Kv::str(&s.exe)),
                    ("StartDir".to_string(), Kv::str(&s.start_dir)),
                    ("icon".to_string(), Kv::str(&s.icon)),
                    ("LaunchOptions".to_string(), Kv::str(&s.launch_options)),
                    ("tags".to_string(), Kv::Map(tags)),
                ]),
            )
        })
        .collect();
    let root = vec![("shortcuts".to_string(), Kv::Map(entries))];
    let mut out = Vec::new();
    put_children(&mut out, &root, &mut KeyStyle::Inline);
    out
}

/// Writes `userdata/<user_id>/config/shortcuts.vdf`.
pub fn write_shortcuts(steam: &Path, user_id: u32, shortcuts: &[Shortcut]) -> PathBuf {
    let path = user_config(steam, user_id).join("shortcuts.vdf");
    write(&path, shortcuts_bytes(shortcuts));
    path
}

fn user_config(steam: &Path, user_id: u32) -> PathBuf {
    steam
        .join("userdata")
        .join(user_id.to_string())
        .join("config")
}

fn vdf_quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Writes `userdata/<user_id>/config/localconfig.vdf` with a `LaunchOptions` per app.
pub fn write_launch_options(steam: &Path, user_id: u32, options: &[(u32, &str)]) -> PathBuf {
    let apps: String = options
        .iter()
        .map(|(app_id, value)| {
            format!(
                "\t\t\t\t\t\"{app_id}\"\n\t\t\t\t\t{{\n\t\t\t\t\t\t\"LaunchOptions\"\t\t{}\n\t\t\t\t\t}}\n",
                vdf_quoted(value)
            )
        })
        .collect();
    let path = user_config(steam, user_id).join("localconfig.vdf");
    write(
        &path,
        format!(
            "\"UserLocalConfigStore\"\n{{\n\t\"Software\"\n\t{{\n\t\t\"Valve\"\n\t\t{{\n\
             \t\t\t\"Steam\"\n\t\t\t{{\n\t\t\t\t\"apps\"\n\t\t\t\t{{\n{apps}\
             \t\t\t\t}}\n\t\t\t}}\n\t\t}}\n\t}}\n}}\n"
        ),
    );
    path
}

/// Writes `config/loginusers.vdf`.
pub fn write_loginusers(steam: &Path, users: &[LoginUser]) -> PathBuf {
    let mut text = String::from("\"users\"\n{\n");
    for user in users {
        text.push_str(&format!(
            "\t\"{}\"\n\t{{\n\t\t\"AccountName\"\t\t{}\n\t\t\"PersonaName\"\t\t{}\n\
             \t\t\"RememberPassword\"\t\t\"1\"\n\t\t\"MostRecent\"\t\t\"{}\"\n\
             \t\t\"Timestamp\"\t\t\"1700000000\"\n\t}}\n",
            user.steam_id64,
            vdf_quoted(&user.account_name),
            vdf_quoted(&user.persona_name),
            u8::from(user.most_recent)
        ));
    }
    text.push_str("}\n");
    let path = steam.join("config").join("loginusers.vdf");
    write(&path, text);
    path
}

/// Writes `appmanifest_<id>.acf` into `<library>/steamapps`.
pub fn write_manifest(library: &Path, app_id: u32, name: &str, install_dir: &str) -> PathBuf {
    let path = library
        .join("steamapps")
        .join(format!("appmanifest_{app_id}.acf"));
    write(
        &path,
        format!(
            "\"AppState\"\n{{\n\"appid\" \"{app_id}\"\n\"name\" {}\n\"installdir\" {}\n}}\n",
            vdf_quoted(name),
            vdf_quoted(install_dir)
        ),
    );
    path
}

/// Creates a custom Proton tool `<steam>/compatibilitytools.d/<name>` with a `proton` script,
/// `compatibilitytool.vdf` and `toolmanifest.vdf`.
pub fn write_custom_proton(steam: &Path, name: &str) -> PathBuf {
    let dir = steam.join("compatibilitytools.d").join(name);
    write(dir.join("proton"), "#!/usr/bin/env python3\n");
    write(
        dir.join("compatibilitytool.vdf"),
        format!(
            "\"compatibilitytools\"\n{{\n\t\"compat_tools\"\n\t{{\n\t\t\"{name}\"\n\t\t{{\n\
             \t\t\t\"install_path\"\t\".\"\n\t\t\t\"display_name\"\t\"{name}\"\n\
             \t\t\t\"from_oslist\"\t\"windows\"\n\t\t\t\"to_oslist\"\t\"linux\"\n\t\t}}\n\t}}\n}}\n"
        ),
    );
    write(
        dir.join("toolmanifest.vdf"),
        "\"manifest\"\n{\n\t\"version\" \"2\"\n\t\"commandline\" \"/proton run\"\n}\n",
    );
    dir
}

/// A fake Steam root being assembled; call [`FakeSteam::build`] to write it.
#[derive(Debug, Clone)]
pub struct FakeSteam {
    root: PathBuf,
    libraries: Vec<PathBuf>,
    games: Vec<GameSpec>,
    users: Vec<LoginUser>,
    launch_options: Vec<(u32, u32, String)>,
    shortcuts: Vec<(u32, Vec<Shortcut>)>,
    appinfo: Vec<AppInfoEntry>,
    custom_proton: Vec<String>,
    official_proton: Vec<(u32, String)>,
}

impl FakeSteam {
    /// A Steam root at `root` (the folder holding `steamapps`).
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            libraries: vec![root.clone()],
            root,
            games: Vec::new(),
            users: Vec::new(),
            launch_options: Vec::new(),
            shortcuts: Vec::new(),
            appinfo: Vec::new(),
            custom_proton: Vec::new(),
            official_proton: Vec::new(),
        }
    }

    /// The Steam root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Registers an extra library folder (listed in `libraryfolders.vdf`); returns its index
    /// for [`GameSpec::in_library`].
    pub fn add_library(&mut self, path: impl Into<PathBuf>) -> usize {
        self.libraries.push(path.into());
        self.libraries.len() - 1
    }

    /// Adds a game.
    pub fn add_game(&mut self, game: GameSpec) -> &mut Self {
        self.games.push(game);
        self
    }

    /// Adds a login user.
    pub fn add_user(&mut self, user: LoginUser) -> &mut Self {
        self.users.push(user);
        self
    }

    /// Sets a launch option for an app of a user.
    pub fn launch_option(&mut self, user_id: u32, app_id: u32, options: &str) -> &mut Self {
        self.launch_options
            .push((user_id, app_id, options.to_string()));
        self
    }

    /// Sets the non-Steam shortcuts of a user.
    pub fn shortcuts(&mut self, user_id: u32, shortcuts: Vec<Shortcut>) -> &mut Self {
        self.shortcuts.push((user_id, shortcuts));
        self
    }

    /// Adds an `appinfo.vdf` entry (the file is written when any entry exists).
    pub fn appinfo(&mut self, entry: AppInfoEntry) -> &mut Self {
        self.appinfo.push(entry);
        self
    }

    /// Adds a Proton folder under `compatibilitytools.d`.
    pub fn custom_proton(&mut self, name: &str) -> &mut Self {
        self.custom_proton.push(name.to_string());
        self
    }

    /// Adds an official tool (`steamapps/common/<name>/proton` plus its manifest).
    pub fn official_proton(&mut self, app_id: u32, name: &str) -> &mut Self {
        self.official_proton.push((app_id, name.to_string()));
        self
    }

    /// Writes everything to disk.
    pub fn build(&self) -> &Self {
        mkdir(self.root.join("steamapps").join("common"));
        for library in &self.libraries {
            mkdir(library.join("steamapps").join("common"));
        }
        self.write_libraryfolders();
        for game in &self.games {
            self.write_game(game);
        }
        for (app_id, name) in &self.official_proton {
            write(
                self.root.join("steamapps/common").join(name).join("proton"),
                "#!/usr/bin/env python3\n",
            );
            write_manifest(&self.root, *app_id, name, name);
        }
        if !self.users.is_empty() {
            write_loginusers(&self.root, &self.users);
        }
        let mut by_user: Vec<(u32, Vec<(u32, &str)>)> = Vec::new();
        for (user, app, text) in &self.launch_options {
            match by_user.iter_mut().find(|(u, _)| u == user) {
                Some((_, list)) => list.push((*app, text)),
                None => by_user.push((*user, vec![(*app, text)])),
            }
        }
        for (user, list) in &by_user {
            write_launch_options(&self.root, *user, list);
        }
        for (user, list) in &self.shortcuts {
            write_shortcuts(&self.root, *user, list);
        }
        if !self.appinfo.is_empty() {
            write_appinfo(&self.root, &self.appinfo);
        }
        for name in &self.custom_proton {
            write_custom_proton(&self.root, name);
        }
        self
    }

    fn write_libraryfolders(&self) {
        let mut text = String::from("\"libraryfolders\"\n{\n");
        for (index, library) in self.libraries.iter().enumerate() {
            text.push_str(&format!(
                "\t\"{index}\"\n\t{{\n\t\t\"path\"\t\t{}\n\t\t\"label\"\t\t\"\"\n\t\t\"apps\"\n\t\t{{\n",
                vdf_quoted(&library.to_string_lossy())
            ));
            for game in self.games.iter().filter(|g| g.library == index) {
                text.push_str(&format!("\t\t\t\"{}\"\t\t\"1000000\"\n", game.app_id));
            }
            text.push_str("\t\t}\n\t}\n");
        }
        text.push_str("}\n");
        write(self.root.join("steamapps/libraryfolders.vdf"), text);
    }

    fn write_game(&self, game: &GameSpec) {
        let library = self.libraries.get(game.library).unwrap_or(&self.root);
        let dir = library
            .join("steamapps")
            .join("common")
            .join(&game.install_dir);
        mkdir(&dir);
        let imports: Vec<&str> = game.imports.iter().map(String::as_str).collect();
        let delay: Vec<&str> = game.delay_imports.iter().map(String::as_str).collect();
        write(
            dir.join(&game.exe),
            pe_exe(&imports, &delay, game.exe_padding),
        );
        for (relative, bytes) in &game.files {
            write(dir.join(relative), bytes);
        }
        for folder in &game.anticheat {
            mkdir(dir.join(folder));
        }
        write_manifest(library, game.app_id, &game.name, &game.install_dir);
    }

    /// The Steam root of `scaler-assistant`'s `make_steam`: 100 FsrGame (Unreal layout, FSR 3.1
    /// DLLs plus DLSS plugin), 200 DlssGame (DLSS, own `dxgi.dll`, Easy Anti-Cheat, launch
    /// option `-dx12 %command% -skipintro` for user 12345) and 300 PlainGame.
    pub fn standard(root: impl Into<PathBuf>) -> Self {
        let mut steam = Self::new(root);
        steam
            .add_game(
                GameSpec::new(100, "FsrGame")
                    .exe("Game/Binaries/Win64/Game-Win64-Shipping.exe")
                    .padding(2000)
                    .dll(
                        "Game/Binaries/Win64/amd_fidelityfx_upscaler_dx12.dll",
                        &["ffxCreateContext", "game", "FSR"],
                    )
                    .dll(
                        "Game/Binaries/Win64/amd_fidelityfx_dx12.dll",
                        &["ffxCreateContext", "game", "loader"],
                    )
                    .file("FsrGame.exe", b"MZ".to_vec())
                    .dll(
                        "Engine/Plugins/DLSS/Binaries/nvngx_dlss.dll",
                        &["NVIDIA", "DLSS"],
                    ),
            )
            .add_game(
                GameSpec::new(200, "DlssGame")
                    .exe("bin/game.exe")
                    .padding(2000)
                    .dll("bin/nvngx_dlss.dll", &["NVIDIA", "DLSS"])
                    .own_dxgi("bin")
                    .anticheat("EasyAntiCheat"),
            )
            .add_game(GameSpec::new(300, "PlainGame").exe("plain.exe"))
            .launch_option(12345, 200, "-dx12 %command% -skipintro");
        steam
    }
}
