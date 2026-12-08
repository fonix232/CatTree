// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only local PS5 trophy catalogs and Kyty progress.
use crate::{config::Config, kyty_settings::Settings, title_media};
use cattree_core::Launch;
use image::{ImageFormat, ImageReader, RgbaImage};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Cursor, Read},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread::{self, JoinHandle},
};

const MAX_SAVE: usize = 1024 * 1024;
const MAX_PACKAGE: usize = 32 * 1024 * 1024;
const MAX_METADATA: usize = 2 * 1024 * 1024;
const MAX_PACKAGES: usize = 32;
const MAX_PER_PACKAGE: usize = 1000;
const MAX_ENTRIES: usize = 8000;
const MAX_ICON: usize = 128 * 1024;
const ALL_ICONS: usize = 4 * 1024 * 1024;
const DIR: &str = "sce_sys/trophy2";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Unlocked,
    Locked,
    Unknown,
}

#[derive(Debug)]
pub struct Trophy {
    pub service: u32,
    pub id: u32,
    pub name: Option<String>,
    pub detail: Option<String>,
    pub grade: Option<&'static str>,
    pub state: State,
    pub hidden: bool,
    icon: Option<Vec<u8>>,
}
impl Trophy {
    pub fn icon(&self) -> Option<RgbaImage> {
        let mut decoder =
            ImageReader::with_format(Cursor::new(self.icon.as_deref()?), ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_height = Some(512);
        limits.max_image_width = Some(512);
        limits.max_alloc = Some(2 * 1024 * 1024);
        decoder.limits(limits);
        Some(decoder.decode().ok()?.thumbnail(40, 40).to_rgba8())
    }
}

#[derive(Default)]
pub struct Catalog {
    pub trophies: Vec<Trophy>,
    // When some entries may be unavailable, do not present this as a full catalog.
    pub partial: bool,
    pub archived: bool,
}
impl Catalog {
    pub fn demo() -> Self {
        let trophies = [
            "First steps",
            "The long way round",
            "Close call",
            "A quiet corner",
            "A new route",
            "Home again",
            "The final challenge",
        ]
        .into_iter()
        .enumerate()
        .map(|(index, name)| Trophy {
            service: 0,
            id: index as u32,
            name: Some(name.into()),
            detail: Some("Illustrative trophy for the CatTree preview.".into()),
            grade: Some(if index == 6 { "Gold" } else { "Bronze" }),
            state: if index < 2 {
                State::Unlocked
            } else {
                State::Locked
            },
            hidden: false,
            icon: None,
        })
        .collect();
        Self {
            trophies,
            ..Self::default()
        }
    }
}

pub struct Job {
    pub result: Receiver<Catalog>,
    cancel: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}
impl Job {
    pub fn start(cfg: &Config, launch: &Launch) -> Self {
        let cfg = cfg.clone();
        let launch = launch.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (sender, result) = mpsc::channel();
        let worker = thread::spawn(move || {
            let _ = sender.send(load(&cfg, &launch, &stop));
        });
        Self {
            result,
            cancel,
            worker: Some(worker),
        }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn load(cfg: &Config, launch: &Launch, stop: &AtomicBool) -> Catalog {
    let archived = !launch.path.is_dir();
    let title = if archived {
        title_media::asset(
            &launch.path,
            &cfg.emulator,
            "sce_sys/param.json",
            MAX_SAVE,
            stop,
        )
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|v| v["titleId"].as_str().map(str::to_owned))
        .unwrap_or_else(|| launch.id.clone())
    } else {
        launch.id.clone()
    };
    let settings = Settings::load(cfg).unwrap_or_default();
    let path = fs::canonicalize(&launch.path).unwrap_or_else(|_| launch.path.clone());
    let profiles = settings.profiles(&cfg.game_dirs);
    let user = profiles.user_id(cfg, &path);
    let locale = profiles.console_language(&path);
    let mut saves = BTreeMap::new();
    let mut partial = false;
    if valid_title(&title) {
        let trophy_dir = cfg.trophy_root.join("_Trophies").join(title);
        let read = fs::read_dir(&trophy_dir);
        if let Ok(reader) = read {
            let prefix = format!("trophies_{user}_");
            for res in reader.take(1024) {
                if stop.load(Ordering::Relaxed) {
                    return Catalog::default();
                }
                let Ok(item) = res else {
                    partial = true;
                    continue;
                };
                let name = item.file_name();
                let service = name.to_str().and_then(|name| {
                    name.strip_prefix(&prefix)?
                        .strip_suffix(".json")?
                        .parse::<u32>()
                        .ok()
                });
                if let Some(service) = service {
                    if saves.len() == MAX_PACKAGES {
                        partial = true;
                        break;
                    }
                    let ids = bounded_file(&item.path(), MAX_SAVE).and_then(|b| unlocks(&b));
                    partial |= ids.is_none();
                    saves.insert(service, ids);
                }
            }
        } else if read.is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound) {
            partial = true;
        }
    } else {
        partial = true;
    }

    let mut services = saves
        .keys()
        .copied()
        .map(|service| (service, None))
        .collect::<BTreeMap<_, _>>();
    if archived {
        // Existing Kyty's CLI provides --zar-cat, but no archive listing command.
        // Probe the base set and any additional sets named by existing local saves.
        services.entry(0).or_default();
    } else if let Ok(reader) = fs::read_dir(launch.path.join(DIR)) {
        for item in reader.take(1024).flatten() {
            let name = item.file_name();
            let Some(name) = name.to_str() else { continue };
            let Some(service) = name
                .strip_prefix("trophy")
                .and_then(|s| s.strip_suffix(".ucp"))
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|s| s.parse::<u32>().ok())
            else {
                continue;
            };
            if services.len() >= MAX_PACKAGES && !services.contains_key(&service) {
                partial = true;
                break;
            }
            services.insert(service, Some(item.path()));
        }
    }
    let mut trophies = Vec::new();
    let mut icons = ALL_ICONS;
    for (service, file) in services.into_iter().take(MAX_PACKAGES) {
        if stop.load(Ordering::Relaxed) {
            return Catalog::default();
        }
        let saved = saves.remove(&service);
        let available = if archived {
            title_media::asset(
                &launch.path,
                &cfg.emulator,
                &format!("{DIR}/trophy{service:02}.ucp"),
                MAX_PACKAGE,
                stop,
            )
        } else {
            file.and_then(|p| bounded_file(&p, MAX_PACKAGE))
        };
        let package = available.as_deref().and_then(contents);
        let mut catalog = package
            .as_ref()
            .and_then(|p| parse(p, service, locale, &mut icons))
            .unwrap_or_default();
        let has_catalog = !catalog.is_empty();
        partial |= !has_catalog && (available.is_some() || saved.is_some() || !archived);
        let table = saved.as_ref().and_then(Option::as_ref);
        for trophy in catalog.values_mut() {
            let state = if table.is_some_and(|ids| ids.contains(&trophy.id)) {
                State::Unlocked
            } else if matches!(saved, Some(None)) {
                State::Unknown
            } else {
                State::Locked
            };
            trophy.state = state;
            // Hidden, locked trophies must not expose their name, icon or description.
            if trophy.hidden && state != State::Unlocked {
                trophy.name = None;
                trophy.detail = None;
                trophy.icon = None;
            }
        }
        if let Some(ids) = table {
            for &id in ids {
                if catalog.len() >= MAX_PER_PACKAGE {
                    partial = true;
                    break;
                }
                if let std::collections::btree_map::Entry::Vacant(e) = catalog.entry(id) {
                    e.insert(Trophy {
                        service,
                        id,
                        name: None,
                        detail: None,
                        grade: None,
                        state: State::Unlocked,
                        hidden: false,
                        icon: None,
                    });
                    partial = true;
                }
            }
        }
        let available = MAX_ENTRIES.saturating_sub(trophies.len());
        partial |= catalog.len() > available;
        trophies.extend(catalog.into_values().take(available));
        if trophies.len() >= MAX_ENTRIES {
            partial = true;
            break;
        }
    }
    Catalog {
        trophies,
        partial,
        archived,
    }
}

fn valid_title(title: &str) -> bool {
    !title.is_empty()
        && title.len() <= 120
        && title
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn bounded_file(path: &Path, limit: usize) -> Option<Vec<u8>> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > limit as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= limit).then_some(bytes)
}

fn id(v: &Value) -> Option<u32> {
    let id = v.as_u64().or_else(|| v.as_str()?.parse().ok())?;
    (id <= i32::MAX as u64).then_some(id as u32)
}

fn unlocks(bytes: &[u8]) -> Option<BTreeSet<u32>> {
    let data: Value = serde_json::from_slice(bytes).ok()?;
    let ids = data["unlockedTrophies"].as_array()?;
    (ids.len() <= 4 * MAX_PER_PACKAGE).then(|| ids.iter().filter_map(id).collect())
}

fn be32(v: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(v.try_into().ok()?))
}
fn be64(v: &[u8]) -> Option<usize> {
    usize::try_from(u64::from_be_bytes(v.try_into().ok()?)).ok()
}

type Contents<'a> = BTreeMap<&'a str, &'a [u8]>;

fn contents(bytes: &[u8]) -> Option<Contents<'_>> {
    // UCP v1, matching Kyty src/common/trophies.cpp. Every extent is checked
    // against the declared package, not merely the allocation.
    if !(0x40..=MAX_PACKAGE).contains(&bytes.len())
        || be32(&bytes[0..4])? != 0xb228_c60a
        || be32(&bytes[4..8])? != 1
    {
        return None;
    }
    let size = be64(&bytes[8..16])?;
    let count = be32(&bytes[16..20])? as usize;
    let offset = (be32(&bytes[20..24])? as usize).checked_add(0x20)?;
    if !(0x40..=bytes.len()).contains(&size) || count > 4096 {
        return None;
    }
    let data = &bytes[..size];
    let table = data.get(offset..offset.checked_add(count.checked_mul(0x40)?)?)?;
    let mut files = BTreeMap::new();
    for entry in table.as_chunks::<0x40>().0 {
        let raw = &entry[..32];
        let filename =
            std::str::from_utf8(&raw[..raw.iter().position(|&b| b == 0).unwrap_or(32)]).ok()?;
        let start = be64(&entry[32..40])?;
        let size = be64(&entry[40..48])?;
        let bytes = data.get(start..start.checked_add(size)?)?;
        if files.insert(filename, bytes).is_some() {
            return None;
        }
    }
    Some(files)
}

fn json(files: &Contents<'_>, file: &str) -> Option<Value> {
    let bytes = files.get(file)?;
    (bytes.len() <= MAX_METADATA)
        .then(|| serde_json::from_slice(bytes).ok())
        .flatten()
}

fn parse(
    files: &Contents<'_>,
    service: u32,
    locale: usize,
    icon_budget: &mut usize,
) -> Option<BTreeMap<u32, Trophy>> {
    const LOCALES: [&str; 31] = [
        "ja-JP", "en-US", "fr-FR", "es-ES", "de-DE", "it-IT", "nl-NL", "pt-PT", "ru-RU", "ko-KR",
        "zh-Hant", "zh-Hans", "fi-FI", "sv-SE", "da-DK", "no-NO", "pl-PL", "pt-BR", "en-GB",
        "tr-TR", "es-419", "ar-AE", "fr-CA", "cs-CZ", "hu-HU", "el-GR", "ro-RO", "th-TH", "vi-VN",
        "id-ID", "uk-UA",
    ];
    let conf = json(files, "tropconf.json")?;
    let definitions = conf["trophies"].as_array()?;
    if definitions.len() > MAX_PER_PACKAGE {
        return None;
    }
    let language = LOCALES.get(locale).unwrap_or(&"en-US");
    let names = json(files, &format!("tropmeta_{language}.json")).or_else(|| {
        json(
            files,
            &format!("tropmeta_{}.json", conf["defaultLanguage"].as_str()?),
        )
    });
    let mut localized = BTreeMap::new();
    if let Some(rows) = names
        .as_ref()
        .and_then(|v| v["metadata"]["trophyMetadata"].as_array())
    {
        for entry in rows.iter().take(MAX_PER_PACKAGE) {
            if let Some(id) = id(&entry["id"]) {
                localized.insert(id, entry);
            }
        }
    }
    let mut trophies = BTreeMap::new();
    for entry in definitions {
        let id = id(&entry["id"])?;
        let grade = match entry["grade"].as_str() {
            Some("P") => Some("Platinum"),
            Some("G") => Some("Gold"),
            Some("S") => Some("Silver"),
            Some("B") => Some("Bronze"),
            _ => None,
        };
        let text = localized.get(&id).copied();
        let icon = files
            .get(format!("trop{id:04}.png").as_str())
            .and_then(|bytes| {
                if bytes.len() > MAX_ICON || bytes.len() > *icon_budget {
                    return None;
                }
                *icon_budget -= bytes.len();
                Some(bytes.to_vec())
            });
        let trophy = Trophy {
            service,
            id,
            name: text.and_then(|v| display_text(&v["name"], 120)),
            detail: text.and_then(|v| display_text(&v["detail"], 180)),
            grade,
            state: State::Unknown,
            hidden: entry["hidden"].as_bool() == Some(true),
            icon,
        };
        if trophies.insert(id, trophy).is_some() {
            return None;
        }
    }
    Some(trophies)
}

fn display_text(value: &Value, limit: usize) -> Option<String> {
    let s: String = value
        .as_str()?
        .chars()
        .take(limit)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    (!s.trim().is_empty()).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Stock v1 UCP layout: BE header, file table, then payloads. All text/assets
    // are original test data, not extracted from a game dump.
    fn fixture(parts: &[(&str, &[u8])]) -> Vec<u8> {
        let mut bytes = vec![0; 0x40 + parts.len() * 0x40];
        bytes[0..4].copy_from_slice(&0xb228_c60au32.to_be_bytes());
        bytes[4..8].copy_from_slice(&1u32.to_be_bytes());
        bytes[16..20].copy_from_slice(&(parts.len() as u32).to_be_bytes());
        bytes[20..24].copy_from_slice(&0x20u32.to_be_bytes());
        for (index, (name, payload)) in parts.iter().enumerate() {
            let base = 0x40 + index * 0x40;
            bytes[base..base + name.len()].copy_from_slice(name.as_bytes());
            let offset = bytes.len() as u64;
            bytes[base + 32..base + 40].copy_from_slice(&offset.to_be_bytes());
            bytes[base + 40..base + 48].copy_from_slice(&(payload.len() as u64).to_be_bytes());
            bytes.extend_from_slice(payload);
        }
        let size = bytes.len() as u64;
        bytes[8..16].copy_from_slice(&size.to_be_bytes());
        bytes
    }

    #[test]
    fn reads_real_layout_with_localized_names_mask_and_fallback() {
        let root =
            std::env::temp_dir().join(format!("cattree-trophy-fixture-{}", std::process::id()));
        let game = root.join("game");
        let pkg = game.join(DIR);
        let saved = root.join("_Trophies/PPSA24680");
        fs::create_dir_all(&pkg).unwrap();
        fs::create_dir_all(&saved).unwrap();
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255])))
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        let data = fixture(&[
            ("tropconf.json",br#"{"defaultLanguage":"en-US","trophies":[{"id":0,"grade":"G"},{"id":"1","grade":"B","hidden":true},{"id":2,"grade":"S"},{"id":4,"grade":"P"}]}"#),
            ("tropmeta_en-US.json",br#"{"metadata":{"titleMetadata":{"name":"Test title"},"trophyMetadata":[{"id":0,"name":"Reach the shore","detail":"Enter the harbor"},{"id":1,"name":"Hidden spoiler"},{"id":2,"name":"Earn a badge"}]}}"#),
            ("tropmeta_fr-FR.json",br#"{"metadata":{"titleMetadata":{"name":"Titre"},"trophyMetadata":[{"id":0,"name":"Rejoindre le port"},{"id":1,"name":"Divulgation"}]}}"#),
            ("trop0000.png",png.get_ref()),
            ("trop0001.png",png.get_ref()),
        ]);
        fs::write(pkg.join("trophy00.ucp"), &data).unwrap();
        let record = br#"{"unlockedTrophies":[0,"0",17,-2,4294967296]}"#;
        fs::write(saved.join("trophies_1000_0.json"), record).unwrap();
        fs::write(
            saved.join("trophies_999_0.json"),
            br#"{"unlockedTrophies":[1,2]}"#,
        )
        .unwrap();
        fs::write(
            saved.join("trophies_1000_9.json"),
            br#"{"unlockedTrophies":[7]}"#,
        )
        .unwrap();
        let mut cfg = Config {
            trophy_root: root.clone(),
            import_kyty_settings: false,
            ..Config::default()
        };
        let launch = Launch {
            id: "PPSA24680".into(),
            path: game,
            once: None,
        };
        let stop = AtomicBool::new(false);
        let catalog = load(&cfg, &launch, &stop);
        assert!(catalog.partial);
        assert_eq!(
            catalog
                .trophies
                .iter()
                .map(|t| (t.service, t.id, t.state))
                .collect::<Vec<_>>(),
            [
                (0, 0, State::Unlocked),
                (0, 1, State::Locked),
                (0, 2, State::Locked),
                (0, 4, State::Locked),
                (0, 17, State::Unlocked),
                (9, 7, State::Unlocked)
            ]
        );
        let first = &catalog.trophies[0];
        assert_eq!(first.name.as_deref(), Some("Reach the shore"));
        assert_eq!(first.detail.as_deref(), Some("Enter the harbor"));
        assert_eq!(first.grade, Some("Gold"));
        assert!(first.icon().is_some());
        let hidden = &catalog.trophies[1];
        assert!(
            hidden.hidden
                && hidden.name.is_none()
                && hidden.detail.is_none()
                && hidden.icon().is_none()
        );
        assert!(catalog.trophies[4].name.is_none());
        assert_eq!(
            fs::read(saved.join("trophies_1000_0.json")).unwrap(),
            record
        );
        assert_eq!(fs::read(pkg.join("trophy00.ucp")).unwrap(), data);

        let settings = root.join("Kyty.ini");
        fs::write(&settings, "[GlobalConfiguration]\nconsole_language=2\n").unwrap();
        cfg.kyty_settings_path = Some(settings);
        cfg.import_kyty_settings = true;
        let localized = load(&cfg, &launch, &stop);
        assert_eq!(
            localized.trophies[0].name.as_deref(),
            Some("Rejoindre le port")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn archived_catalog_uses_kyty_archive_reader_and_real_title_id() {
        use std::os::unix::fs::PermissionsExt;

        let root = std::env::temp_dir().join(format!(
            "cattree-trophy-archive-fixture-{}",
            std::process::id()
        ));
        let game = root.join("renamed.zar");
        let emulator = root.join("kyty-emulator-fixture");
        let saves = root.join("_Trophies/PPSA24681");
        fs::create_dir_all(&saves).unwrap();
        fs::write(&game, b"fixture archive").unwrap();
        fs::write(root.join("param"), br#"{"titleId":"PPSA24681"}"#).unwrap();
        fs::write(
            saves.join("trophies_1000_2.json"),
            br#"{"unlockedTrophies":[8]}"#,
        )
        .unwrap();
        let archive = fixture(&[
            (
                "tropconf.json",
                br#"{"defaultLanguage":"en-US","trophies":[{"id":8,"grade":"G"}]}"#,
            ),
            (
                "tropmeta_en-US.json",
                br#"{"metadata":{"trophyMetadata":[{"id":8,"name":"Bonus route"}]}}"#,
            ),
        ]);
        fs::write(root.join("package"), archive).unwrap();
        fs::write(
            &emulator,
            br#"#!/bin/sh
[ "$1" = --zar-cat ] || exit 2
case "$3" in
    sce_sys/param.json) cat "$(dirname "$2")/param" ;;
    sce_sys/trophy2/trophy02.ucp) cat "$(dirname "$2")/package" ;;
    *) exit 1 ;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(&emulator, fs::Permissions::from_mode(0o700)).unwrap();
        let cfg = Config {
            trophy_root: root.clone(),
            emulator,
            import_kyty_settings: false,
            ..Config::default()
        };
        let launch = Launch {
            id: "renamed".into(),
            path: game,
            once: None,
        };
        let catalog = load(&cfg, &launch, &AtomicBool::new(false));
        assert!(catalog.archived);
        assert_eq!(catalog.trophies.len(), 1);
        assert_eq!(catalog.trophies[0].state, State::Unlocked);
        assert_eq!(catalog.trophies[0].name.as_deref(), Some("Bonus route"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_extent_overflows_and_duplicate_names() {
        let file = fixture(&[("one", b"data")]);
        assert_eq!(contents(&file).unwrap()["one"], b"data");
        let mut broken = file.clone();
        broken[0x60..0x68].copy_from_slice(&u64::MAX.to_be_bytes());
        assert!(contents(&broken).is_none());
        assert!(contents(&file[..file.len() - 1]).is_none());
        assert!(contents(&fixture(&[("one", b"data"), ("one", b"more")])).is_none());
    }
}
