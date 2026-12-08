// SPDX-License-Identifier: GPL-3.0-or-later
// Read only the QSettings INI layout used by the Linux Kyty launcher.
use crate::config::{Config, Mode, xdg};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

type Fields = BTreeMap<String, String>;
const MAX_INI: u64 = 8 * 1024 * 1024;

#[derive(Default)]
pub struct Settings {
    pub source: Option<PathBuf>,
    global: Fields,
    launcher: Fields,
    addons: Fields,
    games: BTreeMap<u32, Fields>,
    launcher_dir: PathBuf,
}
fn invalid(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}
fn read_ini(path: &Path) -> io::Result<Option<String>> {
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if !meta.is_file() || meta.len() > MAX_INI {
        return Err(invalid("settings must be a regular INI file under 8 MiB"));
    }
    let mut data = String::new();
    fs::File::open(path)?
        .take(MAX_INI + 1)
        .read_to_string(&mut data)?;
    if data.len() as u64 > MAX_INI {
        return Err(invalid("settings file is too large"));
    }
    Ok(Some(data))
}
impl Settings {
    pub fn load(cfg: &Config) -> io::Result<Self> {
        let launcher_dir = cfg
            .kyty_launcher_dir
            .clone()
            .unwrap_or_else(|| match cfg.launch_mode {
                Mode::PackagedLauncher => {
                    xdg("XDG_DATA_HOME", ".local/share").join("KytyPS5-Native/package")
                }
                Mode::Direct => cfg.emulator.parent().unwrap_or(Path::new(".")).into(),
            });
        if !cfg.import_kyty_settings {
            return Ok(Self::default());
        }
        let system_config = xdg("XDG_CONFIG_HOME", ".config").join("Kyty/Kyty.ini");
        let candidates = cfg
            .kyty_settings_path
            .clone()
            .map(|p| vec![p])
            .unwrap_or_else(|| vec![launcher_dir.join("Kyty.ini"), system_config]);
        for file in candidates {
            match read_ini(&file) {
                Ok(Some(data)) => {
                    let mut settings = Self::parse(&data)
                        .map_err(|e| invalid(format!("{}: {e}", file.display())))?;
                    settings.launcher_dir = launcher_dir;
                    settings.source = Some(file);
                    return Ok(settings);
                }
                Ok(None) if cfg.kyty_settings_path.is_none() => {}
                Ok(None) => {
                    return Err(io::Error::new(
                        io::ErrorKind::NotFound,
                        format!("Kyty settings not found: {}", file.display()),
                    ));
                }
                Err(e) => return Err(io::Error::new(e.kind(), format!("{}: {e}", file.display()))),
            }
        }
        Ok(Self {
            launcher_dir,
            ..Self::default()
        })
    }
    fn parse(input: &str) -> io::Result<Self> {
        let mut p = Self::default();
        let mut section = "";
        let mut seen = false;
        for line in input.trim_start_matches('\u{feff}').lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with(['#', ';']) {
                continue;
            }
            if let Some(s) = line
                .strip_prefix('[')
                .and_then(|s| s.split_once(']'))
                .map(|x| x.0)
            {
                section = s;
                seen = true;
                continue;
            }
            if !matches!(
                section,
                "GlobalConfiguration" | "Launcher" | "GameConfigurations" | "AdditionalContent"
            ) {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                return Err(invalid("malformed setting in a Kyty INI section"));
            };
            let k = k.trim().replace('\\', "/");
            let v = v.trim().to_owned();
            match section {
                "GlobalConfiguration" => {
                    p.global.insert(k, v);
                }
                "Launcher" => {
                    p.launcher.insert(k, v);
                }
                "AdditionalContent" => {
                    p.addons.insert(k, v);
                }
                "GameConfigurations" if k != "size" => {
                    if let Some((index, key)) = k.split_once('/')
                        && let Ok(index) = index.parse::<u32>()
                    {
                        p.games.entry(index).or_default().insert(key.to_owned(), v);
                    }
                }
                _ => {}
            }
        }
        if !seen && !input.trim().is_empty() {
            return Err(invalid("not a Kyty settings INI file"));
        }
        Ok(p)
    }
    pub fn dirs(&self) -> Vec<PathBuf> {
        let mut dirs = values(self.launcher.get("game_dirs"));
        if dirs.is_empty() {
            dirs = values(self.launcher.get("game_dir"));
        }
        dirs.into_iter()
            .map(|s| resolve(&self.launcher_dir, &s))
            .collect()
    }
    pub fn profiles(&self, roots: &[PathBuf]) -> Profiles<'_> {
        let roots = self
            .dirs()
            .iter()
            .chain(roots)
            .map(|root| fs::canonicalize(root).unwrap_or_else(|_| root.to_owned()))
            .collect();
        let mut result = Profiles {
            absolute: BTreeMap::new(),
            relative: BTreeMap::new(),
            roots,
            global: &self.global,
        };
        for (&index, profile) in &self.games {
            let Some(value) = scalar(profile, "game_path").or_else(|| scalar(profile, "basedir"))
            else {
                continue;
            };
            let candidate = PathBuf::from(value);
            if candidate.is_absolute() {
                let path = fs::canonicalize(&candidate).unwrap_or(candidate);
                result.absolute.entry(path).or_insert((index, profile));
            } else {
                result.relative.entry(candidate).or_insert((index, profile));
            }
        }
        result
    }
    pub fn apply(&self, cfg: &Config, path: &Path, id: &str) -> io::Result<Vec<OsString>> {
        let profiles = self.profiles(&cfg.game_dirs);
        let profile = profiles.profile(path);
        let mut args = Vec::<OsString>::new();
        let mut selected = path.to_owned();
        if let Some(raw) = profiles
            .custom(path)
            .and_then(|p| scalar(p, "elf"))
            .filter(|_| path.is_dir())
        {
            let elf = Path::new(&raw);
            let candidate = path.join(elf);
            if !candidate.is_file() {
                return Err(invalid(format!(
                    "Kyty's configured executable is missing: {}",
                    candidate.display()
                )));
            }
            selected = candidate;
        }
        args.push("--game".into());
        args.push(selected.into_os_string());
        let res = profile.and_then(|p| scalar(p, "screen_resolution"));
        let [w, h] = if let Some(r) = res {
            dimensions(&r).ok_or_else(|| invalid(format!("invalid Kyty resolution: {r}")))?
        } else {
            cfg.screen
        };
        pair(&mut args, "--screen-width", w.to_string());
        pair(&mut args, "--screen-height", h.to_string());
        pair(
            &mut args,
            "--user-id",
            profiles.user_id(cfg, path).to_string(),
        );
        if let Some(p) = profile {
            for &(k, flag) in FLAGS {
                if let Some(value) = scalar(p, k) {
                    match value.to_ascii_lowercase().as_str() {
                        "true" | "1" => args.push(flag.into()),
                        "false" | "0" => {}
                        _ => return Err(invalid(format!("invalid Kyty boolean for {k}"))),
                    }
                }
            }
            if scalar(p, "trophy_enabled").is_some() && !enabled(p, "trophy_enabled") {
                args.push("--no-trophy-notifications".into());
            }
            for &(k, flag) in OPTIONS {
                if let Some(v) = scalar(p, k) {
                    pair(&mut args, flag, v);
                }
            }
            if let Some(gpu) = scalar(p, "gpu_index").and_then(|s| s.parse::<u32>().ok()) {
                pair(&mut args, "--gpu", gpu.to_string());
            }
            if enabled(p, "pro_enabled")
                && let Some(v) = scalar(p, "pssr_upscaler")
            {
                let folder = match v.as_str() {
                    "DLSS" => Some(("dlss_folder", "--dlss-folder")),
                    "FSR" => Some(("fsr_folder", "--fsr-folder")),
                    _ => None,
                };
                pair(&mut args, "--pssr-upscaler", v);
                if let Some((key, flag)) = folder
                    && let Some(v) = scalar(p, key)
                {
                    pair(&mut args, flag, v);
                }
            }
        } else {
            args.push("--fullscreen".into());
        }
        for (key, flag) in [
            ("controller_color", "--controller-color"),
            ("controller_speaker_volume", "--controller-volume"),
            ("controller_vibration_intensity", "--controller-vibration"),
            ("controller_keyboard_player", "--keyboard-player"),
        ] {
            if let Some(v) = scalar(&self.global, key) {
                pair(&mut args, flag, v);
            }
        }
        for binding in values(self.global.get("host_input_mapping")) {
            pair(&mut args, "--keymap", binding);
        }
        if let Some(v) = scalar(&self.launcher, "addons_dir") {
            args.push("--addcont-dir".into());
            args.push(resolve(&self.launcher_dir, &v).into_os_string());
        }
        let id = id.trim().to_ascii_uppercase();
        for addon in values(self.addons.get(&id)) {
            pair(&mut args, "--addcont", addon);
        }
        if cfg.import_kyty_settings
            && id.len() == 9
            && id.starts_with("PPSA")
            && id[4..].bytes().all(|b| b.is_ascii_digit())
        {
            let patch = self
                .launcher_dir
                .join("_Patches")
                .join(format!("{id}.json"));
            if patch.is_file()
                && !cfg
                    .game_args
                    .iter()
                    .chain(cfg.titles.get(&id).into_iter().flat_map(|t| &t.args))
                    .any(|arg| arg == "--game-patch")
            {
                args.push("--game-patch".into());
                args.push(patch.into_os_string());
            }
        }
        Ok(args)
    }
}
pub struct Profiles<'a> {
    absolute: BTreeMap<PathBuf, (u32, &'a Fields)>,
    relative: BTreeMap<PathBuf, (u32, &'a Fields)>,
    roots: BTreeSet<PathBuf>,
    global: &'a Fields,
}
impl<'a> Profiles<'a> {
    fn custom(&self, path: &Path) -> Option<&'a Fields> {
        self.absolute
            .get(path)
            .map(|&(_, fields)| fields)
            .or_else(|| {
                self.roots
                    .iter()
                    .filter_map(|root| self.relative.get(path.strip_prefix(root).ok()?))
                    .min_by_key(|(index, _)| *index)
                    .map(|&(_, fields)| fields)
            })
    }
    fn profile(&self, path: &Path) -> Option<&'a Fields> {
        self.custom(path)
            .or_else(|| (!self.global.is_empty()).then_some(self.global))
    }
    pub fn user_id(&self, cfg: &Config, path: &Path) -> u32 {
        self.profile(path)
            .and_then(|p| scalar(p, "user_id"))
            .and_then(|s| s.parse().ok())
            .unwrap_or(cfg.user_id)
    }
    pub(crate) fn console_language(&self, path: &Path) -> usize {
        self.profile(path)
            .and_then(|p| scalar(p, "console_language"))
            .and_then(|s| s.parse().ok())
            .unwrap_or(1)
    }
}

fn resolve(base: &Path, text: &str) -> PathBuf {
    let p = Path::new(text);
    if p.is_absolute() {
        p.into()
    } else {
        base.join(p)
    }
}
fn pair(out: &mut Vec<OsString>, flag: &str, v: String) {
    out.push(flag.into());
    out.push(v.into());
}
fn dimensions(s: &str) -> Option<[u32; 2]> {
    let s = s.trim().trim_start_matches('R');
    let (w, h) = s.split_once(['x', 'X'])?;
    let dims = [w.trim().parse().ok()?, h.trim().parse().ok()?];
    dims.iter()
        .all(|d| (320..=16384).contains(d))
        .then_some(dims)
}
fn enabled(map: &Fields, key: &str) -> bool {
    scalar(map, key).is_some_and(|s| s.eq_ignore_ascii_case("true") || s == "1")
}
fn scalar(map: &Fields, key: &str) -> Option<String> {
    values(map.get(key)).into_iter().next()
}
// Decode QSettings' quoted string lists and common Qt INI escapes. Do not deserialize binary QVariant objects.
fn values(raw: Option<&String>) -> Vec<String> {
    let Some(raw) = raw else {
        return vec![];
    };
    let mut output = vec![];
    let mut s = String::new();
    let mut quoted = false;

    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                quoted = !quoted;
            }
            ';' if !quoted => break,
            ',' if !quoted => {
                output.push(std::mem::take(&mut s));
            }
            '\\' => match chars.next() {
                Some('n') => s.push('\n'),
                Some('r') => s.push('\r'),
                Some('t') => s.push('\t'),
                Some('x') => {
                    let mut h = String::new();
                    while h.len() < 4 && chars.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
                        h.push(chars.next().unwrap());
                    }
                    if let Some(c) = u32::from_str_radix(&h, 16).ok().and_then(char::from_u32) {
                        s.push(c);
                    }
                }
                Some(c) => s.push(c),
                None => s.push('\\'),
            },
            c => s.push(c),
        }
    }
    output.push(s);
    output
        .into_iter()
        .filter_map(|s| {
            let v = s.trim();
            if v.is_empty() || v.contains('\0') {
                return None;
            }
            if let Some(unescaped) = v.strip_prefix("@@") {
                return Some(format!("@{unescaped}"));
            }
            if let Some(v) = v.strip_prefix("@String(").and_then(|s| s.strip_suffix(')')) {
                return Some(v.into());
            }
            (!v.starts_with('@')).then(|| v.to_owned())
        })
        .collect()
}

const FLAGS: &[(&str, &str)] = &[
    ("fullscreen_enabled", "--fullscreen"),
    ("hdr_enabled", "--hdr"),
    ("hide_cursor_enabled", "--hide-cursor"),
    ("stretch_enabled", "--stretch"),
    ("readback_linear_images", "--readback-linear-images"),
    ("readback_tiled_images", "--readback-tiled-images"),
    ("readback_storage_images", "--readback-storage-images"),
    ("sync_raw_image_buffers", "--sync-raw-image-buffers"),
    ("perf_overlay_enabled", "--perf-overlay"),
    ("skip_notice_screen", "--skip-notice-screen"),
    ("network_connected", "--network-connected"),
    ("psn_emulation_enabled", "--emulate-psn"),
    ("tessellation_enabled", "--tessellation"),
    ("occlusion_queries_enabled", "--occlusion-queries"),
    ("relaxed_shader_float", "--relaxed-shader-float"),
    ("native_rt", "--native-rt"),
    ("shader_cache_enabled", "--shader-cache"),
    ("vulkan_validation_enabled", "--vulkan-validation"),
    ("shader_validation_enabled", "--shader-validation"),
    ("command_buffer_dump_enabled", "--command-buffer-dump"),
    ("profiler_enabled", "--profile"),
    ("pro_enabled", "--trinity"),
    ("amd_cpu_enabled", "--amd-cpu"),
    ("guest_tsc_enabled", "--guest-tsc"),
    ("renderdoc_enabled", "--rd"),
];
// Keep the operands the stock profile importer emits intact during an Options rewrite.
pub(crate) fn takes_value(flag: &str) -> bool {
    OPTIONS.iter().any(|&(_, name)| name == flag)
        || matches!(
            flag,
            "--game"
                | "--screen-width"
                | "--screen-height"
                | "--user-id"
                | "--gpu"
                | "--controller-color"
                | "--controller-volume"
                | "--controller-vibration"
                | "--keyboard-player"
                | "--keymap"
                | "--addcont-dir"
                | "--addcont"
                | "--pssr-upscaler"
                | "--dlss-folder"
                | "--fsr-folder"
                | "--game-patch"
        )
}
const OPTIONS: &[(&str, &str)] = &[
    ("user_name", "--user-name"),
    ("audio_input_device", "--mic"),
    ("present_mode", "--present-mode"),
    ("flush_draws", "--flush-draws"),
    ("trophy_duration_seconds", "--trophy-duration"),
    ("vblank_frequency", "--vblank-frequency"),
    ("console_language", "--console-language"),
    ("shader_optimization_type", "--shader-optimization-type"),
    ("shader_log_direction", "--shader-log-direction"),
    ("shader_log_folder", "--shader-log-folder"),
    ("command_buffer_dump_folder", "--command-buffer-dump-folder"),
    ("printf_direction", "--printf-direction"),
    ("printf_output_file", "--printf-output-file"),
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qsettings_strings_and_groups() {
        let text = r#"
[Launcher]
game_dirs="/games/PS5, Europe", /games/other
[GlobalConfiguration]
controller_color=#aabbcc
host_input_mapping=first\x3d"2", "second,part"
[AdditionalContent]
PPSA12345=1234, 5678
[GameConfigurations]
size=1
1\game_path="/games/PS5, Europe/Game"
1\screen_resolution=R3440X1440
"#;
        let s = Settings::parse(text).unwrap();
        assert_eq!(
            s.dirs(),
            [
                PathBuf::from("/games/PS5, Europe"),
                PathBuf::from("/games/other")
            ]
        );
        assert_eq!(scalar(&s.global, "controller_color").unwrap(), "#aabbcc");
        assert_eq!(
            values(s.global.get("host_input_mapping")),
            ["first=2", "second,part"]
        );
        assert_eq!(
            s.profiles(&[])
                .custom(Path::new("/games/PS5, Europe/Game"))
                .and_then(|p| scalar(p, "screen_resolution"))
                .as_deref(),
            Some("R3440X1440")
        );
    }

    #[test]
    fn absolute_profile_precedes_a_legacy_alias() {
        let saved = Settings::parse(
            r#"
[Launcher]
game_dirs=/games
[GameConfigurations]
1\game_path=A Title
1\user_id=10
2\game_path=/games/A Title
2\user_id=20
"#,
        )
        .unwrap();
        let indexed = saved.profiles(&[]);
        assert_eq!(
            indexed.user_id(&Config::default(), Path::new("/games/A Title")),
            20
        );
    }

    #[test]
    fn packaged_runner_keeps_per_game_false_values_and_local_patch() {
        let root = std::env::temp_dir().join(format!("kyty-home-ini-test-{}", std::process::id()));
        let game = root.join("My PS5 Games").join("A Title");
        let package = root.join("Portable Kyty");
        fs::create_dir_all(game.join("sce_sys")).unwrap();
        fs::create_dir_all(package.join("_Patches")).unwrap();
        fs::write(game.join("eboot.bin"), []).unwrap();
        fs::write(
            game.join("sce_sys/param.json"),
            r#"{"titleId":"PPSA12345"}"#,
        )
        .unwrap();
        let patch = package.join("_Patches/PPSA12345.json");
        fs::write(&patch, b"{}").unwrap();
        let ini = package.join("Kyty.ini");
        let data = r#"
[GlobalConfiguration]
screen_resolution=1920x1080
fullscreen_enabled=false
readback_linear_images=true
readback_tiled_images=true
readback_storage_images=true
user_id=1000
present_mode=Mailbox
controller_speaker_volume=35
[GameConfigurations]
size=1
1\game_path=A Title
1\screen_resolution=R3440X1440
1\fullscreen_enabled=true
1\stretch_enabled=true
1\readback_linear_images=false
1\readback_tiled_images=false
1\readback_storage_images=false
1\perf_overlay_enabled=true
1\user_id=1004
1\present_mode=Fifo
"#;
        fs::write(&ini, data).unwrap();
        let mut cfg = Config {
            kyty_launcher_dir: Some(package),
            game_dirs: vec![root.join("My PS5 Games")],
            ..Config::default()
        };
        let launch = crate::library::inspect(&game).unwrap();
        let c = crate::library::command(&cfg, &launch).unwrap();
        let args = c.args().collect::<Vec<_>>();
        assert_eq!(&args[1..4], &["--launcher", "--", "--game"]);
        assert!(args.windows(2).any(|a| a == ["--screen-width", "3440"]));
        assert!(args.windows(2).any(|a| a == ["--screen-height", "1440"]));
        assert!(args.windows(2).any(|a| a == ["--user-id", "1004"]));
        assert!(args.windows(2).any(|a| a == ["--controller-volume", "35"]));
        assert!(args.windows(2).any(|a| a == ["--present-mode", "Fifo"]));
        assert!(args.contains(&std::ffi::OsStr::new("--fullscreen")));
        assert!(args.contains(&std::ffi::OsStr::new("--stretch")));
        assert!(args.contains(&std::ffi::OsStr::new("--perf-overlay")));
        assert!(
            !args
                .iter()
                .any(|s| s.to_string_lossy().starts_with("--readback-"))
        );
        assert!(
            args.windows(2)
                .any(|a| a[0] == "--game-patch" && a[1] == patch)
        );
        assert_eq!(fs::read_to_string(&ini).unwrap(), data);
        let other = root.join("Other");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("eboot.bin"), []).unwrap();
        let c = crate::library::command(&cfg, &crate::library::inspect(&other).unwrap()).unwrap();
        let args = c.args().collect::<Vec<_>>();
        assert!(args.contains(&std::ffi::OsStr::new("--readback-linear-images")));
        assert!(!args.contains(&std::ffi::OsStr::new("--fullscreen")));
        cfg.game_args = vec!["--game-patch".into(), "/custom/wide.json".into()];
        let c = crate::library::command(&cfg, &launch).unwrap();
        assert_eq!(c.args().filter(|v| *v == "--game-patch").count(), 1);
        cfg.kyty_settings_path = Some(root.join("missing.ini"));
        assert!(crate::library::command(&cfg, &launch).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
