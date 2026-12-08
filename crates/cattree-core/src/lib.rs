// SPDX-License-Identifier: GPL-3.0-or-later
//! SDL- and Kyty-independent values passed between the launcher and adapters.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Switch {
    Fullscreen,
    Stretch,
    PerformanceOverlay,
    ReadbackLinear,
    ReadbackTiled,
    ReadbackStorage,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Launch {
    pub id: String,
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub once: Option<Overrides>,
}

pub struct Game {
    pub launch: Launch,
    pub name: String,
    pub art: Option<PathBuf>,
    pub trophies: Vec<(u32, usize)>,
}
impl Game {
    pub fn unlocked(&self) -> usize {
        self.trophies.iter().map(|x| x.1).sum()
    }
}
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct Overrides {
    pub screen: Option<[u32; 2]>,
    pub switches: BTreeMap<Switch, bool>,
    pub cheats: Option<Cheats>,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Cheats {
    pub revision: u64,
    pub states: BTreeMap<usize, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub identities: BTreeMap<usize, PatchIdentity>,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PatchIdentity {
    pub name: String,
    pub fingerprint: u64,
}
