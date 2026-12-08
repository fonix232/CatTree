// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    Action, Creator, Game, Prompts, Result, Screen, Typeface, draw_prompt_row, fill, texture,
};
use cattree_kyty::{
    config::Config,
    trophies::{Catalog, Job, State, Trophy},
};
use sdl3::{pixels::Color, rect::Rect, render::Texture};
use std::{collections::HashMap, sync::mpsc::TryRecvError};

const ROWS: usize = 5;
pub(super) enum Click {
    Back,
    Page(bool),
    Select(usize),
}

#[derive(Default)]
pub(super) struct View<'a> {
    pub worker: Option<Job>,
    catalog: Option<Catalog>,
    icons: HashMap<usize, Option<Texture<'a>>>,
    selected: usize,
}

impl View<'_> {
    pub fn open(&mut self, cfg: &Config, game: &Game, demo: bool) {
        *self = Self::default();
        if demo {
            self.catalog = Some(Catalog::demo());
        } else {
            self.worker = Some(Job::start(cfg, &game.launch));
        }
    }
    pub fn poll(&mut self) -> bool {
        let Some(job) = &self.worker else {
            return false;
        };
        self.catalog = Some(match job.result.try_recv() {
            Ok(catalog) => catalog,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Catalog {
                partial: true,
                ..Catalog::default()
            },
        });
        self.worker = None;
        true
    }
    pub fn close(&mut self) {
        *self = Self::default();
    }
    pub fn len(&self) -> usize {
        self.catalog.as_ref().map_or(0, |c| c.trophies.len())
    }
    fn first(&self) -> usize {
        (self.selected / ROWS) * ROWS
    }
    pub fn select(&mut self, index: usize) -> bool {
        let index = index.min(self.len().saturating_sub(1));
        let changed = self.selected != index;
        self.selected = index;
        changed
    }
    pub fn step(&mut self, forward: bool) -> bool {
        self.select(if forward {
            self.selected + 1
        } else {
            self.selected.saturating_sub(1)
        })
    }
    pub fn turn(&mut self, forward: bool) -> bool {
        if self.page_enabled(forward) {
            return self.select(if forward {
                self.selected + ROWS
            } else {
                self.selected - ROWS
            });
        }
        false
    }
    fn page_enabled(&self, forward: bool) -> bool {
        if forward {
            self.first() + ROWS < self.len()
        } else {
            self.first() > 0
        }
    }
    pub fn hit(&self, p: (i32, i32)) -> Option<Click> {
        if back().contains_point(p) {
            return Some(Click::Back);
        }
        for forward in [false, true] {
            if self.page_enabled(forward) && page_button(forward).contains_point(p) {
                return Some(Click::Page(forward));
            }
        }
        (0..ROWS)
            .find(|&slot| self.first() + slot < self.len() && row(slot).contains_point(p))
            .map(|slot| Click::Select(self.first() + slot))
    }
}

fn back() -> Rect {
    Rect::new(915, 80, 108, 31)
}
fn page_button(forward: bool) -> Rect {
    Rect::new(if forward { 927 } else { 775 }, 430, 96, 30)
}
fn row(slot: usize) -> Rect {
    Rect::new(252, 164 + slot as i32 * 43, 774, 42)
}

fn label(t: &Trophy) -> String {
    if t.hidden && t.state != State::Unlocked {
        "Hidden trophy".into()
    } else {
        t.name
            .clone()
            .unwrap_or_else(|| format!("Trophy #{}", t.id))
    }
}
fn state_label(state: State) -> &'static str {
    match state {
        State::Unlocked => "Unlocked",
        State::Locked => "Locked",
        State::Unknown => "Status unknown",
    }
}

impl<'a> View<'a> {
    pub fn draw(
        &mut self,
        c: &mut Screen,
        tc: &'a Creator,
        text: &mut Typeface<'a>,
        name: &str,
        prompts: &Prompts<'_>,
    ) -> Result<()> {
        let [white, pale, accent] = [(241, 248, 255), (164, 185, 215), (134, 199, 255)];
        let panel = Rect::new(227, 63, 826, 411);
        fill(c, panel, Color::RGB(16, 28, 47))?;
        c.set_draw_color(Color::RGB(75, 114, 164));
        c.draw_rect(panel)?;
        text.draw(c, tc, "Trophies", 27, (252, 73), white)?;
        text.draw(c, tc, &text.fit(name, 16, 623.0), 16, (252, 113), accent)?;
        fill(c, back(), Color::RGB(38, 59, 90))?;
        text.draw(c, tc, "Back", 15, (947, 85), white)?;
        let Some(catalog) = &self.catalog else {
            text.draw(c, tc, "Reading local trophy data…", 18, (252, 173), pale)?;
            return Ok(());
        };
        if catalog.trophies.is_empty() {
            let status = if catalog.partial {
                "Some local trophy data could not be read. No trophies to show."
            } else if catalog.archived {
                "No trophy catalog or unlock records found in the available archive sets."
            } else {
                "No local trophy catalog or unlock records found."
            };
            text.draw(c, tc, status, 17, (252, 176), pale)?;
            draw_prompt_row(
                c,
                tc,
                text,
                prompts,
                (252, 435),
                &[(&[Action::Back], "Back")],
                pale,
            )?;
            return Ok(());
        }
        let first = self.first();
        let unlocked = catalog
            .trophies
            .iter()
            .filter(|t| t.state == State::Unlocked)
            .count();
        let total = catalog.trophies.len();
        let ids_only = catalog
            .trophies
            .iter()
            .all(|t| t.grade.is_none() && t.name.is_none());
        let info = if ids_only {
            format!("{unlocked} unlocked · IDs only; trophy names and locked entries unavailable")
        } else if catalog.partial || catalog.archived {
            format!(
                "{unlocked} unlocked · {total} local entries{}",
                if catalog.archived {
                    " · catalog may be incomplete for archives"
                } else {
                    ""
                }
            )
        } else {
            format!("{unlocked} of {total} unlocked")
        };
        text.draw(c, tc, &info, 14, (252, 139), pale)?;
        self.icons
            .retain(|&index, _| (first..first + ROWS).contains(&index));
        for (slot, trophy) in catalog.trophies.iter().skip(first).take(ROWS).enumerate() {
            let index = first + slot;
            let r = row(slot);
            fill(
                c,
                r,
                if self.selected == index {
                    Color::RGB(61, 94, 139)
                } else {
                    Color::RGB(24, 39, 64)
                },
            )?;
            if let Some(icon) = self.icons.entry(index).or_insert_with(|| {
                let img = trophy.icon()?;
                texture(tc, img.width(), img.height(), &img).ok()
            }) {
                c.copy(icon, None, Rect::new(r.x() + 6, r.y() + 4, 34, 34))?;
            } else {
                fill(
                    c,
                    Rect::new(r.x() + 6, r.y() + 4, 34, 34),
                    Color::RGB(50, 68, 96),
                )?;
                let symbol = if trophy.state == State::Unlocked {
                    "✓"
                } else {
                    "◇"
                };
                text.draw(
                    c,
                    tc,
                    text.fit(symbol, 15, 34.0).as_str(),
                    15,
                    (r.x() + 15, r.y() + 10),
                    pale,
                )?;
            }
            text.draw(
                c,
                tc,
                &text.fit(&label(trophy), 16, 450.0),
                16,
                (r.x() + 51, r.y() + 9),
                white,
            )?;
            if let Some(grade) = trophy.grade {
                text.draw(c, tc, grade, 14, (r.x() + 559, r.y() + 11), pale)?;
            }
            let tint = if trophy.state == State::Unlocked {
                (151, 226, 177)
            } else {
                accent
            };
            text.draw(
                c,
                tc,
                state_label(trophy.state),
                14,
                (r.x() + 650, r.y() + 11),
                tint,
            )?;
        }
        let trophy = &catalog.trophies[self.selected];
        let identity = format!("Set {} · Trophy #{}", trophy.service, trophy.id);
        let detail = trophy
            .detail
            .as_ref()
            .map_or(identity.clone(), |detail| format!("{identity} · {detail}"));
        text.draw(c, tc, &text.fit(&detail, 13, 760.0), 13, (252, 391), pale)?;
        draw_prompt_row(
            c,
            tc,
            text,
            prompts,
            (252, 432),
            &[
                (&[Action::Up, Action::Down], "Select"),
                (&[Action::Prev, Action::Next], "Page"),
                (&[Action::Back], "Back"),
            ],
            pale,
        )?;
        for forward in [false, true] {
            let button = page_button(forward);
            let enabled = self.page_enabled(forward);
            fill(
                c,
                button,
                if enabled {
                    Color::RGB(38, 59, 90)
                } else {
                    Color::RGB(24, 39, 64)
                },
            )?;
            text.draw(
                c,
                tc,
                if forward { "Next" } else { "Previous" },
                14,
                (button.x() + 12, button.y() + 4),
                if enabled { white } else { pale },
            )?;
        }
        let page = format!("{}/{}", first / ROWS + 1, total.div_ceil(ROWS));
        text.draw(c, tc, &page, 13, (882, 435), pale)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trophy_navigation_clamps_and_pages_by_five() {
        let mut view = View {
            catalog: Some(Catalog::demo()),
            ..View::default()
        };
        assert!(!view.turn(false));
        assert!(view.turn(true));
        assert_eq!(view.selected, 5);
        assert!(view.hit((930, 435)).is_none());
        assert!(matches!(view.hit((780, 435)), Some(Click::Page(false))));
        assert!(matches!(view.hit((280, 165)), Some(Click::Select(5))));
        assert!(view.step(true));
        assert!(!view.step(true));
        assert!(view.turn(false));
        assert_eq!(view.selected, 1);
    }
}

#[cfg(test)]
mod render_tests {
    use super::*;
    use crate::{bindings::Bindings, controllers::Controllers};
    use sdl3::pixels::PixelFormat;

    #[test]
    fn draws_distinct_trophy_pages_in_software_renderer() {
        sdl3::hint::set("SDL_VIDEO_DRIVER", "dummy");
        sdl3::hint::set("SDL_RENDER_DRIVER", "software");
        let sdl = sdl3::init().unwrap();
        let video = sdl.video().unwrap();
        let mut canvas = video
            .window("Trophy list", 1280, 536)
            .hidden()
            .build()
            .unwrap()
            .into_canvas();
        let tc = canvas.texture_creator();
        let pads = Controllers::new(sdl.gamepad().unwrap());
        let bindings = Bindings::default();
        let prompts = Prompts {
            pads: &pads,
            bindings: &bindings,
        };
        let mut font = Typeface::new().unwrap();
        let mut list = View {
            catalog: Some(Catalog::demo()),
            ..View::default()
        };
        fn render<'a>(
            list: &mut View<'a>,
            canvas: &mut Screen,
            tc: &'a Creator,
            font: &mut Typeface<'a>,
            prompts: &Prompts<'_>,
        ) -> Vec<u8> {
            list.draw(canvas, tc, font, "Demo", prompts).unwrap();
            canvas
                .read_pixels(None)
                .unwrap()
                .convert_format(PixelFormat::RGBA32)
                .unwrap()
                .with_lock(|pixels| pixels.to_vec())
        }
        let first = render(&mut list, &mut canvas, &tc, &mut font, &prompts);
        assert!(list.turn(true));
        let second = render(&mut list, &mut canvas, &tc, &mut font, &prompts);
        assert_ne!(first, second);
    }
}
