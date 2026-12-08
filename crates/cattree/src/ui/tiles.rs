// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Creator, texture};
use cattree_core::{Game, Launch};
use cattree_kyty::{config::Config, library, title_media};
use sdl3::render::Texture;
use std::{
    collections::{HashMap, HashSet},
    sync::atomic::AtomicBool,
};

pub(super) enum TileUpdate {
    Details(usize, Option<library::TitleDetails>),
    Cover(usize, Option<image::RgbaImage>),
}

pub(super) struct TileRequest {
    index: usize,
    launch: Launch,
    art_path: Option<std::path::PathBuf>,
    pub(super) needs_details: bool,
    pub(super) needs_cover: bool,
}
impl TileRequest {
    pub(super) fn new(
        index: usize,
        game: &Game,
        titles: &HashSet<usize>,
        covers: &HashMap<usize, Option<Texture<'_>>>,
    ) -> Self {
        Self {
            index,
            launch: game.launch.clone(),
            art_path: game.art.clone(),
            needs_details: !titles.contains(&index),
            needs_cover: !covers.contains_key(&index),
        }
    }

    pub(super) fn read(
        self,
        cfg: &Config,
        stop: &AtomicBool,
        mut send: impl FnMut(TileUpdate) -> bool,
    ) {
        let mut art_path = self.art_path;
        let mut needs_cover = self.needs_cover;
        if self.needs_details {
            let details = library::title_details(cfg, &self.launch, stop);
            if let Some(path) = details.as_ref().and_then(|d| d.artwork.as_ref()) {
                needs_cover |= art_path.as_ref() != Some(path);
                art_path = Some(path.clone());
            }
            if stop.load(std::sync::atomic::Ordering::Relaxed)
                || !send(TileUpdate::Details(self.index, details))
            {
                return;
            }
        }
        if needs_cover && !stop.load(std::sync::atomic::Ordering::Relaxed) {
            let rgba = art_path
                .as_deref()
                .and_then(title_media::cover_file)
                .or_else(|| title_media::cover(&self.launch.path, &cfg.emulator, stop));
            send(TileUpdate::Cover(self.index, rgba));
        }
    }
}

pub(super) struct TileJob {
    stop: std::sync::Arc<AtomicBool>,
    pub(super) updates: std::sync::mpsc::Receiver<TileUpdate>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl TileJob {
    pub(super) fn start(cfg: &Config, requests: Vec<TileRequest>) -> Self {
        let (tx, updates) = std::sync::mpsc::channel();
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let cfg = cfg.clone();
        let thread = std::thread::spawn(move || {
            for request in requests {
                if flag.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                request.read(&cfg, &flag, |update| tx.send(update).is_ok());
            }
        });
        Self {
            stop,
            updates,
            thread: Some(thread),
        }
    }
}
impl Drop for TileJob {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub(super) fn apply_tile_update<'a>(
    update: TileUpdate,
    games: &mut [Game],
    titles: &mut HashSet<usize>,
    covers: &mut HashMap<usize, Option<Texture<'a>>>,
    tc: &'a Creator,
) -> bool {
    match update {
        TileUpdate::Details(index, details) => {
            titles.insert(index);
            let Some(details) = details else {
                return false;
            };
            let game = &mut games[index];
            game.launch.id = details.id;
            game.trophies = details.trophies;
            if let Some(name) = details.name {
                game.name = name;
            }
            if let Some(path) = details.artwork
                && game.art.as_ref() != Some(&path)
            {
                game.art = Some(path);
                covers.remove(&index);
            }
            true
        }
        TileUpdate::Cover(index, rgba) => {
            let cover = rgba.and_then(|rgba| texture(tc, rgba.width(), rgba.height(), &rgba).ok());
            let needs_redraw = cover.is_some();
            covers.insert(index, cover);
            needs_redraw
        }
    }
}
