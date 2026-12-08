// SPDX-License-Identifier: GPL-3.0-or-later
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
    gamepad::{Axis, Button},
    keyboard::Keycode,
    mouse::MouseButton,
    pixels::{Color, PixelFormat},
    rect::Rect,
    render::{BlendMode, Canvas, Texture, TextureCreator},
    video::{Window, WindowContext},
};
use std::sync::{atomic::AtomicBool, mpsc::TryRecvError};
use std::{
    collections::HashMap,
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
        })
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
            let mut x = 0.0_f32;
            let mut glyphs = vec![];
            let mut width = 1;
            let height = u32::from(size) * 2;
            for ch in s.chars().take(96) {
                let (m, a) = self.font.rasterize(ch, f32::from(size));
                let dx = (x.round() as i32 + m.xmin).max(0) as usize;
                let dy = (i32::from(size) - m.ymin - m.height as i32).max(0) as usize;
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
        c.copy(t, None, Rect::new(pos.0, pos.1, q.width, q.height))?;
        Ok(())
    }
}
fn texture<'a>(c: &'a Creator, w: u32, h: u32, bytes: &[u8]) -> Result<Texture<'a>> {
    let mut t = c.create_texture_static(PixelFormat::RGBA32, w, h)?;
    t.update(None, bytes, w as usize * 4)?;
    t.set_blend_mode(BlendMode::Blend);
    Ok(t)
}
fn art<'a>(tc: &'a Creator, file: &Path) -> Option<Texture<'a>> {
    if !file.is_file() || std::fs::metadata(file).ok()?.len() > 24 * 1024 * 1024 {
        return None;
    }
    let mut decoder = image::ImageReader::open(file)
        .ok()?
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(32 * 1024 * 1024);
    decoder.limits(limits);
    let rgba = decoder.decode().ok()?.thumbnail(320, 320).into_rgba8();
    texture(tc, rgba.width(), rgba.height(), &rgba).ok()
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
fn pointer(c: &Screen, x: f32, y: f32) -> (i32, i32) {
    let (ww, hh) = c.window().size();
    let f = (ww as f32 / W as f32).min(hh as f32 / H as f32).max(0.001);
    (
        ((x - (ww as f32 - W as f32 * f) * 0.5) / f) as i32,
        ((y - (hh as f32 - H as f32 * f) * 0.5) / f) as i32,
    )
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
}
enum Act {
    Prev,
    Next,
    Up,
    Down,
    OptionRow(usize),
    Options,
    Play,
    Trophies,
    Control,
    ToggleMusic,
    Back,
    Quit,
    None,
}

const OPTION_ROWS: usize = 7;
const OPTION_Y: i32 = 142;
const OPTION_STEP: i32 = 39;
const OPTIONS_TILE: (i32, i32, u32, u32) = (392, 388, 153, 48);
const OPTION_BACK: (i32, i32, u32, u32) = (885, 91, 142, 36);
fn options_tile() -> Rect {
    let (x, y, w, h) = OPTIONS_TILE;
    Rect::new(x, y, w, h)
}
fn options_back() -> Rect {
    let (x, y, w, h) = OPTION_BACK;
    Rect::new(x, y, w, h)
}

#[derive(Clone, Copy)]
enum Row {
    Resolution,
    Switch(usize),
    Cheat(usize),
    Save,
    PlayOnce,
    Reset,
}
struct GameMenu {
    draft: Overrides,
    view: OptionsView,
    row: usize,
    first: usize,
    status: String,
}
impl GameMenu {
    fn new(draft: Overrides, view: OptionsView) -> Self {
        let status = view.warning.clone().unwrap_or_else(|| match &view.cheats {
            Ok(c) if c.stale(&draft) => {
                "Cheat file changed. Cheats paused until reviewed or reset.".into()
            }
            Ok(c) => format!("Version {} • Local cheat file", c.version),
            Err(e) => (*e).into(),
        });
        Self {
            draft,
            view,
            row: 0,
            first: 0,
            status,
        }
    }
    fn cheat_count(&self) -> usize {
        self.view.cheats.as_ref().map_or(0, |c| c.mods.len())
    }
    fn len(&self) -> usize {
        1 + TOGGLES.len() + self.cheat_count() + 3
    }
    fn select(&mut self, row: usize) {
        self.row = row.min(self.len() - 1);
        if self.row < self.first {
            self.first = self.row;
        }
        if self.row >= self.first + OPTION_ROWS {
            self.first = self.row + 1 - OPTION_ROWS;
        }
    }
    fn row(&self, i: usize) -> Row {
        match i {
            0 => Row::Resolution,
            i if i <= TOGGLES.len() => Row::Switch(i - 1),
            i => {
                let j = i - TOGGLES.len() - 1;
                if j < self.cheat_count() {
                    Row::Cheat(j)
                } else {
                    match j - self.cheat_count() {
                        0 => Row::Save,
                        1 => Row::PlayOnce,
                        _ => Row::Reset,
                    }
                }
            }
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
            Row::Cheat(i) => {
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
            Row::Cheat(i) => {
                let c = self.view.cheats.as_ref().expect("cheat row exists");
                (
                    format!("Cheat: {}", short(&c.mods[i].0, 52)),
                    if c.stale(&self.draft) {
                        "Paused".into()
                    } else {
                        state(c.state(&self.draft, i), c.mods[i].1)
                    },
                )
            }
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
) -> Result<Option<Launch>> {
    let sdl = sdl3::init()?;
    let video = sdl.video()?;
    let pad = sdl.gamepad()?;
    let mut pads = HashMap::new();
    for id in pad.gamepads().unwrap_or_default() {
        if let Ok(g) = pad.open(id) {
            pads.insert(id, g);
        }
    }
    let mut builder = video.window("CatTree", 1280, 536);
    builder.resizable().position_centered().high_pixel_density();
    if fullscreen {
        builder.fullscreen();
    }
    let mut c = builder.build()?.into_canvas();
    c.set_logical_size(W, H, sdl3::sys::render::SDL_LOGICAL_PRESENTATION_LETTERBOX)?;
    c.set_blend_mode(BlendMode::Blend);
    let tc = c.texture_creator();
    let bg = backdrop(&tc)?;
    let mut text = Typeface::new()?;
    let games = if is_demo { demo() } else { library::scan(cfg) };
    let mut i = selected
        .and_then(|p| games.iter().position(|g| g.launch.path == p))
        .unwrap_or(0);
    let mut first = i.saturating_sub(PER_ROW - 1);
    let mut page = Page::Home;
    let mut menu: Option<GameMenu> = None;
    let mut options_job: Option<OptionsJob> = None;
    let mut notice = short(status, 84);
    let mut last_motion = Instant::now();
    let mut animate_at = Instant::now();
    let mut dirty = true;
    let mut event = sdl.event_pump()?;
    let mut cover: HashMap<usize, Option<Texture<'_>>> = HashMap::new();
    let mut axes = HashMap::new();
    let mut draw_at = Instant::now();
    let mut media_index = None;
    let mut media_entry = Instant::now();
    let mut media_attempted = false;
    let mut job: Option<Job> = None;
    let mut hero: Option<Texture<'_>> = None;
    let mut audio: Option<AudioStreamOwner> = None;
    let mut has_focus = true;
    let mut play_music = cfg.title_music && cfg.title_music_volume != 0;
    loop {
        if let Some(pending) = &options_job {
            if i != pending.selected || page != Page::Home {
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
        if !is_demo && !games.is_empty() {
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
                    play_music && has_focus,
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
                        Ok(Update::Music(pcm)) if play_music && has_focus => {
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

        if (dirty || animate_at.elapsed() < Duration::from_millis(190))
            && (frame.is_some() || draw_at.elapsed() >= Duration::from_millis(15))
        {
            draw_at = Instant::now();
            cover.retain(|j, _| *j >= first && *j < first + PER_ROW);
            for (j, g) in games.iter().enumerate().skip(first).take(PER_ROW) {
                cover
                    .entry(j)
                    .or_insert_with(|| g.art.as_deref().and_then(|p| art(&tc, p)));
            }
            draw(
                &mut c,
                &tc,
                &mut text,
                &bg,
                hero.as_ref(),
                &cover,
                &games,
                i,
                first,
                page,
                menu.as_ref(),
                &notice,
                animate_at.elapsed(),
                is_demo,
                play_music,
            )?;
            if let Some(path) = frame {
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
        let loading = options_job.is_some()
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
                has_focus = false;
                audio = None;
                Act::None
            }
            Event::Window {
                win_event: sdl3::event::WindowEvent::FocusGained,
                ..
            } => {
                has_focus = true;
                Act::None
            }
            Event::Window { .. } => {
                dirty = true;
                Act::None
            }
            Event::KeyDown {
                keycode: Some(k),
                repeat,
                ..
            } => match k {
                Keycode::Up | Keycode::W => Act::Up,
                Keycode::Down | Keycode::S => Act::Down,
                Keycode::O if !repeat => Act::Options,
                Keycode::Left | Keycode::A => Act::Prev,
                Keycode::Right | Keycode::D => Act::Next,
                Keycode::Return | Keycode::KpEnter | Keycode::Space if !repeat => Act::Play,
                Keycode::T if !repeat => Act::Trophies,
                Keycode::M if !repeat => Act::ToggleMusic,
                Keycode::Tab if !repeat => Act::Control,
                Keycode::Escape if !repeat => Act::Back,
                _ => Act::None,
            },
            Event::GamepadAdded { which, .. } => {
                if let Ok(g) = pad.open(which) {
                    pads.insert(which, g);
                }
                Act::None
            }
            Event::GamepadRemoved { which, .. } => {
                pads.remove(&which);
                axes.retain(|(id, _), _| *id != which);
                Act::None
            }
            Event::GamepadButtonDown { button, .. } => match button {
                Button::DPadUp => Act::Up,
                Button::DPadDown => Act::Down,
                Button::West | Button::Start => Act::Options,
                Button::DPadLeft => Act::Prev,
                Button::DPadRight => Act::Next,
                Button::South => Act::Play,
                Button::East => Act::Back,
                Button::North => Act::Trophies,
                Button::LeftShoulder if page == Page::Control => Act::ToggleMusic,
                Button::Guide => Act::Control,
                _ => Act::None,
            },
            Event::GamepadAxisMotion {
                which,
                axis: axis @ (Axis::LeftX | Axis::LeftY),
                value,
                ..
            } => {
                let vertical = axis == Axis::LeftY;
                if vertical && page != Page::Options {
                    continue;
                }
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
                a
            }
            Event::MouseMotion { x, y, .. } => {
                last_motion = Instant::now();
                cursor.show_cursor(true);
                if page == Page::Options {
                    if let Some(m) = &mut menu
                        && let Some(j) = option_hit(pointer(&c, x, y), m.first, m.len())
                    {
                        m.select(j);
                        dirty = true;
                    }
                } else if page == Page::Home
                    && let Some(j) = card_hit(pointer(&c, x, y), first, games.len())
                    && i != j
                {
                    i = j;
                    dirty = true;
                    animate_at = Instant::now();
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
                let p = pointer(&c, x, y);
                if page == Page::Options {
                    if options_back().contains_point(p) {
                        Act::Back
                    } else {
                        menu.as_ref()
                            .and_then(|m| option_hit(p, m.first, m.len()))
                            .map_or(Act::None, Act::OptionRow)
                    }
                } else if page == Page::Control && Rect::new(261, 282, 540, 52).contains_point(p) {
                    Act::ToggleMusic
                } else if page != Page::Home {
                    Act::Back
                } else if Rect::new(64, 388, 143, 48).contains_point(p) {
                    Act::Play
                } else if Rect::new(223, 388, 153, 48).contains_point(p) {
                    Act::Trophies
                } else if options_tile().contains_point(p) {
                    Act::Options
                } else if Rect::new(1040, 25, 184, 55).contains_point(p) {
                    Act::Control
                } else if let Some(j) = card_hit(p, first, games.len()) {
                    i = j;
                    dirty = true;
                    if clicks > 1 { Act::Play } else { Act::None }
                } else {
                    Act::None
                }
            }
            Event::MouseWheel { y, .. } if y != 0.0 => {
                if page == Page::Options {
                    if y > 0.0 { Act::Up } else { Act::Down }
                } else if y > 0.0 {
                    Act::Prev
                } else {
                    Act::Next
                }
            }
            _ => Act::None,
        };
        match act {
            Act::Options if !games.is_empty() && page == Page::Home => {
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
                    Act::Back | Act::Options => {
                        page = Page::Home;
                        menu = None;
                    }
                    Act::Up => m.select(m.row.saturating_sub(1)),
                    Act::Down => m.select(m.row + 1),
                    Act::Prev | Act::Next => {
                        m.cycle(m.row(m.row), if matches!(act, Act::Prev) { -1 } else { 1 });
                    }
                    Act::Play | Act::OptionRow(_) => {
                        if let Act::OptionRow(row) = act {
                            m.select(row);
                        }
                        let row = m.row(m.row);
                        match row {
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
                                drop(audio.take());
                                drop(job.take());
                                let mut launch = g.clone();
                                launch.once = Some(m.draft.clone());
                                return Ok(Some(launch));
                            }
                            _ => m.cycle(row, 1),
                        }
                    }
                    _ => continue,
                }
                dirty = true;
            }
            Act::Prev | Act::Next if page != Page::Control && !games.is_empty() => {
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
            Act::Play if page == Page::Home && !games.is_empty() => {
                if is_demo {
                    notice = "Preview only. Run without --demo to launch your games.".into();
                    dirty = true;
                } else {
                    drop(audio.take());
                    drop(job.take());
                    let g = &games[i].launch;
                    return Ok(Some(g.clone()));
                }
            }
            Act::Play | Act::Back if page != Page::Home => {
                page = Page::Home;
                dirty = true;
            }
            Act::Trophies if !games.is_empty() => {
                page = if page == Page::Trophies {
                    Page::Home
                } else {
                    Page::Trophies
                };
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
            Act::Control => {
                page = if page == Page::Control {
                    Page::Home
                } else {
                    Page::Control
                };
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
    }
}
pub(crate) fn play_preview(sdl: &sdl3::Sdl, pcm: Vec<u8>, volume: u8) -> Option<AudioStreamOwner> {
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
    tc: &'a Creator,
    text: &mut Typeface<'a>,
    bg: &Texture<'_>,
    hero: Option<&Texture<'_>>,
    cover: &HashMap<usize, Option<Texture<'_>>>,
    games: &[Game],
    i: usize,
    first: usize,
    page: Page,
    menu: Option<&GameMenu>,
    status: &str,
    elapsed: Duration,
    is_demo: bool,
    play_music: bool,
) -> Result<()> {
    c.set_draw_color(Color::RGB(7, 12, 24));
    c.clear();
    c.copy(bg, None, Rect::new(0, 0, W, H))?;
    if let Some(hero) = hero {
        let q = hero.query();
        let width = q.width.min((q.height * W / H).max(1));
        let height = q.height.min((q.width * H / W).max(1));
        let crop = Rect::new(
            ((q.width - width) / 2) as i32,
            ((q.height - height) / 2) as i32,
            width,
            height,
        );
        c.copy(hero, crop, Rect::new(0, 0, W, H))?;
        // Darken under the cards and labels; leave the top-right art visible.
        for band in 0..16 {
            let opacity = 75 + band * 9;
            fill(
                c,
                Rect::new(0, (band as i32) * 34, W, 34),
                Color::RGBA(3, 10, 24, opacity),
            )?;
        }
    }
    let white = (241, 248, 255);
    let pale = (164, 185, 215);
    let accent = (134, 199, 255);
    text.draw(c, tc, "CAT  /  TREE", 20, (64, 33), white)?;
    text.draw(
        c,
        tc,
        if is_demo { "PREVIEW" } else { "LIBRARY" },
        14,
        (269, 39),
        pale,
    )?;
    text.draw(c, tc, "CONTROL CENTER  +", 16, (1038, 37), accent)?;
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
                Color::RGB(140, 204, 255),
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
        text.draw(c, tc, &short(&g.name, 44), 42, (64, 287), white)?;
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
        fill(c, Rect::new(64, 388, 143, 48), Color::RGB(214, 236, 255))?;
        text.draw(c, tc, "Play", 19, (113, 399), (15, 28, 47))?;
        fill(
            c,
            Rect::new(223, 388, 153, 48),
            Color::RGBA(126, 166, 214, 66),
        )?;
        text.draw(c, tc, "Trophies", 18, (261, 400), white)?;
        fill(c, options_tile(), Color::RGBA(126, 166, 214, 66))?;
        text.draw(c, tc, "Options", 18, (435, 400), white)?;
        text.draw(
            c,
            tc,
            &format!("{:02} / {:02}", i + 1, games.len()),
            15,
            (1136, 302),
            pale,
        )?;
    }
    fill(c, Rect::new(0, 473, W, 63), Color::RGBA(4, 10, 21, 213))?;
    text.draw(
        c,
        tc,
        "A/Enter Play   •   X/O Options   •   Y/T Trophies   •   PS/Tab Controls   •   B/Esc Back",
        15,
        (64, 491),
        pale,
    )?;
    if !status.is_empty() {
        text.draw(c, tc, status, 15, (64, 445), accent)?;
    }
    if page != Page::Home {
        fill(c, Rect::new(0, 0, W, H), Color::RGBA(3, 7, 14, 188))?;
        if let Some(m) = menu.filter(|_| page == Page::Options) {
            let rect = Rect::new(227, 63, 826, 411);
            fill(c, rect, Color::RGB(16, 28, 47))?;
            c.set_draw_color(Color::RGB(75, 114, 164));
            c.draw_rect(rect)?;
            text.draw(c, tc, "Game Options", 27, (250, 70), white)?;
            text.draw(c, tc, &short(&games[i].name, 48), 15, (251, 109), accent)?;
            fill(c, options_back(), Color::RGB(38, 59, 90))?;
            text.draw(c, tc, "Back", 16, (930, 95), white)?;
            for (slot, j) in (m.first..m.len()).take(OPTION_ROWS).enumerate() {
                let r = option_rect(slot);
                fill(
                    c,
                    r,
                    if j == m.row {
                        Color::RGB(61, 94, 139)
                    } else {
                        Color::RGB(24, 39, 64)
                    },
                )?;
                let (name, value) = m.label(m.row(j));
                text.draw(c, tc, &name, 16, (r.x() + 12, r.y() + 6), white)?;
                text.draw(c, tc, &value, 16, (r.x() + 575, r.y() + 6), accent)?;
            }
            text.draw(c, tc, &short(&m.status, 80), 14, (251, 419), accent)?;
            text.draw(
                c,
                tc,
                "↑↓ Navigate   ←→ / click Edit   A / Enter Select   B / Esc Back",
                14,
                (251, 445),
                pale,
            )?;
            text.draw(
                c,
                tc,
                &format!("{}/{}", m.row + 1, m.len()),
                14,
                (967, 445),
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
            text.draw(c, tc, "Home", 22, (265, 211), accent)?;
            text.draw(
                c,
                tc,
                "In-game controls stay with Kyty in this build.",
                18,
                (265, 262),
                pale,
            )?;
            let label = if play_music {
                "Title music: on"
            } else {
                "Title music: off"
            };
            text.draw(
                c,
                tc,
                &format!("{label}   /   L1, M or click"),
                18,
                (265, 295),
                accent,
            )?;
        } else {
            text.draw(c, tc, "Trophies", 34, (265, 136), white)?;
            let g = &games[i];
            text.draw(c, tc, &short(&g.name, 50), 21, (265, 197), accent)?;
            if g.trophies.is_empty() {
                text.draw(
                    c,
                    tc,
                    "No local trophy records found for this game and user.",
                    18,
                    (265, 252),
                    pale,
                )?;
            } else {
                text.draw(
                    c,
                    tc,
                    &format!(
                        "{} unlocked across {} group(s)",
                        g.unlocked(),
                        g.trophies.len()
                    ),
                    20,
                    (265, 242),
                    white,
                )?;
                let groups = g
                    .trophies
                    .iter()
                    .take(5)
                    .map(|(k, n)| format!("Group {k}: {n}"))
                    .collect::<Vec<_>>()
                    .join("    /    ");
                text.draw(c, tc, &groups, 16, (265, 292), pale)?;
            }
        }
        text.draw(c, tc, "B / Esc / click to go back", 16, (265, 376), pale)?;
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
