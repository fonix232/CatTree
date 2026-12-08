// SPDX-License-Identifier: GPL-3.0-or-later
// CatTree overrides are separate from the imported Kyty profile and cheat file.
use cattree_core::{Cheats, Overrides, PatchIdentity, Switch};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

pub const TOGGLES: [(Switch, &str, &str); 6] = [
    (Switch::Fullscreen, "Fullscreen", "--fullscreen"),
    (Switch::Stretch, "Stretch to window", "--stretch"),
    (
        Switch::PerformanceOverlay,
        "Performance overlay",
        "--perf-overlay",
    ),
    (
        Switch::ReadbackLinear,
        "Readback: linear",
        "--readback-linear-images",
    ),
    (
        Switch::ReadbackTiled,
        "Readback: tiled",
        "--readback-tiled-images",
    ),
    (
        Switch::ReadbackStorage,
        "Readback: storage",
        "--readback-storage-images",
    ),
];
pub const RESOLUTIONS: &[[u32; 2]] = &[
    [1280, 720],
    [1920, 1080],
    [2560, 1440],
    [3440, 1440],
    [3840, 2160],
];
const PATCH: &str = "--game-patch";
const LIMIT: u64 = 1024 * 1024;

#[derive(Deserialize, Serialize)]
struct Saved {
    game: PathBuf,
    options: Overrides,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ModKind {
    Mod,
    Cheat,
}

pub struct Catalog {
    pub version: String,
    pub mods: Vec<(String, bool)>,
    json: Value,
    revision: u64,
    identities: Vec<PatchIdentity>,
    kinds: Vec<ModKind>,
}
pub struct OptionsView {
    pub base_screen: [u32; 2],
    pub base_switches: [bool; TOGGLES.len()],
    pub warning: Option<String>,
    pub cheats: Result<Catalog, &'static str>,
}
fn invalid(s: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, s)
}
fn read_small(path: &Path) -> io::Result<Vec<u8>> {
    if !fs::metadata(path)?.is_file() {
        return Err(invalid("expected a regular file"));
    }
    let mut buf = Vec::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut buf)?;
    if buf.len() as u64 > LIMIT {
        return Err(invalid("options or patch file exceeds 1 MiB"));
    }
    Ok(buf)
}
// Stable file/cache identifier, not used as a security check.
fn key(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    })
}
fn options_path(root: &Path, game: &Path) -> PathBuf {
    root.join(format!(
        "{:016x}.json",
        key(game.as_os_str().as_encoded_bytes())
    ))
}
pub fn load(root: &Path, game: &Path) -> io::Result<Overrides> {
    match read_small(&options_path(root, game)) {
        Ok(buf) => {
            let stored: Saved = serde_json::from_slice(&buf)?;
            if stored.game != game {
                return Err(invalid("CatTree options belong to a different install"));
            }
            Ok(stored.options)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Overrides::default()),
        Err(e) => Err(e),
    }
}
pub fn save(root: &Path, game: &Path, options: &Overrides) -> io::Result<()> {
    // Persist even a reset atomically. Keep the path in the file to detect a mismatch.
    atomic(
        &options_path(root, game),
        &serde_json::to_vec_pretty(&Saved {
            game: game.to_owned(),
            options: options.clone(),
        })?,
    )
}
pub(crate) struct TemporaryPatch(PathBuf);
impl Drop for TemporaryPatch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn temporary_write(dir: &Path, data: &[u8]) -> io::Result<TemporaryPatch> {
    static NONCE: AtomicU64 = AtomicU64::new(0);
    fs::create_dir_all(dir)?;
    let path = dir.join(format!(
        ".cattree-{}-{}-{}.json",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        NONCE.fetch_add(1, Ordering::Relaxed)
    ));
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)?;
    let guard = TemporaryPatch(path);
    f.write_all(data)?;
    f.sync_all()?;
    Ok(guard)
}
fn atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| invalid("missing output folder"))?;
    let temp = temporary_write(dir, data)?;
    fs::rename(&temp.0, path)
}

/// Only parse the KYTY CLI options we know. Unknown extras are otherwise left untouched.
fn tokens(args: &[OsString]) -> impl Iterator<Item = (usize, &OsStr, Option<&OsStr>, usize)> {
    let mut i = 0;
    std::iter::from_fn(move || {
        let start = i;
        let arg = args.get(i)?.as_os_str();
        i += 1;
        if let Some((flag, value)) = arg
            .to_str()
            .and_then(|s| s.split_once('='))
            .filter(|(f, _)| crate::kyty_settings::takes_value(f))
        {
            return Some((start, OsStr::new(flag), Some(OsStr::new(value)), i));
        }
        let value = if arg.to_str().is_some_and(crate::kyty_settings::takes_value) {
            let value = args.get(i).map(OsString::as_os_str);
            i += usize::from(value.is_some());
            value
        } else {
            None
        };
        Some((start, arg, value, i))
    })
}
fn value<'a>(args: &'a [OsString], name: &str) -> Option<&'a OsStr> {
    tokens(args)
        .filter(|&(_, flag, _, _)| flag == name)
        .filter_map(|(_, _, v, _)| v)
        .last()
}
fn replace(args: &mut Vec<OsString>, flag: &str, takes_value: bool, next: Option<&OsStr>) {
    let spans: Vec<_> = tokens(args)
        .filter(|&(_, token, _, _)| token == flag)
        .map(|(start, _, _, end)| start..end)
        .collect();
    for span in spans.into_iter().rev() {
        args.drain(span);
    }
    if let Some(next) = next {
        args.push(flag.into());
        if takes_value {
            args.push(next.into());
        }
    }
}
impl OptionsView {
    pub fn new(args: &[OsString], meta: &Value, cwd: Option<&Path>) -> Self {
        let dimension = |flag| {
            value(args, flag)
                .and_then(OsStr::to_str)
                .and_then(|s| s.parse().ok())
                .unwrap_or(0)
        };
        Self {
            base_screen: [dimension("--screen-width"), dimension("--screen-height")],
            base_switches: std::array::from_fn(|i| {
                tokens(args).any(|(_, name, _, _)| name == TOGGLES[i].2)
            }),
            warning: None,
            cheats: Catalog::read(args, meta, cwd),
        }
    }
}
impl Catalog {
    pub fn read(args: &[OsString], meta: &Value, cwd: Option<&Path>) -> Result<Self, &'static str> {
        let path = Path::new(value(args, PATCH).ok_or("No local Kyty patch file selected")?);
        let cwd = cwd.unwrap_or(Path::new("."));
        let buf = read_small(&cwd.join(path)).map_err(|_| "Cannot read the Kyty patch file")?;
        let json: Value = serde_json::from_slice(&buf).map_err(|_| "Invalid Kyty patch JSON")?;
        let id = meta["titleId"].as_str().filter(|s| !s.is_empty());
        let a = meta["contentVersion"].as_str().filter(|s| !s.is_empty());
        let b = meta["appVersion"].as_str().filter(|s| !s.is_empty());
        let game_version = match (a, b) {
            (Some(a), Some(b)) if a != b => None,
            (a, b) => a.or(b),
        }
        .ok_or("Installed game version could not be verified")?;
        if !id
            .zip(json["id"].as_str())
            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
            || json["version"].as_str() != Some(game_version)
        {
            return Err("Patch file does not match installed title and version");
        }
        let executable = value(args, "--game")
            .map(Path::new)
            .filter(|p| {
                p.is_file() && !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zar"))
            })
            .and_then(Path::file_name)
            .and_then(OsStr::to_str)
            .unwrap_or("eboot.bin");
        if !json["process"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(executable))
        {
            return Err("Patch file is for a different game executable");
        }
        let valid_hex = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit());
        let valid_entry = |entry: &Value| {
            let valid_offset = entry["offset"].as_str().is_some_and(|s| {
                let s = s
                    .strip_prefix("0x")
                    .or_else(|| s.strip_prefix("0X"))
                    .unwrap_or(s);
                s.len() <= 16 && valid_hex(s)
            });
            valid_offset
                && entry["off"]
                    .as_str()
                    .zip(entry["on"].as_str())
                    .is_some_and(|(off, on)| {
                        off.len() == on.len()
                            && off.len() % 2 == 0
                            && valid_hex(off)
                            && valid_hex(on)
                    })
        };
        let mods = json["mods"]
            .as_array()
            .filter(|m| !m.is_empty() && m.len() <= 256)
            .ok_or("No supported patch entries")?;
        let mut rows = Vec::with_capacity(mods.len());
        let mut kinds = Vec::with_capacity(mods.len());
        let mut identities = Vec::with_capacity(mods.len());
        for m in mods {
            if !m["memory"]
                .as_array()
                .is_some_and(|entries| entries.iter().all(valid_entry))
            {
                return Err("Invalid patch entry data");
            }
            let name = m["name"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or("Invalid patch entry name")?;
            let enabled = match m.get("enabled") {
                Some(value) => value.as_bool().ok_or("Invalid patch enabled flag")?,
                None => true, // Kyty defaults missing enabled to true.
            };
            kinds.push(classify(m, name));
            let mut content = m.clone();
            content
                .as_object_mut()
                .expect("validated patch entry")
                .remove("enabled");
            // Preserve a choice only for the same record on the same title/build.
            // serde_json object keys are sorted, so reformatting doesn't affect this.
            let key_data = serde_json::to_vec(&(
                id.unwrap_or_default().to_ascii_uppercase(),
                game_version,
                executable.to_ascii_lowercase(),
                content,
            ))
            .map_err(|_| "Invalid patch entry data")?;
            identities.push(PatchIdentity {
                name: name.trim().to_ascii_lowercase(),
                fingerprint: key(&key_data),
            });
            rows.push((
                name.chars().filter(|c| !c.is_control()).take(150).collect(),
                enabled,
            ));
        }
        Ok(Self {
            version: game_version.to_owned(),
            mods: rows,
            json,
            revision: key(&buf),
            identities,
            kinds,
        })
    }
    pub fn kind(&self, i: usize) -> ModKind {
        self.kinds.get(i).copied().unwrap_or(ModKind::Cheat)
    }
    fn match_choice(&self, cheats: &Cheats, i: usize) -> Option<bool> {
        if cheats.revision == self.revision {
            return cheats.states.get(&i).copied();
        }
        let identity = self.identities.get(i)?;
        if self
            .identities
            .iter()
            .filter(|entry| *entry == identity)
            .count()
            != 1
        {
            return None;
        }
        let mut matches = cheats
            .identities
            .iter()
            .filter(|(_, entry)| *entry == identity);
        let (&previous, _) = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        cheats.states.get(&previous).copied()
    }
    fn safe_choice(&self, cheats: &Cheats, i: usize) -> Option<bool> {
        self.match_choice(cheats, i).or_else(|| {
            // If the payload of a chosen row changed, don't activate its
            // replacement just because the new file defaults it to on.
            let current = self.identities.get(i)?;
            (cheats.revision != self.revision
                && cheats
                    .identities
                    .values()
                    .any(|old| old.name == current.name))
            .then_some(false)
        })
    }
    pub fn state(&self, options: &Overrides, i: usize) -> Option<bool> {
        self.safe_choice(options.cheats.as_ref()?, i)
    }
    pub fn needs_review(&self, options: &Overrides, i: usize) -> bool {
        options.cheats.as_ref().is_some_and(|cheats| {
            self.match_choice(cheats, i).is_none() && self.safe_choice(cheats, i).is_some()
        })
    }
    fn rebased(&self, previous: Option<&Cheats>) -> Cheats {
        let mut choices = Cheats {
            revision: self.revision,
            states: BTreeMap::new(),
            identities: BTreeMap::new(),
        };
        if let Some(previous) = previous {
            for (index, identity) in self.identities.iter().enumerate() {
                if let Some(enabled) = self.safe_choice(previous, index) {
                    choices.states.insert(index, enabled);
                    choices.identities.insert(index, identity.clone());
                }
            }
        }
        choices
    }
    /// Explicitly accept the current validated Kyty file, keeping choices
    /// which still match. Resolution and other launch switches are untouched.
    pub fn discard_stale(&self, options: &mut Overrides) -> bool {
        if !self.stale(options) {
            return false;
        }
        let choices = self.rebased(options.cheats.as_ref());
        options.cheats = (!choices.states.is_empty()).then_some(choices);
        true
    }
    pub fn set(&self, options: &mut Overrides, i: usize, state: Option<bool>) {
        let Some(identity) = self.identities.get(i) else {
            return;
        };
        let mut choices = self.rebased(options.cheats.as_ref());
        if let Some(enabled) = state {
            choices.states.insert(i, enabled);
            choices.identities.insert(i, identity.clone());
        } else {
            choices.states.remove(&i);
            choices.identities.remove(&i);
        }
        options.cheats = (!choices.states.is_empty()).then_some(choices);
    }
    pub fn stale(&self, options: &Overrides) -> bool {
        options.cheats.as_ref().is_some_and(|cheats| {
            cheats.revision != self.revision
                && (0..self.identities.len())
                    .filter(|&i| self.match_choice(cheats, i).is_some())
                    .count()
                    < cheats.states.len()
        })
    }
}

fn classify(entry: &Value, name: &str) -> ModKind {
    for key in ["kind", "type"] {
        match entry[key].as_str().map(str::to_ascii_lowercase).as_deref() {
            Some("mod" | "patch") => return ModKind::Mod,
            Some("cheat") => return ModKind::Cheat,
            _ => {}
        }
    }
    // Kyty's combined GoldHEN file has no per-row provenance after import.
    // This fallback only controls where a toggle is displayed.
    let name = name.to_ascii_lowercase();
    if [
        "21:9",
        "32:9",
        "16:10",
        "widescreen",
        "ultrawide",
        "aspect ratio",
        "fps",
        "frame cap",
        "framerate",
        "frame rate",
        "frame-limit",
        "delta time",
        "deltatime",
        "render",
        "resolution",
        "graphics",
        "stability",
        "compatibility",
        "shader",
        "texture",
        "mip bias",
        "lod x",
    ]
    .iter()
    .any(|hint| name.contains(hint))
    {
        ModKind::Mod
    } else {
        ModKind::Cheat
    }
}

pub(crate) fn apply(
    args: &mut Vec<OsString>,
    options: &Overrides,
    patch: Option<&Catalog>,
    root: &Path,
    materialize: bool,
) -> io::Result<Option<TemporaryPatch>> {
    if let Some([w, h]) = options.screen {
        if ![w, h].into_iter().all(|n| (320..=16384).contains(&n)) {
            return Err(invalid("invalid CatTree screen resolution"));
        }
        replace(
            args,
            "--screen-width",
            true,
            Some(OsStr::new(&w.to_string())),
        );
        replace(
            args,
            "--screen-height",
            true,
            Some(OsStr::new(&h.to_string())),
        );
    }
    for &(switch, _, flag) in &TOGGLES {
        if let Some(&on) = options.switches.get(&switch) {
            replace(args, flag, false, on.then(|| OsStr::new("")));
        }
    }
    if let Some(cheats) = &options.cheats {
        if let Some(c) =
            patch.filter(|c| c.revision == cheats.revision || !cheats.identities.is_empty())
        {
            let mut json = c.json.clone();
            let mut overrides = false;
            for i in 0..c.mods.len() {
                if let Some(enabled) = c.safe_choice(cheats, i) {
                    json["mods"][i]["enabled"] = Value::Bool(enabled);
                    overrides = true;
                }
            }
            if materialize && c.stale(options) {
                eprintln!(
                    "CatTree: changed or missing patch selections were not applied; review Mods and Cheats."
                );
            }
            if !overrides {
                return Ok(None); // The validated current Kyty plan is still usable.
            }
            let buf = serde_json::to_vec(&json)?;
            let dir = root.join("generated");
            if materialize {
                let temp = temporary_write(&dir, &buf)?;
                replace(args, PATCH, true, Some(temp.0.as_os_str()));
                return Ok(Some(temp));
            }
            let preview = dir.join(format!("preview-{:016x}.json", key(&buf)));
            replace(args, PATCH, true, Some(preview.as_os_str()));
        } else {
            // A mismatched title, or legacy indices from an unrelated revision,
            // cannot safely identify the intended patch choices.
            replace(args, PATCH, true, None);
            if materialize {
                eprintln!(
                    "CatTree: skipped the changed or unverified patch file; review Mods and Cheats."
                );
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flags_as_values_are_not_toggled() {
        let mut args = [
            "--user-name",
            "--stretch",
            "--game-patch=old",
            "--screen-width",
            "1920",
        ]
        .map(OsString::from)
        .to_vec();
        assert!(!OptionsView::new(&args, &Value::Null, None).base_switches[1]);
        replace(&mut args, "--stretch", false, None);
        replace(&mut args, "--game-patch", true, Some(OsStr::new("new")));
        assert_eq!(
            args,
            [
                "--user-name",
                "--stretch",
                "--screen-width",
                "1920",
                "--game-patch",
                "new"
            ]
        );
    }
}
