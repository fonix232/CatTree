// SPDX-License-Identifier: GPL-3.0-or-later
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    env, fs, io,
    path::{Path, PathBuf},
};

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    PackagedLauncher,
    Direct,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Title {
    pub name: Option<String>,
    pub artwork: Option<PathBuf>,
    pub args: Vec<String>,
}

#[derive(Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub game_dirs: Vec<PathBuf>,
    pub runner: PathBuf,
    pub emulator: PathBuf,
    pub launch_mode: Mode,
    pub screen: [u32; 2],
    pub game_args: Vec<String>,
    pub titles: BTreeMap<String, Title>,
    pub trophy_root: PathBuf,
    pub user_id: u32,
    pub runtime_dir: Option<PathBuf>,
    pub import_kyty_settings: bool,
    pub kyty_settings_path: Option<PathBuf>,
    pub kyty_launcher_dir: Option<PathBuf>,
    pub title_music: bool,
    pub title_music_volume: u8,
    pub options_dir: PathBuf,
    pub offload_menu: Option<bool>,
}
impl Default for Config {
    fn default() -> Self {
        let share = xdg("XDG_DATA_HOME", ".local/share");
        Self {
            game_dirs: vec![expand(Path::new("~/Games/PS5"))],
            runner: "/usr/bin/kytyps5-run".into(),
            emulator: "/usr/lib/kytyps5-native/kyty_emulator".into(),
            launch_mode: Mode::PackagedLauncher,
            screen: [3440, 1440],
            game_args: vec![],
            titles: BTreeMap::new(),
            trophy_root: share.join("KytyPS5-Native/package"),
            user_id: 1000,
            runtime_dir: None,
            import_kyty_settings: true,
            kyty_settings_path: None,
            kyty_launcher_dir: None,
            title_music: true,
            title_music_volume: 30,
            offload_menu: None,
            options_dir: xdg("XDG_CONFIG_HOME", ".config").join("cattree/games"),
        }
    }
}
pub fn xdg(var: &str, fallback: &str) -> PathBuf {
    env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default()
                .join(fallback)
        })
}
fn expand(p: &Path) -> PathBuf {
    if let Ok(rest) = p.strip_prefix("~") {
        return env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(rest);
    }
    p.into()
}
pub fn read_config() -> Result<Config, Box<dyn std::error::Error>> {
    let explicit = env::var_os("CATTREE_CONFIG").or_else(|| env::var_os("KYTY_HOME_CONFIG"));
    let xdg = xdg("XDG_CONFIG_HOME", ".config");
    let new_path = xdg.join("cattree/config.json");
    let legacy = xdg.join("kyty-home/config.json");
    let path = explicit.as_ref().map(PathBuf::from).unwrap_or_else(|| {
        if !new_path.exists() && legacy.is_file() {
            legacy
        } else {
            new_path
        }
    });
    let mut cfg: Config = match fs::read(&path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound && explicit.is_none() => Config::default(),
        Err(e) => return Err(e.into()),
    };
    for item in &mut cfg.game_dirs {
        *item = expand(item);
    }
    cfg.options_dir = expand(&cfg.options_dir);
    if !cfg.options_dir.is_absolute() {
        cfg.options_dir = env::current_dir()?.join(&cfg.options_dir);
    }
    cfg.runner = expand(&cfg.runner);
    cfg.emulator = expand(&cfg.emulator);
    cfg.trophy_root = expand(&cfg.trophy_root);
    cfg.runtime_dir = cfg.runtime_dir.map(|p| expand(&p));
    cfg.kyty_settings_path = cfg.kyty_settings_path.map(|p| expand(&p));
    cfg.kyty_launcher_dir = cfg.kyty_launcher_dir.map(|p| expand(&p));
    for item in cfg.titles.values_mut() {
        item.artwork = item.artwork.take().map(|p| expand(&p));
    }
    if cfg.title_music_volume > 100 {
        return Err("title_music_volume must be 0–100".into());
    }
    if cfg.screen.contains(&0) {
        return Err("screen dimensions must be positive".into());
    }
    Ok(cfg)
}
