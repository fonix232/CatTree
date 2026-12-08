// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    bindings::{Action, Bindings, Device, Input},
    controllers::{BatteryState, ControllerStatus, Controllers},
    game_session::{self, Resident},
    input_settings::{self, DEVICES, InputSettings},
};
mod hud;
mod icons;
mod input_view;
mod layout;
mod tiles;
mod trophy_view;
use input_view::*;
use layout::Layout;
use tiles::{TileJob, TileRequest, apply_tile_update};

use cattree_core::{Game, Launch, Overrides};
use cattree_kyty::{
    config::Config,
    game_options::{self, OptionsView, RESOLUTIONS, TOGGLES},
    library,
    title_media::{self, Job, Update},
};
use fontdue::{Font, FontSettings};
use sdl3::audio::{AudioFormat, AudioSpec, AudioStreamOwner};
use sdl3::{
    event::Event,
    gamepad::{Axis, Button, ButtonLabel},
    keyboard::Keycode,
    mouse::MouseButton,
    pixels::{Color, PixelFormat},
    rect::Rect,
    render::{BlendMode, Canvas, FRect, Texture, TextureCreator},
    video::{Window, WindowContext},
};
use std::sync::{atomic::AtomicBool, mpsc::TryRecvError};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    time::{Duration, Instant},
};

const W: u32 = 1280;
const H: u32 = 536;
const PER_ROW: usize = 7;
const STEP: i32 = 166;
const START: i32 = 64;
const CARD_Y: i32 = 115;
const CARD_H: u32 = 147;
const CARD_W: u32 = 146;

type Screen = Canvas<Window>;
type Creator = TextureCreator<WindowContext>;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Typeface<'a> {
    font: Font,
    labels: HashMap<(String, u16), Texture<'a>>,
    icons: icons::Cache<'a>,
    pixel_scale: f32,
}
impl<'a> Typeface<'a> {
    fn new() -> Result<Self> {
        let font = Font::from_bytes(
            include_bytes!("../../../assets/DejaVuSans.ttf") as &[u8],
            FontSettings::default(),
        )?;
        Ok(Self {
            font,
            labels: HashMap::new(),
            icons: icons::Cache::default(),
            pixel_scale: 1.0,
        })
    }
    fn set_pixel_scale(&mut self, scale: f32) {
        if self.pixel_scale != scale {
            self.labels.clear();
            self.icons.clear();
            self.pixel_scale = scale;
        }
    }
    fn raster_size(&self, size: u16) -> f32 {
        (f32::from(size) * self.pixel_scale).max(1.0)
    }
    fn fit(&self, value: &str, size: u16, width: f32) -> String {
        let size = f32::from(size);
        let mut end = 0;
        let mut x = 0.0_f32;
        let ellipsis = self.font.metrics('…', size);
        for (index, (at, ch)) in value.char_indices().enumerate() {
            let glyph = self.font.metrics(ch, size);
            let ink_right = x.round() + glyph.xmin as f32 + glyph.width as f32;
            if index == 96 || ink_right.max(x + glyph.advance_width) > width {
                return format!("{}…", &value[..end]);
            }
            x += glyph.advance_width;
            let marker_right = x.round() + ellipsis.xmin as f32 + ellipsis.width as f32;
            if index < 95 && marker_right <= width {
                end = at + ch.len_utf8();
            }
        }
        value.into()
    }
    fn draw(
        &mut self,
        c: &mut Screen,
        tc: &'a Creator,
        s: &str,
        size: u16,
        pos: (i32, i32),
        rgb: (u8, u8, u8),
    ) -> Result<()> {
        let key = (s.to_owned(), size);
        if !self.labels.contains_key(&key) {
            if self.labels.len() >= 144 {
                self.labels.clear();
            }
            let px = self.raster_size(size);
            let baseline = px.ceil() as i32;
            let mut x = 0.0_f32;
            let mut glyphs = vec![];
            let mut width = 1;
            let height = (baseline as u32) * 2;
            for ch in s.chars().take(96) {
                let (m, a) = self.font.rasterize(ch, px);
                let dx = (x.round() as i32 + m.xmin).max(0) as usize;
                let dy = (baseline - m.ymin - m.height as i32).max(0) as usize;
                width = width.max(dx + m.width + 1);
                x += m.advance_width;
                glyphs.push((dx, dy, m, a));
            }
            let mut buf = vec![0; width * height as usize * 4];
            for (dx, dy, m, a) in glyphs {
                for y in 0..m.height.min(height.saturating_sub(dy as u32) as usize) {
                    for x in 0..m.width {
                        let i = ((dy + y) * width + dx + x) * 4;
                        let alpha = a[y * m.width + x];
                        let old = buf[i + 3];
                        buf[i..i + 4].copy_from_slice(&[255, 255, 255, alpha.max(old)]);
                    }
                }
            }
            let t = texture(tc, width as u32, height, &buf)?;
            self.labels.insert(key.clone(), t);
        }
        let t = self.labels.get_mut(&key).unwrap();
        t.set_color_mod(rgb.0, rgb.1, rgb.2);
        let q = t.query();
        // SDL renders in logical coordinates. Map the native-pixel glyph bitmap
        // back to those coordinates without resizing it to the old font size.
        let scale = self.pixel_scale;
        c.copy(
            t,
            None,
            FRect::new(
                (pos.0 as f32 * scale).round() / scale,
                (pos.1 as f32 * scale).round() / scale,
                q.width as f32 / scale,
                q.height as f32 / scale,
            ),
        )?;
        Ok(())
    }
}
fn texture<'a>(c: &'a Creator, w: u32, h: u32, bytes: &[u8]) -> Result<Texture<'a>> {
    let mut t = c.create_texture_static(PixelFormat::RGBA32, w, h)?;
    t.update(None, bytes, w as usize * 4)?;
    t.set_blend_mode(BlendMode::Blend);
    Ok(t)
}
fn backdrop(tc: &Creator) -> Result<Texture<'_>> {
    let (w, h) = (384, 162);
    let mut px = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let a = (1.0 - ((u - 0.76).powi(2) * 2.8 + (v - 0.20).powi(2) * 0.9).sqrt()).max(0.0);
            let b = (1.0 - ((u - 0.33).powi(2) * 3.0 + (v - 0.63).powi(2) * 1.1).sqrt()).max(0.0);
            let wave = ((v * 11.0 + u * 5.0 + (u * 5.0).sin()) * 2.0)
                .sin()
                .max(0.0)
                .powi(12);
            let fade = (1.0 - v).powf(1.1);
            px.extend_from_slice(&[
                (7.0 + 31.0 * b * fade + 7.0 * wave * fade) as u8,
                (13.0 + 46.0 * a * fade + 7.0 * wave * fade) as u8,
                (24.0 + 103.0 * a * fade + 24.0 * b * fade + 9.0 * wave * fade) as u8,
                255,
            ]);
        }
    }
    texture(tc, w as u32, h as u32, &px)
}
fn fill(c: &mut Screen, r: Rect, col: Color) -> Result<()> {
    c.set_draw_color(col);
    c.fill_rect(r)?;
    Ok(())
}
fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.into()
    } else {
        format!("{}…", s.chars().take(n - 1).collect::<String>())
    }
}
fn card_hit((x, y): (i32, i32), first: usize, len: usize) -> Option<usize> {
    if !(CARD_Y - 8..CARD_Y + CARD_H as i32 + 8).contains(&y) || x < START {
        return None;
    }
    let dx = x - START;
    let i = (dx / STEP) as usize;
    (i < PER_ROW && first + i < len && dx % STEP < CARD_W as i32).then_some(first + i)
}
#[derive(PartialEq, Clone, Copy)]
enum Page {
    Home,
    Trophies,
    Control,
    Options,
    Inputs,
}
enum Act {
    Prev,
    Next,
    Up,
    Down,
    OptionRow(usize),
    OptionTab(GameSection),
    InputRow(usize),
    InputDevice(usize),
    InputEdit(usize),
    TrophyRow(usize),
    Home(HomeFocus),
    OpenInputs,
    Play,
    ToggleMusic,
    Back,
    Quit,
    None,
}

impl From<Action> for Act {
    fn from(action: Action) -> Self {
        match action {
            Action::Prev => Self::Prev,
            Action::Next => Self::Next,
            Action::Up => Self::Up,
            Action::Down => Self::Down,
            Action::Play => Self::Play,
            Action::Back => Self::Back,
            Action::ToggleMusic => Self::ToggleMusic,
        }
    }
}
const OPTION_ROWS: usize = 6;
const OPTION_Y: i32 = 178;
const OPTION_STEP: i32 = 39;
const OPTION_BACK: (i32, i32, u32, u32) = (885, 91, 142, 36);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HomeFocus {
    Rail,
    Play,
    Options,
    Trophies,
    Control,
    Inputs,
}
impl HomeFocus {
    fn entries(has_games: bool) -> &'static [Self] {
        use HomeFocus::*;
        if has_games {
            &[Play, Options, Trophies, Control, Inputs]
        } else {
            &[Control, Inputs]
        }
    }
    fn initial(has_games: bool) -> Self {
        if has_games { Self::Rail } else { Self::Control }
    }
    fn vertical(self, down: bool, has_games: bool) -> Self {
        match (self, down, has_games) {
            (Self::Rail, true, true) => Self::Play,
            (_, false, true) => Self::Rail,
            _ => self,
        }
    }
    fn horizontal(self, next: bool, has_games: bool) -> Self {
        let entries = Self::entries(has_games);
        let Some(index) = entries.iter().position(|entry| *entry == self) else {
            return self;
        };
        let j = if next {
            (index + 1).min(entries.len() - 1)
        } else {
            index.saturating_sub(1)
        };
        entries[j]
    }
    fn label(self) -> &'static str {
        match self {
            Self::Rail => "",
            Self::Play => "Play",
            Self::Options => "Options",
            Self::Trophies => "Trophies",
            Self::Control => "Control Center",
            Self::Inputs => "Input Settings",
        }
    }
}
fn home_entry(index: usize) -> Rect {
    Rect::new(64 + 211 * index as i32, 388, 195, 48)
}
fn home_hit(point: (i32, i32), has_games: bool) -> Option<HomeFocus> {
    HomeFocus::entries(has_games)
        .iter()
        .enumerate()
        .find_map(|(index, &entry)| home_entry(index).contains_point(point).then_some(entry))
}
fn options_back() -> Rect {
    let (x, y, w, h) = OPTION_BACK;
    Rect::new(x, y, w, h)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GameSection {
    Options,
    Mods,
    Cheats,
}
impl GameSection {
    const ALL: [Self; 3] = [Self::Options, Self::Mods, Self::Cheats];
    fn label(self) -> &'static str {
        match self {
            Self::Options => "Options",
            Self::Mods => "Mods",
            Self::Cheats => "Cheats",
        }
    }
    fn next(self, delta: isize) -> Self {
        Self::ALL[(self as isize + delta).clamp(0, 2) as usize]
    }
}
fn option_tab(section: GameSection) -> Rect {
    Rect::new(250 + section as i32 * 173, 139, 165, 32)
}
fn option_tab_hit(point: (i32, i32)) -> Option<GameSection> {
    GameSection::ALL
        .into_iter()
        .find(|&section| option_tab(section).contains_point(point))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Row {
    Resolution,
    Switch(usize),
    Patch(usize),
    DiscardStale,
    Save,
    PlayOnce,
    Reset,
}
struct GameMenu {
    draft: Overrides,
    view: OptionsView,
    section: GameSection,
    page_focus: bool,
    entries: [Vec<usize>; 2],
    row: usize,
    first: usize,
    status: String,
}
impl GameMenu {
    fn new(draft: Overrides, view: OptionsView) -> Self {
        let mut entries = [Vec::new(), Vec::new()];
        if let Ok(catalog) = &view.cheats {
            for i in 0..catalog.mods.len() {
                let kind = match catalog.kind(i) {
                    game_options::ModKind::Mod => 0,
                    game_options::ModKind::Cheat => 1,
                };
                entries[kind].push(i);
            }
        }
        Self {
            draft,
            view,
            section: GameSection::Options,
            page_focus: false,
            entries,
            row: 0,
            first: 0,
            status: String::new(),
        }
    }
    fn content_len(&self) -> usize {
        match self.section {
            GameSection::Options => 1 + TOGGLES.len(),
            GameSection::Mods => self.entries[0].len(),
            GameSection::Cheats => self.entries[1].len(),
        }
    }
    fn has_stale_choices(&self) -> bool {
        self.section != GameSection::Options
            && self
                .view
                .cheats
                .as_ref()
                .is_ok_and(|c| c.stale(&self.draft))
    }
    fn legacy_patch_paused(&self) -> bool {
        self.has_stale_choices()
            && self
                .draft
                .cheats
                .as_ref()
                .is_some_and(|choice| choice.identities.is_empty())
    }
    fn discard_stale(&mut self) {
        if let Ok(catalog) = &self.view.cheats
            && catalog.discard_stale(&mut self.draft)
        {
            self.status = "Unmatched patch choices discarded. Save to keep the change.".into();
            self.select(self.row);
        }
    }
    fn len(&self) -> usize {
        self.content_len() + usize::from(self.has_stale_choices()) + 3
    }
    fn switch(&mut self, section: GameSection) {
        if self.section != section {
            self.section = section;
            self.row = 0;
            self.first = 0;
        }
        self.page_focus = true;
    }
    fn select(&mut self, row: usize) {
        self.page_focus = false;
        self.row = row.min(self.len() - 1);
        if self.row < self.first {
            self.first = self.row;
        }
        if self.row >= self.first + OPTION_ROWS {
            self.first = self.row + 1 - OPTION_ROWS;
        }
    }
    fn vertical(&mut self, down: bool) {
        if self.page_focus {
            if down {
                self.select(self.row);
            }
        } else if !down && self.row == 0 {
            self.page_focus = true;
        } else {
            self.select(if down { self.row + 1 } else { self.row - 1 });
        }
    }
    fn horizontal(&mut self, delta: isize) {
        if self.page_focus {
            self.switch(self.section.next(delta));
        } else {
            self.cycle(self.row(self.row), delta);
        }
    }
    fn row(&self, mut i: usize) -> Row {
        if self.has_stale_choices() {
            if i == 0 {
                return Row::DiscardStale;
            }
            i -= 1;
        }
        if i < self.content_len() {
            match self.section {
                GameSection::Options if i == 0 => Row::Resolution,
                GameSection::Options => Row::Switch(i - 1),
                GameSection::Mods => Row::Patch(self.entries[0][i]),
                GameSection::Cheats => Row::Patch(self.entries[1][i]),
            }
        } else {
            match i - self.content_len() {
                0 => Row::Save,
                1 => Row::PlayOnce,
                _ => Row::Reset,
            }
        }
    }
    fn message(&self) -> String {
        if !self.status.is_empty() {
            return self.status.clone();
        }
        if let Some(warning) = &self.view.warning {
            return warning.clone();
        }
        if self.section == GameSection::Options {
            return "Save and Play Once use changes from all three pages.".into();
        }
        match &self.view.cheats {
            Ok(_) if self.legacy_patch_paused() => {
                "Old patch choices are paused. Review or discard them before launching.".into()
            }
            Ok(catalog) if catalog.stale(&self.draft) => {
                "Unmatched saved patch choices. Review entries or discard those choices.".into()
            }
            Ok(_) if self.content_len() == 0 => format!(
                "No {} in the local file.",
                self.section.label().to_ascii_lowercase()
            ),
            Ok(catalog) => format!("Version {} • Local Kyty file", catalog.version),
            Err(error) => (*error).into(),
        }
    }
    fn cycle(&mut self, row: Row, delta: isize) {
        let next = |i: usize, n: usize| (i as isize + delta).rem_euclid(n as isize) as usize;
        let tri = |current| {
            [None, Some(true), Some(false)][next(
                match current {
                    None => 0,
                    Some(true) => 1,
                    Some(false) => 2,
                },
                3,
            )]
        };
        match row {
            Row::Resolution => {
                let index = self
                    .draft
                    .screen
                    .and_then(|s| RESOLUTIONS.iter().position(|&p| p == s))
                    .map_or(0, |i| i + 1);
                self.draft.screen = next(index, RESOLUTIONS.len() + 1)
                    .checked_sub(1)
                    .map(|i| RESOLUTIONS[i]);
            }
            Row::Switch(i) => {
                let switch = TOGGLES[i].0;
                match tri(self.draft.switches.get(&switch).copied()) {
                    Some(state) => {
                        self.draft.switches.insert(switch, state);
                    }
                    None => {
                        self.draft.switches.remove(&switch);
                    }
                }
            }
            Row::Patch(i) => {
                if let Ok(catalog) = &self.view.cheats {
                    let current = catalog.state(&self.draft, i);
                    catalog.set(&mut self.draft, i, tri(current));
                }
            }
            _ => return,
        }
        if self.status.starts_with("Saved") || self.status.starts_with("Reset") {
            self.status = "Unsaved changes".into();
        }
    }
    fn label(&self, row: Row) -> (String, String) {
        let state = |draft: Option<bool>, base| {
            let on = if draft.unwrap_or(base) { "On" } else { "Off" };
            if draft.is_none() {
                format!("Inherit ({on})")
            } else {
                on.to_owned()
            }
        };
        match row {
            Row::Resolution => {
                let [w, h] = self.draft.screen.unwrap_or(self.view.base_screen);
                let value = if self.draft.screen.is_none() {
                    if w == 0 || h == 0 {
                        "Inherit".into()
                    } else {
                        format!("Inherit ({w}×{h})")
                    }
                } else {
                    format!("{w}×{h}")
                };
                ("Resolution".into(), value)
            }
            Row::Switch(i) => (
                TOGGLES[i].1.into(),
                state(
                    self.draft.switches.get(&TOGGLES[i].0).copied(),
                    self.view.base_switches[i],
                ),
            ),
            Row::Patch(i) => {
                let c = self.view.cheats.as_ref().expect("patch row exists");
                (
                    short(&c.mods[i].0, 52),
                    if self.legacy_patch_paused() {
                        "Review required".into()
                    } else if c.needs_review(&self.draft, i) {
                        "Review (Off)".into()
                    } else {
                        state(c.state(&self.draft, i), c.mods[i].1)
                    },
                )
            }
            Row::DiscardStale => (
                "Discard unmatched saved patch choices".into(),
                String::new(),
            ),
            Row::Save => ("Save for this game".into(), String::new()),
            Row::PlayOnce => ("Play once without saving".into(), String::new()),
            Row::Reset => ("Reset to Kyty and CatTree defaults".into(), String::new()),
        }
    }
}
fn option_rect(i: usize) -> Rect {
    Rect::new(250, OPTION_Y + i as i32 * OPTION_STEP, 780, 35)
}
fn option_hit(p: (i32, i32), first: usize, len: usize) -> Option<usize> {
    (0..OPTION_ROWS)
        .find(|&i| first + i < len && option_rect(i).contains_point(p))
        .map(|i| first + i)
}

struct OptionsJob {
    selected: usize,
    stop: std::sync::Arc<AtomicBool>,
    done: std::sync::mpsc::Receiver<std::io::Result<(Overrides, OptionsView)>>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl OptionsJob {
    fn start(cfg: &Config, launch: &Launch, selected: usize) -> Self {
        let (send, done) = std::sync::mpsc::channel();
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let launch = launch.clone();
        let cfg = cfg.clone();
        let thread = std::thread::spawn(move || {
            let _ = send.send(library::options_view(&cfg, &launch, &flag));
        });
        Self {
            selected,
            stop,
            done,
            thread: Some(thread),
        }
    }
}
impl Drop for OptionsJob {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub fn run(
    cfg: &Config,
    is_demo: bool,
    selected: Option<&Path>,
    status: &str,
    frame: Option<&Path>,
    fullscreen: bool,
    mut resident: Option<Resident>,
) -> Result<Option<Launch>> {
    let sdl = sdl3::init()?;
    let video = sdl.video()?;
    let mut pads = Controllers::new(sdl.gamepad()?);
    let mut inputs = InputSettings::load(is_demo);
    let mut inputs_from = Page::Home;
    let mut control_row_selected = 0;
    let mut controller = pads.active_status();
    let mut clock = hud::Clock::local();
    let mut checked_header = Instant::now();
    let mut builder = video.window("CatTree", 1280, 536);
    builder.resizable().position_centered().high_pixel_density();
    if fullscreen {
        builder.fullscreen();
    }
    let mut c = builder.build()?.into_canvas();
    // Canvas::output_size reports the current logical size after it is set.
    let mut layout = Layout::for_output(c.window().size_in_pixels());
    layout.apply(&mut c)?;
    c.set_blend_mode(BlendMode::Blend);
    let tc = c.texture_creator();
    let bg = backdrop(&tc)?;
    let mut text = Typeface::new()?;
    let mut games = if is_demo { demo() } else { library::scan(cfg) };
    let mut i = selected
        .and_then(|p| games.iter().position(|g| g.launch.path == p))
        .unwrap_or(0);
    let mut first = i.saturating_sub(PER_ROW - 1);
    let mut page = Page::Home;
    let mut home_focus = HomeFocus::initial(!games.is_empty());
    let mut menu: Option<GameMenu> = None;
    let mut trophies = trophy_view::View::default();
    let mut options_job: Option<OptionsJob> = None;
    let mut notice = short(status, 84);
    let mut last_motion = Instant::now();
    let mut animate_at = Instant::now();
    let mut dirty = true;
    let mut event = sdl.event_pump()?;
    let mut cover: HashMap<usize, Option<Texture<'_>>> = HashMap::new();
    let mut resolved_titles = HashSet::new();
    let mut tile_page = None;
    let mut tile_job: Option<TileJob> = None;

    let mut axes = HashMap::new();
    let mut draw_at = Instant::now();
    let mut media_index = None;
    let mut media_entry = Instant::now();
    let mut media_attempted = false;
    let mut job: Option<Job> = None;
    let mut hero: Option<Texture<'_>> = None;
    let mut audio: Option<AudioStreamOwner> = None;
    let mut play_music = cfg.title_music && cfg.title_music_volume != 0;
    let mut hidden_for_game = false;
    loop {
        let mut launch_result = None;
        if let Some(session) = &mut resident {
            match session.poll() {
                Some(game_session::Update::Ready(prepared)) => {
                    if session.standalone_gamescope {
                        // Unmap the XWayland surface before giving Kyty the display.
                        // If that fails, do not leave two fullscreen clients competing.
                        if !c.window_mut().hide() {
                            launch_result = Some(format!(
                                "Cannot hide CatTree for Kyty: {}",
                                sdl3::get_error()
                            ));
                        } else {
                            hidden_for_game = true;
                            pads.clear();
                            axes.clear();
                        }
                    }
                    if launch_result.is_none() {
                        match session.spawn(prepared) {
                            Ok(()) => {
                                notice =
                                    "Kyty is running. Finish the game before launching another."
                                        .into();
                                if let Some(m) = &mut menu {
                                    m.status = notice.clone();
                                }
                                dirty = true;
                            }
                            Err(e) => launch_result = Some(game_session::summary(Err(e))),
                        }
                    }
                }
                Some(game_session::Update::Finished(status)) => launch_result = Some(status),
                None => {}
            }
        }
        if let Some(status) = launch_result {
            if !status.is_empty() {
                eprintln!("{status}");
            }
            notice = short(&status, 84);
            if let Some(m) = &mut menu {
                m.status = notice.clone();
            }
            media_index = None;
            if hidden_for_game {
                hidden_for_game = false;
                pads = Controllers::new(sdl.gamepad()?);
                controller = pads.active_status();
                if !c.window_mut().show() {
                    return Err(format!("Cannot restore CatTree: {}", sdl3::get_error()).into());
                }
                layout = Layout::for_output(c.window().size_in_pixels());
                layout.apply(&mut c)?;
                // Do not force focus; let the active compositor choose it normally.
            }
            dirty = true;
        }
        let game_busy = resident.as_ref().is_some_and(Resident::busy);
        if hidden_for_game {
            // Never present while unmapped; continue pumping SDL and polling the game.
            event.wait_event_timeout_ms(32);
            continue;
        }
        if inputs.tick() {
            dirty = true;
        }
        if checked_header.elapsed() >= Duration::from_secs(1) {
            checked_header = Instant::now();
            let (local, observed) = (hud::Clock::local(), pads.active_status());
            if local != clock || observed != controller {
                clock = local;
                controller = observed;
                dirty = true;
            }
        }
        if let Some(pending) = &options_job {
            if i != pending.selected || page != Page::Home || home_focus != HomeFocus::Options {
                options_job = None;
                notice.clear();
                dirty = true;
            } else {
                let result = match pending.done.try_recv() {
                    Ok(result) => Some(result),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => {
                        Some(Err(std::io::Error::other("options could not be read")))
                    }
                };
                if let Some(result) = result {
                    options_job = None;
                    notice.clear();
                    match result {
                        Ok((draft, view)) => {
                            menu = Some(GameMenu::new(draft, view));
                            page = Page::Options;
                        }
                        Err(e) => notice = short(&format!("Cannot open game options: {e}"), 84),
                    }
                    dirty = true;
                }
            }
        }
        if !is_demo && !games.is_empty() && tile_page != Some(first) {
            // Do not inspect every archive at launch; prioritize the selected tile.
            tile_job = None;
            tile_page = Some(first);
            let last = (first + PER_ROW).min(games.len());
            let requests = std::iter::once(i)
                .chain((first..last).filter(|&j| j != i))
                .map(|j| TileRequest::new(j, &games[j], &resolved_titles, &cover))
                .filter(|task| task.needs_cover || task.needs_details)
                .collect::<Vec<_>>();
            if frame.is_some() {
                for request in requests {
                    request.read(cfg, &AtomicBool::new(false), |update| {
                        apply_tile_update(
                            update,
                            &mut games,
                            &mut resolved_titles,
                            &mut cover,
                            &tc,
                        );
                        true
                    });
                }
            } else if !requests.is_empty() {
                tile_job = Some(TileJob::start(cfg, requests));
            }
        }
        if let Some(worker) = &tile_job {
            loop {
                match worker.updates.try_recv() {
                    Ok(update) => {
                        dirty |= apply_tile_update(
                            update,
                            &mut games,
                            &mut resolved_titles,
                            &mut cover,
                            &tc,
                        );
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        tile_job = None;
                        break;
                    }
                }
            }
        }

        if !game_busy && !is_demo && !games.is_empty() {
            if media_index != Some(i) {
                audio = None;
                job = None;
                media_index = Some(i);
                media_entry = Instant::now();
                media_attempted = false;
                hero = None;
                dirty = true;
            }
            if frame.is_some() && !media_attempted {
                media_attempted = true;
                if let Some(rgba) = title_media::artwork(
                    &games[i].launch.path,
                    &cfg.emulator,
                    &AtomicBool::new(false),
                ) {
                    hero = texture(&tc, rgba.width(), rgba.height(), &rgba).ok();
                }
            } else if !media_attempted && media_entry.elapsed() >= Duration::from_millis(220) {
                media_attempted = true;
                job = Some(Job::start(
                    games[i].launch.path.clone(),
                    cfg.emulator.clone(),
                    play_music,
                ));
            }
            let mut finished = false;
            if let Some(worker) = &job {
                loop {
                    match worker.updates.try_recv() {
                        Ok(Update::Art(rgba)) => {
                            hero = texture(&tc, rgba.width(), rgba.height(), &rgba).ok();
                            dirty = true;
                        }
                        Ok(Update::Music(pcm)) if play_music => {
                            audio = play_preview(&sdl, pcm, cfg.title_music_volume);
                        }
                        Ok(Update::Music(_)) => (),
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            finished = true;
                            break;
                        }
                    }
                }
            }
            if finished {
                job = None;
            }
        }

        dirty |= trophies.poll();
        if (dirty || animate_at.elapsed() < Duration::from_millis(190))
            && (frame.is_some() || draw_at.elapsed() >= Duration::from_millis(15))
        {
            draw_at = Instant::now();
            cover.retain(|j, _| *j >= first && *j < first + PER_ROW);
            draw(
                &mut c,
                layout,
                &tc,
                &mut text,
                &bg,
                hero.as_ref(),
                &cover,
                &games,
                i,
                first,
                page,
                home_focus,
                menu.as_ref(),
                &mut trophies,
                &notice,
                animate_at.elapsed(),
                is_demo,
                play_music,
                &inputs,
                &pads,
                clock,
                controller.as_ref(),
                control_row_selected,
            )?;
            if let Some(path) = frame {
                c.set_viewport(None);
                c.read_pixels(None)?.save_bmp(path)?;
                return Ok(None);
            }
            c.present();
            dirty = false;
        }
        let active = dirty || animate_at.elapsed() < Duration::from_millis(190);
        let cursor = sdl.mouse();
        if last_motion.elapsed() > Duration::from_secs(3) {
            cursor.show_cursor(false);
        }
        let loading = game_busy
            || trophies.worker.is_some()
            || options_job.is_some()
            || tile_job.is_some()
            || (!is_demo && !games.is_empty() && (!media_attempted || job.is_some()));
        let Some(e) = event.wait_event_timeout_ms(if active {
            12
        } else if loading {
            32
        } else {
            260
        }) else {
            continue;
        };
        let act = match e {
            Event::Quit { .. } => Act::Quit,
            Event::Window {
                win_event: sdl3::event::WindowEvent::FocusLost,
                ..
            } => {
                // Input capture is focus-sensitive; title media is not.
                if inputs.capture.is_some() {
                    inputs.cancel("Window lost focus. Mapping cancelled.");
                    dirty = true;
                }
                Act::None
            }
            Event::Window { .. } => {
                let next = Layout::for_output(c.window().size_in_pixels());
                if next != layout {
                    layout = next;
                    layout.apply(&mut c)?;
                }
                dirty = true;
                Act::None
            }
            Event::KeyDown {
                keycode: Some(k),
                repeat,
                ..
            } => {
                if inputs.capture.is_some() {
                    if !repeat {
                        if k == Keycode::Escape {
                            inputs.cancel("Mapping cancelled.");
                        } else {
                            inputs.record(Input::Key(k), is_demo);
                        }
                        dirty = true;
                    }
                    Act::None
                } else if k == Keycode::Escape {
                    if repeat { Act::None } else { Act::Back }
                } else {
                    Prompts {
                        pads: &pads,
                        bindings: &inputs.bindings,
                    }
                    .action(Input::Key(k))
                    .filter(|a| !repeat || a.repeats())
                    .map_or(Act::None, Act::from)
                }
            }
            Event::GamepadAdded { which, .. } => {
                if pads.add(which) {
                    controller = pads.active_status();
                    dirty = true;
                }
                Act::None
            }
            Event::GamepadRemoved { which, .. } => {
                if pads.remove(which) {
                    if pads.active_id().is_none() && inputs.capture.is_some() && inputs.device == 0
                    {
                        inputs.cancel("Controller disconnected. No changes made.");
                    }
                    controller = pads.active_status();
                    dirty = true;
                }
                axes.retain(|(id, _), _| *id != which);
                Act::None
            }
            Event::GamepadRemapped { .. } => {
                dirty = true;
                Act::None
            }
            Event::GamepadButtonDown { which, button, .. } => {
                let old = pads.active_id();
                if !pads.note_activity(which) {
                    continue;
                }
                if old != pads.active_id() {
                    controller = pads.active_status();
                    dirty = true;
                }
                if inputs.capture.is_some() {
                    // Capture the physical button; this event must not also navigate or launch.
                    inputs.record(Input::Button(button), is_demo);
                    dirty = true;
                    Act::None
                } else {
                    Prompts {
                        pads: &pads,
                        bindings: &inputs.bindings,
                    }
                    .action(Input::Button(button))
                    .map_or(Act::None, Act::from)
                }
            }
            Event::GamepadAxisMotion {
                which,
                axis: axis @ (Axis::LeftX | Axis::LeftY),
                value,
                ..
            } => {
                let vertical = axis == Axis::LeftY;
                let old = axes.entry((which, vertical)).or_insert(0);
                let next = if value > 17000 {
                    1
                } else if value < -17000 {
                    -1
                } else if value.abs_diff(0) < 8000 {
                    0
                } else {
                    *old
                };
                let a = if next != *old {
                    match next {
                        -1 if vertical => Act::Up,
                        1 if vertical => Act::Down,
                        -1 => Act::Prev,
                        1 => Act::Next,
                        _ => Act::None,
                    }
                } else {
                    Act::None
                };
                *old = next;
                if matches!(a, Act::None) || inputs.capture.is_some() {
                    Act::None
                } else {
                    let old = pads.active_id();
                    if !pads.note_activity(which) {
                        continue;
                    }
                    if old != pads.active_id() {
                        controller = pads.active_status();
                        dirty = true;
                    }
                    a
                }
            }
            Event::MouseMotion { x, y, .. } => {
                last_motion = Instant::now();
                cursor.show_cursor(true);
                if page == Page::Inputs && inputs.capture.is_none() && inputs.edit.is_none() {
                    let p = layout::pointer(&c, x, y);
                    if let Some(row) =
                        (0..input_settings::ROWS).find(|&j| input_row(j).contains_point(p))
                        && inputs.first + row != inputs.selected
                    {
                        inputs.select(inputs.first + row);
                        dirty = true;
                    }
                } else if page == Page::Options {
                    if let Some(m) = &mut menu
                        && let Some(j) = option_hit(layout::pointer(&c, x, y), m.first, m.len())
                    {
                        m.select(j);
                        dirty = true;
                    }
                } else if page == Page::Home {
                    let p = layout::pointer(&c, x, y);
                    if let Some(entry) = home_hit(p, !games.is_empty()) {
                        dirty |= home_focus != entry;
                        home_focus = entry;
                    } else if let Some(j) = card_hit(p, first, games.len()) {
                        dirty |= home_focus != HomeFocus::Rail || i != j;
                        home_focus = HomeFocus::Rail;
                        if i != j {
                            i = j;
                            animate_at = Instant::now();
                        }
                    }
                }
                Act::None
            }
            Event::MouseButtonDown {
                mouse_btn: MouseButton::Left,
                clicks,
                x,
                y,
                ..
            } => {
                let p = layout::pointer(&c, x, y);
                if page == Page::Inputs {
                    if input_back().contains_point(p) {
                        Act::Back
                    } else if inputs.capture.is_some() {
                        Act::None
                    } else if inputs.edit.is_some() {
                        (0..3)
                            .find(|&index| input_edit(index).contains_point(p))
                            .map_or(Act::None, Act::InputEdit)
                    } else if let Some(tab) =
                        (0..DEVICES.len()).find(|&j| input_tab(j).contains_point(p))
                    {
                        Act::InputDevice(tab)
                    } else if let Some(row) =
                        (0..input_settings::ROWS).find(|&j| input_row(j).contains_point(p))
                        && inputs.first + row <= Action::ALL.len()
                    {
                        Act::InputRow(inputs.first + row)
                    } else {
                        Act::None
                    }
                } else if page == Page::Options {
                    if options_back().contains_point(p) {
                        Act::Back
                    } else if let Some(section) = option_tab_hit(p) {
                        Act::OptionTab(section)
                    } else {
                        menu.as_ref()
                            .and_then(|m| option_hit(p, m.first, m.len()))
                            .map_or(Act::None, Act::OptionRow)
                    }
                } else if page == Page::Control {
                    if control_row(0).contains_point(p) {
                        control_row_selected = 0;
                        Act::ToggleMusic
                    } else if control_row(1).contains_point(p) {
                        control_row_selected = 1;
                        Act::OpenInputs
                    } else {
                        Act::Back
                    }
                } else if page == Page::Trophies {
                    match trophies.hit(p) {
                        Some(trophy_view::Click::Back) => Act::Back,
                        Some(trophy_view::Click::Page(false)) => Act::Prev,
                        Some(trophy_view::Click::Page(true)) => Act::Next,
                        Some(trophy_view::Click::Select(i)) => Act::TrophyRow(i),
                        None => Act::None,
                    }
                } else if page != Page::Home {
                    Act::Back
                } else if let Some(entry) = home_hit(p, !games.is_empty()) {
                    home_focus = entry;
                    Act::Home(entry)
                } else if let Some(j) = card_hit(p, first, games.len()) {
                    home_focus = HomeFocus::Rail;
                    i = j;
                    dirty = true;
                    if clicks > 1 {
                        Act::Home(HomeFocus::Rail)
                    } else {
                        Act::None
                    }
                } else {
                    Act::None
                }
            }
            Event::MouseButtonDown { mouse_btn, .. } => {
                if inputs.capture.is_some() {
                    inputs.record(Input::Mouse(mouse_btn), is_demo);
                    dirty = true;
                    Act::None
                } else {
                    inputs
                        .bindings
                        .action(Input::Mouse(mouse_btn))
                        .map_or(Act::None, Act::from)
                }
            }
            Event::MouseWheel { y, .. } if y != 0.0 && inputs.capture.is_none() => {
                if matches!(
                    page,
                    Page::Options | Page::Inputs | Page::Control | Page::Trophies
                ) {
                    if y > 0.0 { Act::Up } else { Act::Down }
                } else {
                    if page == Page::Home && !games.is_empty() {
                        dirty |= home_focus != HomeFocus::Rail;
                        home_focus = HomeFocus::Rail;
                    }
                    if y > 0.0 { Act::Prev } else { Act::Next }
                }
            }
            _ => Act::None,
        };
        let act = match (act, page, control_row_selected) {
            (Act::Play, Page::Home, _) => Act::Home(home_focus),
            (Act::Play, Page::Control, 0) => Act::ToggleMusic,
            (Act::Play, Page::Control, _) => Act::OpenInputs,
            (act, _, _) => act,
        };
        let mut launch_request = None;
        if game_busy
            && (matches!(act, Act::Quit) || (matches!(act, Act::Back) && page == Page::Home))
        {
            notice = "Close Kyty first, then exit CatTree.".into();
            if let Some(m) = &mut menu {
                m.status = notice.clone();
            }
            dirty = true;
            continue;
        }
        match act {
            act if page == Page::Inputs => {
                match act {
                    Act::Quit => return Ok(None),
                    Act::Back if inputs.capture.is_some() => inputs.cancel("Mapping cancelled."),
                    Act::Back if inputs.edit.is_some() => inputs.edit = None,
                    Act::Back => page = inputs_from,
                    Act::Prev | Act::Next | Act::Up | Act::Down if inputs.edit.is_some() => {
                        let edit = inputs.edit.unwrap_or_default();
                        inputs.edit = Some(if matches!(act, Act::Prev | Act::Up) {
                            edit.saturating_sub(1)
                        } else {
                            (edit + 1).min(2)
                        });
                    }
                    Act::Play | Act::InputEdit(_) if inputs.edit.is_some() => {
                        let edit = match act {
                            Act::InputEdit(row) => row,
                            _ => inputs.edit.unwrap_or_default(),
                        };
                        if edit == 0 {
                            inputs.activate(pads.active_id().is_some(), is_demo);
                        } else {
                            inputs.change_current(edit == 2, is_demo);
                            inputs.edit = None;
                        }
                    }
                    Act::Up => inputs.select(inputs.selected.saturating_sub(1)),
                    Act::Down => inputs.select(inputs.selected + 1),
                    Act::Prev => inputs.choose_device(inputs.device.saturating_sub(1)),
                    Act::Next => inputs.choose_device(inputs.device + 1),
                    Act::InputDevice(index) => inputs.choose_device(index),
                    Act::Play | Act::InputRow(_) => {
                        if let Act::InputRow(index) = act {
                            inputs.select(index);
                        }
                        if inputs.selected == Action::ALL.len() {
                            inputs.activate(pads.active_id().is_some(), is_demo);
                        } else {
                            inputs.edit = Some(0);
                        }
                    }
                    _ => continue,
                }
                dirty = true;
            }
            Act::Up | Act::Down if page == Page::Trophies => {
                dirty |= trophies.step(matches!(act, Act::Down));
            }
            Act::Prev | Act::Next if page == Page::Trophies => {
                dirty |= trophies.turn(matches!(act, Act::Next));
            }
            Act::TrophyRow(index) if page == Page::Trophies => {
                dirty |= trophies.select(index);
            }
            Act::Home(HomeFocus::Inputs) | Act::OpenInputs => {
                inputs_from = page;
                inputs.open(pads.active_id().is_some());
                page = Page::Inputs;
                dirty = true;
            }
            Act::Up | Act::Down if page == Page::Control => {
                control_row_selected = usize::from(matches!(act, Act::Down));
                dirty = true;
            }
            Act::Up | Act::Down if page == Page::Home => {
                let next = home_focus.vertical(matches!(act, Act::Down), !games.is_empty());
                dirty |= home_focus != next;
                home_focus = next;
            }
            Act::Home(HomeFocus::Options) if !games.is_empty() => {
                let opened = if is_demo {
                    Ok((
                        Overrides::default(),
                        OptionsView {
                            base_screen: cfg.screen,
                            base_switches: [false; TOGGLES.len()],
                            warning: None,
                            cheats: Err("No local cheat file in preview"),
                        },
                    ))
                } else if games[i].launch.path.is_file() {
                    if options_job.is_none() {
                        options_job = Some(OptionsJob::start(cfg, &games[i].launch, i));
                        notice = "Reading game options…".into();
                        dirty = true;
                    }
                    continue;
                } else {
                    library::options_view(cfg, &games[i].launch, &AtomicBool::new(false))
                };
                match opened {
                    Ok((draft, view)) => {
                        menu = Some(GameMenu::new(draft, view));
                        page = Page::Options;
                    }
                    Err(e) => notice = short(&format!("Cannot open game options: {e}"), 84),
                }
                dirty = true;
            }
            act if page == Page::Options => {
                let m = menu.as_mut().expect("options page has a menu");
                let g = &games[i].launch;
                match act {
                    Act::Quit => return Ok(None),
                    Act::Back => {
                        page = Page::Home;
                        menu = None;
                    }
                    Act::Up | Act::Down => m.vertical(matches!(act, Act::Down)),
                    Act::Prev | Act::Next => {
                        m.horizontal(if matches!(act, Act::Prev) { -1 } else { 1 });
                    }
                    Act::OptionTab(section) => m.switch(section),
                    Act::Play if m.page_focus => m.select(m.row),
                    Act::Play | Act::OptionRow(_) => {
                        if let Act::OptionRow(row) = act {
                            m.select(row);
                        }
                        let row = m.row(m.row);
                        match row {
                            Row::DiscardStale => m.discard_stale(),
                            Row::Save | Row::Reset if is_demo => {
                                m.status = "Preview only; nothing was saved.".into()
                            }
                            Row::Save | Row::Reset => {
                                let reset = matches!(row, Row::Reset);
                                let draft = if reset {
                                    Overrides::default()
                                } else {
                                    m.draft.clone()
                                };
                                match game_options::save(&cfg.options_dir, &g.path, &draft) {
                                    Ok(()) => {
                                        m.draft = draft;
                                        m.status = if reset {
                                            "Reset to defaults."
                                        } else {
                                            "Saved for this game."
                                        }
                                        .into();
                                    }
                                    Err(e) => m.status = short(&format!("Could not save: {e}"), 84),
                                }
                            }
                            Row::PlayOnce if is_demo => {
                                m.status = "Preview only; no game to launch.".into()
                            }
                            Row::PlayOnce => {
                                let mut launch = g.clone();
                                launch.once = Some(m.draft.clone());
                                launch_request = Some(launch);
                            }
                            _ => m.cycle(row, 1),
                        }
                    }
                    _ => continue,
                }
                dirty = true;
            }
            Act::Prev | Act::Next if page == Page::Home && home_focus != HomeFocus::Rail => {
                let next = home_focus.horizontal(matches!(act, Act::Next), !games.is_empty());
                dirty |= home_focus != next;
                home_focus = next;
            }
            Act::Prev | Act::Next if page == Page::Home && !games.is_empty() => {
                let j = if matches!(act, Act::Prev) {
                    i.saturating_sub(1)
                } else {
                    (i + 1).min(games.len() - 1)
                };
                if i != j {
                    i = j;
                    if i < first {
                        first = i;
                    }
                    if i >= first + PER_ROW {
                        first = i - (PER_ROW - 1);
                    }
                    animate_at = Instant::now();
                    dirty = true;
                }
            }
            Act::Home(HomeFocus::Rail | HomeFocus::Play) if !games.is_empty() => {
                if is_demo {
                    notice = "Preview only. Run without --demo to launch your games.".into();
                    dirty = true;
                } else {
                    launch_request = Some(games[i].launch.clone());
                }
            }
            Act::Back if page != Page::Home => {
                if page == Page::Trophies {
                    trophies.close();
                }
                page = Page::Home;
                dirty = true;
            }
            Act::Home(HomeFocus::Trophies) if !games.is_empty() => {
                trophies.open(cfg, &games[i], is_demo);
                page = Page::Trophies;
                dirty = true;
            }
            Act::ToggleMusic if !is_demo => {
                play_music = !play_music && cfg.title_music_volume != 0;
                audio = None;
                if play_music {
                    job = None;
                    media_entry = Instant::now();
                    media_attempted = false;
                }
                notice = if play_music {
                    "Title music on".into()
                } else {
                    "Title music off".into()
                };
                dirty = true;
            }
            Act::Home(HomeFocus::Control) => {
                controller = pads.active_status();
                control_row_selected = 0;
                page = Page::Control;
                dirty = true;
            }
            Act::Back if options_job.is_some() => {
                options_job = None;
                notice.clear();
                dirty = true;
            }
            Act::Quit | Act::Back => return Ok(None),
            _ => {}
        }
        if let Some(launch) = launch_request {
            if let Some(session) = &mut resident {
                if session.busy() {
                    notice = "A game is already starting or running.".into();
                } else {
                    match session.start(cfg, launch) {
                        Ok(()) => {
                            drop(audio.take());
                            if let Some(worker) = job.take() {
                                worker.cancel_async();
                            }
                            notice = "Preparing Kyty…".into();
                        }
                        Err(e) => notice = short(&game_session::summary(Err(e)), 84),
                    }
                }
                if let Some(m) = &mut menu {
                    m.status = notice.clone();
                }
                dirty = true;
            } else {
                drop(audio.take());
                drop(job.take());
                pads.clear();
                return Ok(Some(launch));
            }
        }
    }
}
fn play_preview(sdl: &sdl3::Sdl, pcm: Vec<u8>, volume: u8) -> Option<AudioStreamOwner> {
    let subsystem = sdl.audio().ok()?;
    let spec = AudioSpec {
        freq: Some(title_media::PCM_HZ),
        channels: Some(title_media::PCM_CHANNELS),
        format: Some(AudioFormat::S16LE),
    };
    let stream = subsystem
        .default_playback_device()
        .open_device_stream(Some(&spec))
        .ok()?;
    stream.set_gain(f32::from(volume) / 100.0).ok()?;
    stream.put_data(&pcm).ok()?;
    stream.flush().ok()?;
    stream.resume().ok()?;
    Some(stream)
}
#[allow(clippy::too_many_arguments)]
fn draw<'a>(
    c: &mut Screen,
    layout: Layout,
    tc: &'a Creator,
    text: &mut Typeface<'a>,
    bg: &Texture<'_>,
    hero: Option<&Texture<'_>>,
    cover: &HashMap<usize, Option<Texture<'_>>>,
    games: &[Game],
    i: usize,
    first: usize,
    page: Page,
    home_focus: HomeFocus,
    menu: Option<&GameMenu>,
    trophies: &mut trophy_view::View<'a>,
    status: &str,
    elapsed: Duration,
    is_demo: bool,
    play_music: bool,
    inputs: &InputSettings,
    pads: &Controllers,
    clock: Option<hud::Clock>,
    controller: Option<&ControllerStatus>,
    control_row_selected: usize,
) -> Result<()> {
    text.set_pixel_scale(layout.pixel_scale());
    c.set_viewport(None);
    c.set_draw_color(Color::RGB(7, 12, 24));
    c.clear();
    let full = layout.full();
    c.copy(bg, None, full)?;
    if let Some(hero) = hero {
        let q = hero.query();
        c.copy(hero, layout.cover(q.width, q.height), full)?;
        // Darken under the cards and labels; leave the top-right art visible.
        for band in 0..16 {
            let opacity = 75 + band * 9;
            let y0 = full.height() * u32::from(band) / 16;
            let y1 = full.height() * (u32::from(band) + 1) / 16;
            fill(
                c,
                Rect::new(0, y0 as i32, full.width(), y1 - y0),
                Color::RGBA(3, 10, 24, opacity),
            )?;
        }
    }
    let content = layout.content();
    c.set_viewport(Rect::new(content.x(), 0, W, H));
    let white = (241, 248, 255);
    let pale = (164, 185, 215);
    let accent = (134, 199, 255);
    text.draw(c, tc, "catTREE", 20, (64, 33), white)?;
    text.draw(
        c,
        tc,
        if is_demo { "PREVIEW" } else { "LIBRARY" },
        14,
        (184, 39),
        pale,
    )?;
    c.set_viewport(content);
    let prompts = Prompts {
        pads,
        bindings: &inputs.bindings,
    };
    if games.is_empty() {
        text.draw(c, tc, "Your library is empty", 34, (64, 173), white)?;
        text.draw(
            c,
            tc,
            "Add a game folder containing eboot.bin or a .zar to ~/Games/PS5.",
            19,
            (64, 228),
            pale,
        )?;
        text.draw(
            c,
            tc,
            "Other locations can be set in config.json.",
            17,
            (64, 261),
            pale,
        )?;
    }
    for (j, g) in games.iter().enumerate().skip(first).take(PER_ROW) {
        let x = START + (j - first) as i32 * STEP;
        let palette = [
            (32, 87, 121),
            (82, 53, 120),
            (30, 109, 112),
            (112, 63, 83),
            (45, 83, 147),
            (85, 72, 120),
            (51, 100, 98),
        ];
        let (r, b, k) = palette[j % palette.len()];
        let lift = if i == j {
            ((elapsed.as_secs_f32() / 0.17).clamp(0.0, 1.0).sqrt() * 6.0) as i32
        } else {
            0
        };
        let y = CARD_Y - lift;
        if i == j {
            fill(
                c,
                Rect::new(x - 4, y - 4, CARD_W + 8, CARD_H + 8),
                if home_focus == HomeFocus::Rail {
                    Color::RGB(140, 204, 255)
                } else {
                    Color::RGB(71, 105, 147)
                },
            )?;
        }
        fill(c, Rect::new(x, y, CARD_W, CARD_H), Color::RGB(r, b, k))?;
        if let Some(Some(t)) = cover.get(&j) {
            let q = t.query();
            let side = q.width.min(q.height);
            let crop = Rect::new(
                ((q.width - side) / 2) as i32,
                ((q.height - side) / 2) as i32,
                side,
                side,
            );
            c.copy(t, crop, Rect::new(x, y, CARD_W, CARD_H))?;
        } else {
            for l in 0..4 {
                let o = l * 21;
                fill(
                    c,
                    Rect::new(x + o, y + o, CARD_W - o as u32, CARD_H - o as u32),
                    Color::RGBA(178, 214, 255, 16),
                )?;
            }
            let initial = g
                .name
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string();
            text.draw(c, tc, &initial, 54, (x + 47, y + 35), white)?;
        }
        fill(
            c,
            Rect::new(x, y + 117, CARD_W, 30),
            Color::RGBA(5, 13, 24, 212),
        )?;
        text.draw(c, tc, &short(&g.name, 16), 12, (x + 8, y + 123), white)?;
    }
    if let Some(g) = games.get(i) {
        let title = text.fit(&g.name, 42, 1048.0);
        text.draw(c, tc, &title, 42, (64, 287), white)?;
        let trophy_status = if g.trophies.is_empty() {
            "No local trophy records".into()
        } else {
            format!("{} trophies unlocked", g.unlocked())
        };
        text.draw(
            c,
            tc,
            &format!("{}   /   {}", short(&g.launch.id, 25), trophy_status),
            17,
            (65, 343),
            pale,
        )?;
        text.draw(
            c,
            tc,
            &format!("{:02} / {:02}", i + 1, games.len()),
            15,
            (1136, 302),
            pale,
        )?;
    }
    for (index, &entry) in HomeFocus::entries(!games.is_empty()).iter().enumerate() {
        let rect = home_entry(index);
        let focused = home_focus == entry;
        fill(
            c,
            rect,
            if focused {
                Color::RGB(214, 236, 255)
            } else {
                Color::RGBA(126, 166, 214, 80)
            },
        )?;
        text.draw(
            c,
            tc,
            entry.label(),
            18,
            (rect.x() + 18, rect.y() + 11),
            if focused { (15, 28, 47) } else { white },
        )?;
    }
    if !status.is_empty() {
        text.draw(c, tc, status, 15, (64, 445), accent)?;
    }
    c.set_viewport(None);
    let footer_y = full.height() as i32 - 63;
    fill(
        c,
        Rect::new(0, footer_y, full.width(), 63),
        Color::RGBA(4, 10, 21, 213),
    )?;
    draw_prompt_row(
        c,
        tc,
        text,
        &prompts,
        (content.x() + 64, footer_y + 18),
        &[
            (
                &[Action::Up, Action::Down, Action::Prev, Action::Next],
                "Move",
            ),
            (&[Action::Play], "Select"),
            (&[Action::Back], "Back"),
        ],
        pale,
    )?;
    if page != Page::Home {
        fill(c, full, Color::RGBA(3, 7, 14, 188))?;
    }
    hud::draw(c, tc, text, full.right() - 64, clock, controller)?;
    // Mouse events also use this viewport. SDL converts window coordinates
    // into it, including any display scaling and fractional margins.
    c.set_viewport(content);
    if page != Page::Home {
        if page == Page::Inputs {
            return draw_input_settings(c, tc, text, inputs, &prompts);
        }
        if page == Page::Trophies {
            return trophies.draw(c, tc, text, &games[i].name, &prompts);
        }
        if let Some(m) = menu.filter(|_| page == Page::Options) {
            let rect = Rect::new(227, 63, 826, 411);
            fill(c, rect, Color::RGB(16, 28, 47))?;
            c.set_draw_color(Color::RGB(75, 114, 164));
            c.draw_rect(rect)?;
            text.draw(c, tc, "Game Options", 27, (250, 70), white)?;
            text.draw(c, tc, &short(&games[i].name, 48), 15, (251, 109), accent)?;
            fill(c, options_back(), Color::RGB(38, 59, 90))?;
            text.draw(c, tc, "Back", 16, (930, 95), white)?;
            for section in GameSection::ALL {
                let r = option_tab(section);
                let active = section == m.section;
                let focused = active && m.page_focus;
                fill(
                    c,
                    r,
                    if focused {
                        Color::RGB(214, 236, 255)
                    } else if active {
                        Color::RGB(61, 94, 139)
                    } else {
                        Color::RGB(24, 39, 64)
                    },
                )?;
                text.draw(
                    c,
                    tc,
                    section.label(),
                    16,
                    (r.x() + 12, r.y() + 4),
                    if focused { (15, 28, 47) } else { white },
                )?;
            }
            for (slot, j) in (m.first..m.len()).take(OPTION_ROWS).enumerate() {
                let r = option_rect(slot);
                fill(
                    c,
                    r,
                    if !m.page_focus && j == m.row {
                        Color::RGB(61, 94, 139)
                    } else {
                        Color::RGB(24, 39, 64)
                    },
                )?;
                let (name, value) = m.label(m.row(j));
                text.draw(c, tc, &name, 16, (r.x() + 12, r.y() + 6), white)?;
                text.draw(c, tc, &value, 16, (r.x() + 575, r.y() + 6), accent)?;
            }
            text.draw(c, tc, &short(&m.message(), 75), 14, (251, 419), accent)?;
            let groups: &[(&[Action], &str)] = if m.page_focus {
                &[
                    (&[Action::Prev, Action::Next], "Switch page"),
                    (&[Action::Down, Action::Play], "Entries"),
                    (&[Action::Back], "Back"),
                ]
            } else {
                &[
                    (&[Action::Up, Action::Down], "Move"),
                    (&[Action::Prev, Action::Next], "Edit"),
                    (&[Action::Play], "Select"),
                    (&[Action::Back], "Back"),
                ]
            };
            draw_prompt_row(c, tc, text, &prompts, (251, 443), groups, pale)?;
            if !m.page_focus {
                text.draw(c, tc, "Up from first row: Pages", 13, (777, 146), pale)?;
            }
            text.draw(
                c,
                tc,
                &format!("{}/{}", m.row + 1, m.len()),
                14,
                (977, 412),
                pale,
            )?;
            return Ok(());
        }
        let rect = Rect::new(227, 108, 826, 322);
        fill(c, rect, Color::RGB(16, 28, 47))?;
        c.set_draw_color(Color::RGB(75, 114, 164));
        c.draw_rect(rect)?;
        if page == Page::Control {
            text.draw(c, tc, "Control Center", 34, (265, 137), white)?;
            text.draw(c, tc, &controller_line(controller), 18, (265, 195), accent)?;
            for (index, label) in [
                if play_music {
                    "Title music: on"
                } else {
                    "Title music: off"
                },
                "Input Settings",
            ]
            .into_iter()
            .enumerate()
            {
                let r = control_row(index);
                fill(
                    c,
                    r,
                    if index == control_row_selected {
                        Color::RGB(61, 94, 139)
                    } else {
                        Color::RGB(24, 39, 64)
                    },
                )?;
                text.draw(c, tc, label, 18, (279, r.y() + 7), white)?;
            }
            text.draw(
                c,
                tc,
                "Homescreen input only. In-game controls stay with Kyty.",
                15,
                (265, 337),
                pale,
            )?;
        }
        draw_prompt_row(
            c,
            tc,
            text,
            &prompts,
            (265, 373),
            &[(&[Action::Back], "Back")],
            pale,
        )?;
    }
    Ok(())
}

fn demo() -> Vec<Game> {
    [
        "Aster Relay",
        "Coastline Drift",
        "Signal Vale",
        "Night Garden",
        "Cloudbreak",
        "Wavelength",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, name)| Game {
        launch: Launch {
            id: format!("PREVIEW-{i:02}"),
            path: Default::default(),
            once: None,
        },
        name: name.into(),
        art: None,
        trophies: vec![(0, [12, 4, 0, 8, 1, 3][i])],
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_options_pages_keep_the_draft_and_allow_empty_tabs() {
        let mut menu = GameMenu::new(
            Overrides::default(),
            OptionsView {
                base_screen: [3440, 1440],
                base_switches: [false; TOGGLES.len()],
                warning: None,
                cheats: Err("no local patch file"),
            },
        );
        assert_eq!(menu.section, GameSection::Options);
        assert_eq!(menu.row(0), Row::Resolution);
        menu.horizontal(1);
        assert_eq!(menu.draft.screen, Some(RESOLUTIONS[0]));
        menu.vertical(false);
        assert!(menu.page_focus);
        menu.horizontal(1);
        assert_eq!(menu.section, GameSection::Mods);
        assert_eq!(menu.len(), 3);
        assert_eq!(menu.row(0), Row::Save);
        menu.vertical(true);
        assert!(!menu.page_focus);
        menu.vertical(false);
        menu.horizontal(1);
        assert_eq!(menu.section, GameSection::Cheats);
        assert_eq!(menu.row(1), Row::PlayOnce);
        assert_eq!(menu.draft.screen, Some(RESOLUTIONS[0]));
        for section in GameSection::ALL {
            let tab = option_tab(section);
            assert_eq!(option_tab_hit((tab.x() + 4, tab.y() + 4)), Some(section));
        }
    }

    #[test]
    fn game_options_pages_keep_mod_and_cheat_catalog_indices() {
        let path =
            std::env::temp_dir().join(format!("cattree-ui-tabs-{}.json", std::process::id()));
        std::fs::write(
            &path,
            r#"{"id":"PPSA12345","version":"01.000.000","process":"eboot.bin","mods":[
                {"name":"Timer rule","kind":"cheat","enabled":false,"memory":[]},
                {"name":"Display rule","kind":"mod","enabled":false,"memory":[]}
            ]}"#,
        )
        .unwrap();
        let args = ["--game-patch".into(), path.clone().into_os_string()];
        let meta = serde_json::json!({"titleId": "PPSA12345", "contentVersion": "01.000.000"});
        let catalog = game_options::Catalog::read(&args, &meta, None).unwrap();
        std::fs::remove_file(path).unwrap();
        let mut menu = GameMenu::new(
            Overrides::default(),
            OptionsView {
                base_screen: [3440, 1440],
                base_switches: [false; TOGGLES.len()],
                warning: None,
                cheats: Ok(catalog),
            },
        );
        assert_eq!(menu.content_len(), 1 + TOGGLES.len());
        menu.switch(GameSection::Mods);
        assert_eq!(menu.row(0), Row::Patch(1));
        assert_eq!(menu.label(menu.row(0)).0, "Display rule");
        menu.cycle(menu.row(0), 1);
        menu.switch(GameSection::Cheats);
        assert_eq!(menu.row(0), Row::Patch(0));
        assert_eq!(menu.label(menu.row(0)).0, "Timer rule");
        menu.cycle(menu.row(0), 1);
        let catalog = menu.view.cheats.as_ref().unwrap();
        assert_eq!(catalog.state(&menu.draft, 0), Some(true));
        assert_eq!(catalog.state(&menu.draft, 1), Some(true));
        menu.draft = Overrides {
            screen: Some([3440, 1440]),
            cheats: Some(cattree_core::Cheats {
                revision: u64::MAX,
                states: [(0, true)].into(),
                identities: Default::default(),
            }),
            ..Overrides::default()
        };
        assert_eq!(menu.row(0), Row::DiscardStale);
        assert_eq!(menu.label(menu.row(1)).1, "Review required");
        menu.discard_stale();
        assert_eq!(menu.draft.screen, Some([3440, 1440]));
        assert!(menu.draft.cheats.is_none());
        assert_eq!(menu.row(0), Row::Patch(0));
    }

    #[test]
    fn home_title_fits_before_counter_by_rendered_width() {
        let text = Typeface::new().unwrap();
        let narrow = "i".repeat(60);
        let wide = "W".repeat(60);
        assert_eq!(text.fit(&narrow, 42, 1048.0), narrow);
        let fitted = text.fit(&wide, 42, 1048.0);
        assert!(fitted.ends_with('…'));
        assert!(fitted.chars().count() < 44);
        assert_eq!(text.fit("SuperTuxKart", 42, 1048.0), "SuperTuxKart");
    }

    #[test]
    fn resized_text_uses_drawable_pixels_without_changing_logical_fit() {
        let mut text = Typeface::new().unwrap();
        let label = "A long game name to truncate";
        let expected = text.fit(label, 20, 150.0);
        text.set_pixel_scale(Layout::for_output((2560, 1072)).pixel_scale());
        assert_eq!(text.raster_size(20), 40.0);
        assert_eq!(text.fit(label, 20, 150.0), expected);
        text.set_pixel_scale(Layout::for_output((640, 268)).pixel_scale());
        assert_eq!(text.raster_size(20), 10.0);
        assert_eq!(text.fit(label, 20, 150.0), expected);
    }

    #[test]
    fn home_controller_focus_reaches_every_entry_and_clamps() {
        use HomeFocus::*;
        let mut focus = HomeFocus::initial(true);
        assert_eq!(focus, Rail);
        assert_eq!(focus.horizontal(true, true), Rail);
        focus = focus.vertical(true, true);
        for (index, entry) in [Play, Options, Trophies, Control, Inputs]
            .into_iter()
            .enumerate()
        {
            assert_eq!(focus, entry);
            let rect = home_entry(index);
            assert_eq!(home_hit((rect.x() + 4, rect.y() + 4), true), Some(entry));
            focus = focus.horizontal(true, true);
        }
        assert_eq!(focus, Inputs);
        assert_eq!(focus.vertical(false, true), Rail);
    }

    #[test]
    fn empty_home_keeps_global_entries_reachable() {
        use HomeFocus::*;
        let focus = HomeFocus::initial(false);
        assert_eq!(focus, Control);
        assert_eq!(focus.vertical(false, false), Control);
        assert_eq!(focus.vertical(true, false), Control);
        assert_eq!(focus.horizontal(false, false), Control);
        assert_eq!(focus.horizontal(true, false), Inputs);
        assert_eq!(Inputs.horizontal(false, false), Control);
        let rect = home_entry(2);
        assert_eq!(home_hit((rect.x() + 4, rect.y() + 4), false), None);
    }

    #[test]
    fn face_positions_and_battery_prompts_are_truthful() {
        use crate::controllers::Battery;
        assert_eq!(label_text(ButtonLabel::Cross), "Cross");
        assert_eq!(label_text(ButtonLabel::A), "A");
        assert_eq!(physical(Button::East, true), Button::South);
        assert_eq!(physical(Button::South, true), Button::East);
        assert_eq!(controller_line(None), "No controller detected");
        let controller = |battery| ControllerStatus {
            name: Some("DualSense".into()),
            battery,
        };
        assert_eq!(
            controller_line(Some(&controller(None))),
            "DualSense • Battery not reported"
        );
        for (state, percent, expected) in [
            (BatteryState::OnBattery, Some(0), "Discharging · 0%"),
            (BatteryState::Charging, Some(52), "Charging · 52%"),
            (BatteryState::Charged, None, "Full"),
        ] {
            assert_eq!(
                controller_line(Some(&controller(Some(Battery { state, percent })))),
                format!("DualSense • {expected}")
            );
        }
    }
    #[test]
    fn title_music_plays_without_a_focused_window() {
        sdl3::hint::set_with_priority("SDL_AUDIO_DRIVER", "dummy", &sdl3::hint::Hint::Override);
        let sdl = sdl3::init().unwrap();
        let pcm = vec![0; title_media::PCM_HZ as usize * title_media::PCM_CHANNELS as usize * 4];
        let len = pcm.len() as i32;
        // No window exists: a worker result is playable regardless of input focus.
        let stream = play_preview(&sdl, pcm, 30).unwrap();
        assert!(!stream.device_paused().unwrap());
        let until = Instant::now() + Duration::from_secs(1);
        while stream.queued_bytes().unwrap() == len && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(stream.queued_bytes().unwrap() < len);
    }

    #[test]
    fn optional_title_music_plays_through_sdl() {
        let Some(path) = std::env::var_os("CATTREE_MEDIA_TEST_SAMPLE") else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("cattree-sdl-at9-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sce_sys")).unwrap();
        std::fs::copy(path, dir.join("sce_sys/snd0.at9")).unwrap();
        let job = Job::start(dir.clone(), "/unused".into(), true);
        let Update::Music(pcm) = job.updates.recv_timeout(Duration::from_secs(6)).unwrap() else {
            panic!("expected a music preview");
        };
        assert!(play_preview(&sdl3::init().unwrap(), pcm, 30).is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
