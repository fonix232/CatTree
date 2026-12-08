// SPDX-License-Identifier: GPL-3.0-or-later
#[cfg(test)]
use crate::config::Title;
use crate::config::{Config, Mode};
use crate::{
    game_options::{self, OptionsView},
    kyty_settings::Settings,
};
use cattree_core::{Game, Launch, Overrides};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn archive(p: &Path) -> bool {
    p.is_file()
        && p.extension()
            .and_then(|x| x.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("zar"))
}
pub fn playable(p: &Path) -> bool {
    archive(p) || (p.is_dir() && p.join("eboot.bin").is_file())
}
fn bounded_read(p: &Path) -> Option<Vec<u8>> {
    const MAX: u64 = 1024 * 1024;
    if !p.is_file() || fs::metadata(p).ok()?.len() > MAX {
        return None;
    }
    let mut result = vec![];
    fs::File::open(p)
        .ok()?
        .take(MAX + 1)
        .read_to_end(&mut result)
        .ok()?;
    (result.len() as u64 <= MAX).then_some(result)
}
fn read_meta(p: &Path) -> serde_json::Value {
    // No decompression or per-archive subprocess during cold start.
    bounded_read(&p.join("sce_sys/param.json"))
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 120
        && id
            .bytes()
            .all(|x| x.is_ascii_alphanumeric() || x == b'-' || x == b'_')
}
fn trophy_counts(cfg: &Config, id: &str, user_id: u32) -> Vec<(u32, usize)> {
    if !valid_id(id) {
        return vec![];
    }
    let prefix = format!("trophies_{user_id}_");
    let mut counts = BTreeMap::new();
    if let Ok(items) = fs::read_dir(cfg.trophy_root.join("_Trophies").join(id)) {
        for item in items.flatten() {
            let name = item.file_name();
            let Some(service) = name
                .to_str()
                .and_then(|s| s.strip_prefix(&prefix))
                .and_then(|s| s.strip_suffix(".json"))
                .and_then(|s| s.parse::<u32>().ok())
            else {
                continue;
            };
            if let Some(bytes) = bounded_read(&item.path())
                && let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes)
                && let Some(ids) = v.get("unlockedTrophies").and_then(|v| v.as_array())
            {
                let unique = ids
                    .iter()
                    .filter_map(|x| x.as_u64().or_else(|| x.as_str()?.parse().ok()))
                    .filter(|&id| id <= i32::MAX as u64)
                    .collect::<BTreeSet<_>>();
                counts.insert(service, unique.len());
            }
        }
    }
    counts.into_iter().collect()
}
fn walk(path: &Path, depth: u8, paths: &mut BTreeSet<PathBuf>, budget: &mut usize) {
    if paths.len() >= 512 || *budget == 0 {
        return;
    }
    *budget -= 1;
    if playable(path) {
        if let Ok(p) = fs::canonicalize(path)
            && p.to_str().is_some()
        {
            paths.insert(p);
        }
        return;
    }
    if depth == 0 || !path.is_dir() {
        return;
    }
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten().take(2048) {
            let Ok(ty) = entry.file_type() else {
                continue;
            };
            if ty.is_symlink() {
                continue;
            }
            walk(&entry.path(), depth - 1, paths, budget);
            if *budget == 0 || paths.len() >= 512 {
                break;
            }
        }
    }
}
fn package_title_id(stem: &str) -> Option<&str> {
    let (issuer, content) = stem.split_once('-')?;
    let issuer = issuer.as_bytes();
    if issuer.len() != 6
        || !issuer[..2].iter().all(u8::is_ascii_alphabetic)
        || !issuer[2..].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let (id, tail) = content.split_once("_00-")?;
    let digits = id.get(4..)?;
    (id.get(..4)?.eq_ignore_ascii_case("PPSA")
        && digits.len() == 5
        && digits.bytes().all(|b| b.is_ascii_digit())
        && !tail.is_empty())
    .then_some(id)
}

fn nonblank(title: &serde_json::Value) -> Option<&str> {
    title.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn locale_name(meta: &serde_json::Value) -> Option<&str> {
    let localized = &meta["localizedParameters"];
    localized["defaultLanguage"]
        .as_str()
        .and_then(|lang| nonblank(&localized[lang]["titleName"]))
        .or_else(|| nonblank(&localized["en-US"]["titleName"]))
        .or_else(|| nonblank(&meta["titleName"]))
        .or_else(|| {
            localized
                .as_object()?
                .values()
                .find_map(|entry| nonblank(&entry["titleName"]))
        })
}

fn title_id(path: &Path, meta: &serde_json::Value) -> String {
    let stem = path
        .file_stem()
        .and_then(|x| x.to_str())
        .unwrap_or("Unknown game");
    if let Some(id) = meta["titleId"].as_str().filter(|s| valid_id(s)) {
        return id.to_owned();
    }
    if let Some(id) = package_title_id(stem) {
        return id.to_ascii_uppercase();
    }
    if let Some(prefix) = stem.get(..9) {
        let bytes = prefix.as_bytes();
        if bytes[..4].iter().all(u8::is_ascii_alphabetic)
            && bytes[4..].iter().all(u8::is_ascii_digit)
        {
            return prefix.to_owned();
        }
    }
    stem.to_owned()
}
pub fn inspect(path: &Path) -> io::Result<Launch> {
    let path = fs::canonicalize(path)?;
    let id = title_id(&path, &read_meta(&path));
    Ok(Launch {
        id,
        path,
        once: None,
    })
}
pub fn scan(cfg: &Config) -> Vec<Game> {
    let settings = Settings::load(cfg).unwrap_or_default(); // Play reports any file error before starting.
    let mut paths = BTreeSet::new();
    let mut budget = 16_384;
    for dir in cfg.game_dirs.iter().chain(&settings.dirs()) {
        walk(dir, 4, &mut paths, &mut budget);
    }
    let profiles = settings.profiles(&cfg.game_dirs);
    let mut games: Vec<_> = paths
        .into_iter()
        .map(|path| {
            let stem = path
                .file_stem()
                .and_then(|x| x.to_str())
                .unwrap_or("Unknown game");
            let meta = read_meta(&path);
            let id = title_id(&path, &meta);
            let name = cfg
                .titles
                .get(&id)
                .and_then(|x| x.name.clone())
                .or_else(|| locale_name(&meta).map(str::to_owned))
                .unwrap_or_else(|| stem.to_owned());
            let art = cfg
                .titles
                .get(&id)
                .and_then(|x| x.artwork.clone())
                .or_else(|| {
                    let candidate = if path.is_dir() {
                        path.join("sce_sys/icon0.png")
                    } else {
                        path.with_extension("png")
                    };
                    candidate.is_file().then_some(candidate)
                });
            let trophies = trophy_counts(cfg, &id, profiles.user_id(cfg, &path));
            Game {
                launch: Launch {
                    id,
                    path,
                    once: None,
                },
                name,
                art,
                trophies,
            }
        })
        .collect();
    games.sort_by_cached_key(|g| g.name.to_lowercase());
    games
}
// Only inspect archives on demand, never while painting the library.
fn archive_meta(
    cfg: &Config,
    game: &Path,
    stop: &std::sync::atomic::AtomicBool,
) -> Option<serde_json::Value> {
    let data =
        crate::title_media::asset(game, &cfg.emulator, "sce_sys/param.json", 1024 * 1024, stop)?;
    serde_json::from_slice(&data).ok()
}
pub struct TitleDetails {
    pub id: String,
    pub name: Option<String>,
    pub artwork: Option<PathBuf>,
    pub trophies: Vec<(u32, usize)>,
}

/// Resolve a visible archive's identity without opening archives during the scan.
pub fn title_details(
    cfg: &Config,
    launch: &Launch,
    stop: &std::sync::atomic::AtomicBool,
) -> Option<TitleDetails> {
    if !archive(&launch.path) {
        return None;
    }
    let meta = archive_meta(cfg, &launch.path, stop)?;
    if !meta.is_object() {
        return None;
    }
    let id = title_id(&launch.path, &meta);
    let primary = cfg.titles.get(&id);
    let fallback = cfg.titles.get(&launch.id);
    let settings = Settings::load(cfg).unwrap_or_default();
    let profiles = settings.profiles(&cfg.game_dirs);
    Some(TitleDetails {
        trophies: trophy_counts(cfg, &id, profiles.user_id(cfg, &launch.path)),
        id,
        name: primary
            .and_then(|t| t.name.clone())
            .or_else(|| fallback.and_then(|t| t.name.clone()))
            .or_else(|| locale_name(&meta).map(str::to_owned)),
        artwork: primary
            .and_then(|t| t.artwork.clone())
            .or_else(|| fallback.and_then(|t| t.artwork.clone())),
    })
}

fn base_args(
    cfg: &Config,
    launch: &Launch,
    path: &Path,
    metadata: bool,
    stop: &std::sync::atomic::AtomicBool,
) -> io::Result<(Vec<std::ffi::OsString>, serde_json::Value, Option<PathBuf>)> {
    if !playable(&launch.path) {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "game directory/eboot.bin or archive not found",
        ));
    }
    let settings = Settings::load(cfg)?;
    let meta = if path.is_dir() {
        if metadata {
            read_meta(path)
        } else {
            serde_json::Value::Null
        }
    } else if cfg.import_kyty_settings || metadata {
        archive_meta(cfg, path, stop).unwrap_or_default()
    } else {
        serde_json::Value::Null
    };
    let archive_id = (!path.is_dir() && cfg.import_kyty_settings)
        .then(|| meta["titleId"].as_str())
        .flatten()
        .filter(|id| valid_id(id))
        .map(str::to_ascii_uppercase);
    let id = archive_id.as_deref().unwrap_or(&launch.id);
    let mut args = settings.apply(cfg, path, id)?;
    args.extend(cfg.game_args.iter().map(std::ffi::OsString::from));
    if let Some(p) = cfg.titles.get(id).or_else(|| cfg.titles.get(&launch.id)) {
        args.extend(p.args.iter().map(std::ffi::OsString::from));
    }
    Ok((args, meta, settings.source))
}
fn patch_cwd(cfg: &Config) -> Option<&Path> {
    match cfg.launch_mode {
        Mode::Direct => cfg.runtime_dir.as_deref(),
        Mode::PackagedLauncher => cfg.kyty_launcher_dir.as_deref(),
    }
}
pub fn options_view(
    cfg: &Config,
    launch: &Launch,
    stop: &std::sync::atomic::AtomicBool,
) -> io::Result<(Overrides, OptionsView)> {
    let path = fs::canonicalize(&launch.path)?;
    let (args, meta, _) = base_args(cfg, launch, &path, true, stop)?;
    let mut view = OptionsView::new(&args, &meta, patch_cwd(cfg));
    let overrides = game_options::load(&cfg.options_dir, &path).unwrap_or_else(|e| {
        view.warning = Some(format!(
            "Saved options unreadable. Reset or Save to replace them: {e}"
        ));
        Overrides::default()
    });
    Ok((overrides, view))
}

pub struct RunningLaunch {
    child: std::process::Child,
    _patch: Option<game_options::TemporaryPatch>,
}
impl RunningLaunch {
    pub fn try_wait(&mut self) -> io::Result<Option<std::process::ExitStatus>> {
        self.child.try_wait()
    }
}
pub struct PreparedLaunch {
    command: Command,
    _patch: Option<game_options::TemporaryPatch>,
}
impl PreparedLaunch {
    pub fn args(&self) -> impl Iterator<Item = &std::ffi::OsStr> {
        self.command.get_args()
    }
    pub fn spawn(mut self) -> io::Result<RunningLaunch> {
        Ok(RunningLaunch {
            child: self.command.spawn()?,
            _patch: self._patch,
        })
    }
    pub fn run(mut self) -> io::Result<std::process::ExitStatus> {
        self.command.status()
    }
}
pub fn command(cfg: &Config, launch: &Launch) -> io::Result<PreparedLaunch> {
    build_command(cfg, launch, true).map(|(command, _)| command)
}
pub fn preview_command(cfg: &Config, launch: &Launch) -> io::Result<(Command, Option<PathBuf>)> {
    let (launch, imported) = build_command(cfg, launch, false)?;
    Ok((launch.command, imported))
}

fn build_command(
    cfg: &Config,
    launch: &Launch,
    materialize: bool,
) -> io::Result<(PreparedLaunch, Option<PathBuf>)> {
    let canonical = fs::canonicalize(&launch.path)?;
    let overrides = match &launch.once {
        Some(o) => o.clone(),
        None => game_options::load(&cfg.options_dir, &canonical)?,
    };
    let (mut args, meta, imported) = base_args(
        cfg,
        launch,
        &canonical,
        overrides.cheats.is_some(),
        &std::sync::atomic::AtomicBool::new(false),
    )?;
    let patch = if overrides.cheats.is_some() {
        game_options::Catalog::read(&args, &meta, patch_cwd(cfg)).ok()
    } else {
        None
    };
    let generated = game_options::apply(
        &mut args,
        &overrides,
        patch.as_ref(),
        &cfg.options_dir,
        materialize,
    )?;
    let mut c = match cfg.launch_mode {
        Mode::PackagedLauncher => {
            let mut c = Command::new(&cfg.runner);
            c.arg(&canonical).args(["--launcher", "--"]);
            c
        }
        Mode::Direct => {
            let mut c = Command::new(&cfg.emulator);
            if let Some(dir) = &cfg.runtime_dir {
                c.current_dir(dir);
            }
            c
        }
    };
    c.args(args);
    // SDL video backend and display remain inherited, so Gamescope can select them.
    c.stdin(Stdio::null());
    Ok((
        PreparedLaunch {
            command: c,
            _patch: generated,
        },
        imported,
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visible_archive_reads_localized_title_and_cover_without_reading_whole_archive() {
        use std::{os::unix::fs::PermissionsExt, sync::atomic::AtomicBool};

        let dir =
            std::env::temp_dir().join(format!("cattree-archive-title-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let game = dir.join("EP1004-PPSA38500_00-SYNTHETICTEST-A0102.zar");
        fs::File::create(&game)
            .unwrap()
            .set_len(20 * 1024 * 1024 * 1024)
            .unwrap();
        fs::write(
            dir.join("param.json"),
            r#"{"titleId":"PPSA38500","localizedParameters":{"defaultLanguage":"pt-BR","pt-BR":{"titleName":"  Corrida Lunar  "}}}"#,
        )
        .unwrap();
        image::RgbaImage::from_pixel(32, 32, image::Rgba([2, 210, 110, 255]))
            .save(dir.join("embedded.png"))
            .unwrap();
        let emulator = dir.join("kyty-mock");
        fs::write(
            &emulator,
            r#"#!/bin/sh
set -eu
[ "$1" = --zar-cat ] && [ -f "$2" ] || exit 2
dir=${2%/*}
printf '%s\n' "$3" >> "$dir/calls"
case "$3" in
  sce_sys/param.json) cat "$dir/param.json" ;;
  sce_sys/icon0.png) cat "$dir/embedded.png" ;;
  *) exit 1 ;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(&emulator, fs::Permissions::from_mode(0o700)).unwrap();
        let mut cfg = Config {
            game_dirs: vec![dir.clone()],
            emulator: emulator.clone(),
            import_kyty_settings: false,
            trophy_root: dir.clone(),
            ..Config::default()
        };
        let games = scan(&cfg);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].launch.id, "PPSA38500");
        assert!(!dir.join("calls").exists(), "cold scan must not start Kyty");
        assert!(package_title_id("backup-EP1004-PPSA38500_00-SYNTHETICTEST").is_none());
        let flag = AtomicBool::new(false);
        let details = title_details(&cfg, &games[0].launch, &flag).unwrap();
        assert_eq!(details.id, "PPSA38500");
        assert_eq!(details.name.as_deref(), Some("Corrida Lunar"));
        let cover = crate::title_media::cover(&game, &emulator, &flag).unwrap();
        assert_eq!(*cover.get_pixel(0, 0), image::Rgba([2, 210, 110, 255]));
        assert_eq!(
            fs::read_to_string(dir.join("calls")).unwrap(),
            "sce_sys/param.json\nsce_sys/icon0.png\n",
        );
        cfg.titles.insert(
            "PPSA38500".into(),
            Title {
                name: Some("My override".into()),
                artwork: Some(dir.join("custom.png")),
                ..Title::default()
            },
        );
        let details = title_details(&cfg, &games[0].launch, &flag).unwrap();
        assert_eq!(details.name.as_deref(), Some("My override"));
        assert_eq!(details.artwork, Some(dir.join("custom.png")));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn another_localized_name_can_fill_an_absent_default() {
        let meta = serde_json::json!({
            "localizedParameters": {
                "defaultLanguage": "en-US",
                "en-US": { "titleName": " " },
                "ja-JP": { "titleName": "月面レース" },
            }
        });
        assert_eq!(locale_name(&meta), Some("月面レース"));
    }

    #[test]
    fn scan_and_launch_keep_identity_and_profile() {
        let dir = std::env::temp_dir().join(format!("kyty-home-test-{}", std::process::id()));
        let game = dir.join("My Game");
        let tr = dir.join("_Trophies/PPSA12345");
        fs::create_dir_all(game.join("sce_sys")).unwrap();
        fs::create_dir_all(&tr).unwrap();
        fs::write(game.join("eboot.bin"), []).unwrap();
        fs::write(
            game.join("sce_sys/param.json"),
            r#"{"titleId":"PPSA12345","localizedParameters":{"en-US":{"titleName":"Real Name"}}}"#,
        )
        .unwrap();
        fs::write(
            tr.join("trophies_1000_0.json"),
            r#"{"unlockedTrophies":[1,1,2]}"#,
        )
        .unwrap();
        fs::write(tr.join("trophies_2_0.json"), r#"{"unlockedTrophies":[3]}"#).unwrap();
        let mut cfg = Config {
            game_dirs: vec![dir.clone(), game.clone()],
            import_kyty_settings: false,
            trophy_root: dir.clone(),
            ..Config::default()
        };
        cfg.titles.insert(
            "PPSA12345".into(),
            Title {
                args: vec!["--perf-overlay".into()],
                ..Title::default()
            },
        );
        let list = scan(&cfg);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Real Name");
        assert_eq!(list[0].unlocked(), 2);
        let command = command(&cfg, &list[0].launch).unwrap();
        let args: Vec<_> = command.args().collect();
        assert_eq!(args[0], game);
        assert_eq!(&args[1..4], &["--launcher", "--", "--game"]);
        assert_eq!(args.last().unwrap(), &"--perf-overlay");
        fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod options_tests {
    use super::*;
    #[test]
    fn imported_patch_merge_preserves_only_compatible_choices() {
        use crate::game_options::{Catalog, ModKind};
        use serde_json::{Value, json};
        use std::sync::atomic::AtomicBool;

        let dir =
            std::env::temp_dir().join(format!("cattree-imported-patches-{}", std::process::id()));
        let game = dir.join("Game");
        let patch = dir.join("patch.json");
        let options_dir = dir.join("options");
        fs::create_dir_all(game.join("sce_sys")).unwrap();
        fs::write(game.join("eboot.bin"), []).unwrap();
        fs::write(
            game.join("sce_sys/param.json"),
            r#"{"titleId":"PPSA12345","contentVersion":"01.000.000"}"#,
        )
        .unwrap();

        // Synthetic records with the same shape as a local GoldHEN-style plan.
        let entry = |name, enabled, value| {
            json!({
                "name": name, "enabled": enabled,
                "memory": [{"offset": "0x1234", "off": "00", "on": value}],
            })
        };
        let widescreen = entry("21:9 ultrawide", false, "11");
        let frame_cap = entry("60 FPS", true, "22");
        let coins = entry("Max Coins", false, "33");
        let make_plan = |mods: Vec<Value>| {
            json!({
                "id":"PPSA12345", "version":"01.000.000", "process":"eboot.bin",
                "mods": mods,
            })
        };
        let write =
            |doc: &Value| fs::write(&patch, serde_json::to_vec_pretty(doc).unwrap()).unwrap();
        let original = make_plan(vec![widescreen.clone(), frame_cap.clone(), coins.clone()]);
        write(&original);

        let cfg = Config {
            options_dir: options_dir.clone(),
            import_kyty_settings: false,
            game_args: vec!["--game-patch".into(), patch.to_string_lossy().into()],
            ..Config::default()
        };
        let launch = inspect(&game).unwrap();
        let read = || -> (Overrides, Catalog) {
            let (options, view) = options_view(&cfg, &launch, &AtomicBool::new(false)).unwrap();
            (options, view.cheats.unwrap())
        };
        let (mut draft, initial) = read();
        assert_eq!(initial.kind(0), ModKind::Mod);
        assert_eq!(initial.kind(1), ModKind::Mod);
        assert_eq!(initial.kind(2), ModKind::Cheat);
        initial.set(&mut draft, 0, Some(true));
        initial.set(&mut draft, 1, Some(false));
        draft.screen = Some([3440, 1440]);
        draft.switches.insert(cattree_core::Switch::Stretch, true);

        // Legacy index-only profiles still migrate when they can prove the base
        // file is the one used to choose those indices.
        draft.cheats.as_mut().unwrap().identities.clear();
        let mut legacy = draft.clone();
        initial.set(&mut draft, 0, Some(true));
        assert_eq!(draft.cheats.as_ref().unwrap().identities.len(), 2);
        game_options::save(&options_dir, &launch.path, &draft).unwrap();

        let lives = entry("Infinite Lives", false, "44");
        let merged = make_plan(vec![
            lives.clone(),
            coins.clone(),
            frame_cap,
            widescreen.clone(),
        ]);
        write(&merged);
        let (mut draft, catalog) = read();
        assert!(catalog.stale(&legacy));
        assert_eq!(catalog.state(&legacy, 3), None);
        let mut legacy_launch = launch.clone();
        legacy_launch.once = Some(legacy.clone());
        assert!(
            !preview_command(&cfg, &legacy_launch)
                .unwrap()
                .0
                .get_args()
                .any(|arg| arg == "--game-patch")
        );
        assert!(catalog.discard_stale(&mut legacy));
        assert!(legacy.cheats.is_none());
        assert_eq!(legacy.screen, Some([3440, 1440]));
        assert_eq!(
            legacy.switches.get(&cattree_core::Switch::Stretch),
            Some(&true)
        );
        legacy_launch.once = Some(legacy);
        assert!(
            preview_command(&cfg, &legacy_launch)
                .unwrap()
                .0
                .get_args()
                .any(|arg| arg == patch.as_os_str())
        );

        assert!(!catalog.stale(&draft));
        assert_eq!(catalog.state(&draft, 2), Some(false));
        assert_eq!(catalog.state(&draft, 3), Some(true));
        // Toggling a newly imported cheat must not erase the existing mods.
        catalog.set(&mut draft, 0, Some(true));
        game_options::save(&options_dir, &launch.path, &draft).unwrap();

        let command = command(&cfg, &launch).unwrap();
        let generated = command
            .args()
            .skip_while(|v| *v != "--game-patch")
            .nth(1)
            .unwrap();
        let data: Value = serde_json::from_slice(&fs::read(generated).unwrap()).unwrap();
        assert_eq!(data["mods"][0]["enabled"], true);
        assert_eq!(data["mods"][1]["enabled"], false);
        assert_eq!(data["mods"][2]["enabled"], false);
        assert_eq!(data["mods"][3]["enabled"], true);
        assert_eq!(
            fs::read(&patch).unwrap(),
            serde_json::to_vec_pretty(&merged).unwrap()
        );
        drop(command);

        // A changed payload under the same name is not the selected patch, and
        // may not be auto-enabled even when the replacement defaults to on.
        let changed = make_plan(vec![
            entry("21:9 ultrawide", true, "99"),
            coins,
            lives.clone(),
        ]);
        write(&changed);
        let (draft, catalog) = read();
        assert!(catalog.stale(&draft));
        assert!(catalog.needs_review(&draft, 0));
        assert_eq!(catalog.state(&draft, 0), Some(false));
        assert_eq!(catalog.state(&draft, 2), Some(true));
        let mut reviewed = draft.clone();
        assert!(catalog.discard_stale(&mut reviewed));
        assert!(!catalog.stale(&reviewed));
        assert_eq!(catalog.state(&reviewed, 0), Some(false));
        assert_eq!(catalog.state(&reviewed, 2), Some(true));
        assert_eq!(reviewed.screen, Some([3440, 1440]));
        let command = super::command(&cfg, &launch).unwrap();
        let generated = command
            .args()
            .skip_while(|v| *v != "--game-patch")
            .nth(1)
            .unwrap();
        let data: Value = serde_json::from_slice(&fs::read(generated).unwrap()).unwrap();
        assert_eq!(data["mods"][0]["enabled"], false);
        assert_eq!(data["mods"][2]["enabled"], true);
        drop(command);

        // Upstream Replace actually removes the previous mod definitions.
        // The new compatible plan still launches; no removed mod is resurrected.
        write(&make_plan(vec![lives]));
        let command = super::command(&cfg, &launch).unwrap();
        let generated = command
            .args()
            .skip_while(|v| *v != "--game-patch")
            .nth(1)
            .unwrap();
        let data: Value = serde_json::from_slice(&fs::read(generated).unwrap()).unwrap();
        assert_eq!(data["mods"].as_array().unwrap().len(), 1);
        assert_eq!(data["mods"][0]["name"], "Infinite Lives");
        drop(command);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn options_merge_and_one_off_cheats_use_a_copy() {
        let dir = std::env::temp_dir().join(format!("cattree-options-{}", std::process::id()));
        let game = dir.join("Game");
        let patch = dir.join("patch.json");
        let options_dir = dir.join("options");
        fs::create_dir_all(game.join("sce_sys")).unwrap();
        fs::write(game.join("eboot.bin"), []).unwrap();
        fs::write(
            game.join("sce_sys/param.json"),
            r#"{"titleId":"PPSA12345","contentVersion":"01.000.000"}"#,
        )
        .unwrap();
        let original = r#"{"id":"PPSA12345","version":"01.000.000","process":"eboot.bin","mods":[{"name":"Wide","enabled":true,"memory":[]},{"name":"Other","enabled":false,"memory":[]}]}"#;
        fs::write(&patch, original).unwrap();
        let cfg = Config {
            options_dir: options_dir.clone(),
            import_kyty_settings: false,
            game_args: vec![
                "--stretch".into(),
                "--game-patch".into(),
                patch.to_string_lossy().into(),
            ],
            titles: BTreeMap::from([(
                "PPSA12345".into(),
                Title {
                    args: vec![
                        "--screen-width".into(),
                        "2560".into(),
                        "--readback-linear-images".into(),
                    ],
                    ..Default::default()
                },
            )]),
            ..Config::default()
        };
        let mut launch = inspect(&game).unwrap();
        let (mut draft, view) =
            options_view(&cfg, &launch, &std::sync::atomic::AtomicBool::new(false)).unwrap();
        assert_eq!(view.base_screen[0], 2560);
        assert!(view.base_switches[1]);
        let catalog = view.cheats.unwrap();
        catalog.set(&mut draft, 0, Some(false));
        catalog.set(&mut draft, 1, Some(true));
        draft.screen = Some([3440, 1440]);
        use cattree_core::Switch;
        draft.switches.insert(Switch::ReadbackLinear, false);
        draft.switches.insert(Switch::Stretch, false);
        launch.once = Some(draft.clone());
        let dry = preview_command(&cfg, &launch).unwrap().0;
        assert!(!options_dir.exists());
        let preview = dry
            .get_args()
            .skip_while(|p| *p != "--game-patch")
            .nth(1)
            .unwrap();
        assert!(!Path::new(preview).exists());
        let mut command = command(&cfg, &launch).unwrap();
        let argv: Vec<_> = command.args().map(std::ffi::OsStr::to_owned).collect();
        let generated =
            Path::new(&argv[argv.iter().position(|v| v == "--game-patch").unwrap() + 1]);
        assert!(generated.is_file());
        assert!(argv.windows(2).any(|a| a == ["--screen-width", "3440"]));
        assert_eq!(argv.iter().filter(|v| **v == "--screen-width").count(), 1);
        assert!(!argv.contains(&std::ffi::OsString::from("--readback-linear-images")));
        assert!(!argv.contains(&std::ffi::OsString::from("--stretch")));
        let applied: serde_json::Value =
            serde_json::from_slice(&fs::read(generated).unwrap()).unwrap();
        assert_eq!(applied["mods"][0]["enabled"], false);
        assert_eq!(applied["mods"][1]["enabled"], true);
        assert_eq!(fs::read_to_string(&patch).unwrap(), original);
        // The resident menu returns from spawn() immediately. The patch must
        // still be there when a slower runner eventually opens it.
        command.command = std::process::Command::new("sh");
        command
            .command
            .args([
                "-c",
                "sleep 0.1; test -s \"$1\" || exit 9; exit 7",
                "patch-fixture",
            ])
            .arg(generated);
        let mut running = command.spawn().unwrap();
        let started = std::time::Instant::now();
        loop {
            if let Some(exit) = running.try_wait().unwrap() {
                assert_eq!(exit.code(), Some(7));
                break;
            }
            assert!(started.elapsed() < std::time::Duration::from_secs(4));
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(generated.is_file());
        drop(running);
        assert!(!generated.exists());

        assert_eq!(
            game_options::load(&options_dir, &launch.path).unwrap(),
            Overrides::default()
        );
        game_options::save(&options_dir, &launch.path, &draft).unwrap();
        launch.once = None;
        assert!(
            preview_command(&cfg, &launch)
                .unwrap()
                .0
                .get_args()
                .any(|arg| arg == preview)
        );
        fs::write(&patch, original.replace("01.000.000", "01.000.001")).unwrap();
        assert!(
            !preview_command(&cfg, &launch)
                .unwrap()
                .0
                .get_args()
                .any(|v| v == "--game-patch")
        );
        assert!(
            options_view(&cfg, &launch, &std::sync::atomic::AtomicBool::new(false))
                .unwrap()
                .1
                .cheats
                .is_err()
        );
        game_options::save(&options_dir, &launch.path, &Overrides::default()).unwrap();
        let profile = fs::read_dir(&options_dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "json"))
            .unwrap();
        fs::write(&profile, "broken").unwrap();
        assert!(preview_command(&cfg, &launch).is_err());
        let (fallback, recovered) =
            options_view(&cfg, &launch, &std::sync::atomic::AtomicBool::new(false)).unwrap();
        assert_eq!(fallback, Overrides::default());
        assert!(recovered.warning.is_some());
        assert_eq!(fs::read_to_string(&profile).unwrap(), "broken");
        game_options::save(&options_dir, &launch.path, &fallback).unwrap();
        let reset_command = preview_command(&cfg, &launch).unwrap().0;
        assert!(reset_command.get_args().any(|p| p == "--stretch"));
        assert!(reset_command.get_args().any(|p| p == patch.as_os_str()));
        fs::remove_dir_all(dir).unwrap();
    }
}
