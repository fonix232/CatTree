// SPDX-License-Identifier: GPL-3.0-or-later
//! Small UI icons defined as vector shapes in logical coordinates.
use super::{Creator, Result, Screen, texture};
use sdl3::render::{FRect, Texture};
use std::collections::HashMap;

pub(super) const SIDE: u32 = 22;
const INK: [u8; 3] = [228, 239, 255];
const BACK: [u8; 3] = [43, 61, 87];
const EDGE: [u8; 3] = [108, 139, 179];

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Mark {
    None,
    Cross,
    Circle,
    Square,
    Triangle,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Icon {
    Face(Mark),
    Positional(u8),
    Dpad(u8),
    Keycap(u32),
    Battery(Option<u8>, [u8; 3]),
}

impl Icon {
    fn size(self) -> (u32, u32) {
        match self {
            Self::Keycap(width) => (width, SIDE),
            Self::Battery(..) => (30, 15),
            _ => (SIDE, SIDE),
        }
    }

    fn sample(self, p: (f32, f32)) -> Option<[u8; 3]> {
        let rounded = |x, y, w, h, radius| rounded_box(p, x, y, w, h, radius);
        let dot = |x, y, r| circle(p, (x, y), r);
        let line = |a, b| segment(p, a, b, 0.98);
        match self {
            Self::Face(mark) if dot(11.0, 11.0, 10.0) => {
                let stroke = match mark {
                    Mark::None => false,
                    Mark::Cross => line((7.6, 7.6), (14.4, 14.4)) || line((14.4, 7.6), (7.6, 14.4)),
                    Mark::Circle => dot(11.0, 11.0, 5.0) && !dot(11.0, 11.0, 3.0),
                    Mark::Square => {
                        rounded(6.0, 6.0, 10.0, 10.0, 0.6) && !rounded(8.0, 8.0, 6.0, 6.0, 0.3)
                    }
                    Mark::Triangle => {
                        let a = (11.0, 6.3);
                        let b = (6.5, 14.7);
                        let c = (15.5, 14.7);
                        line(a, b) || line(b, c) || line(c, a)
                    }
                };
                Some(if stroke {
                    INK
                } else if dot(11.0, 11.0, 8.85) {
                    BACK
                } else {
                    EDGE
                })
            }
            Self::Positional(button) => [(11.0, 5.0), (17.0, 11.0), (11.0, 17.0), (5.0, 11.0)]
                .into_iter()
                .enumerate()
                .find(|&(_, (x, y))| dot(x, y, 3.0))
                .map(|(index, _)| {
                    if index == usize::from(button) {
                        INK
                    } else {
                        EDGE
                    }
                }),
            Self::Dpad(arms) => {
                let edge = rounded(7.2, 1.0, 7.6, 20.0, 1.2) || rounded(1.0, 7.2, 20.0, 7.6, 1.2);
                if !edge {
                    return None;
                }
                let active = [(1, 9.1, 3.2), (2, 14.8, 9.1), (4, 9.1, 14.8), (8, 3.2, 9.1)]
                    .into_iter()
                    .any(|(mask, x, y)| arms & mask != 0 && rounded(x, y, 3.8, 3.8, 0.55));
                let inside =
                    rounded(8.25, 2.1, 5.5, 17.8, 0.6) || rounded(2.1, 8.25, 17.8, 5.5, 0.6);
                Some(if active {
                    INK
                } else if inside {
                    BACK
                } else {
                    EDGE
                })
            }
            Self::Keycap(w) if rounded(0.0, 1.0, w as f32, 20.0, 3.0) => {
                Some(if rounded(1.0, 2.0, w as f32 - 2.0, 18.0, 2.0) {
                    BACK
                } else {
                    EDGE
                })
            }
            Self::Battery(level, ink) => {
                let shell = rounded(0.0, 1.0, 26.0, 13.0, 2.0);
                let hollow = rounded(1.1, 2.1, 23.8, 10.8, 1.0);
                let terminal = rounded(26.5, 5.0, 2.0, 5.0, 0.6);
                let charge = level.is_some_and(|level| {
                    let w = 21.8 * f32::from(level.min(100)) / 100.0;
                    w > 0.0 && rounded(2.1, 3.1, w, 8.8, 0.65)
                });
                ((shell && !hollow) || terminal || charge).then_some(ink)
            }
            _ => None,
        }
    }
}

fn circle((x, y): (f32, f32), (cx, cy): (f32, f32), r: f32) -> bool {
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

fn rounded_box((px, py): (f32, f32), x: f32, y: f32, w: f32, h: f32, r: f32) -> bool {
    if px < x || py < y || px > x + w || py > y + h {
        return false;
    }
    let r = r.min(w * 0.5).min(h * 0.5);
    let dx = ((px - (x + w * 0.5)).abs() - (w * 0.5 - r)).max(0.0);
    let dy = ((py - (y + h * 0.5)).abs() - (h * 0.5 - r)).max(0.0);
    dx * dx + dy * dy <= r * r
}

fn segment(p: (f32, f32), a: (f32, f32), b: (f32, f32), r: f32) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    circle(p, (a.0 + t * dx, a.1 + t * dy), r)
}

fn rasterize(icon: Icon, scale: f32) -> (u32, u32, Vec<u8>) {
    let (w, h) = icon.size();
    let (pw, ph) = (
        (w as f32 * scale).round().max(1.0) as u32,
        (h as f32 * scale).round().max(1.0) as u32,
    );
    let (sx, sy) = (w as f32 / pw as f32, h as f32 / ph as f32);
    let mut rgba = Vec::with_capacity((pw * ph * 4) as usize);
    for y in 0..ph {
        for x in 0..pw {
            let (mut rgb, mut coverage) = ([0_u16; 3], 0_u16);
            // Sample coverage in output pixels, not in the fixed 22-unit icon grid.
            for iy in 0..4 {
                for ix in 0..4 {
                    let p = (
                        (x as f32 + (ix as f32 + 0.5) / 4.0) * sx,
                        (y as f32 + (iy as f32 + 0.5) / 4.0) * sy,
                    );
                    if let Some(color) = icon.sample(p) {
                        coverage += 1;
                        for (sum, channel) in rgb.iter_mut().zip(color) {
                            *sum += u16::from(channel);
                        }
                    }
                }
            }
            if coverage == 0 {
                rgba.extend([0; 4]);
            } else {
                rgba.extend(rgb.map(|sum| (sum / coverage) as u8));
                rgba.push(((coverage * 255 + 8) / 16) as u8);
            }
        }
    }
    (pw, ph, rgba)
}

#[derive(Default)]
pub(super) struct Cache<'a>(HashMap<Icon, Texture<'a>>);

impl<'a> Cache<'a> {
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }
    pub(super) fn draw(
        &mut self,
        c: &mut Screen,
        tc: &'a Creator,
        icon: Icon,
        (x, y): (i32, i32),
        scale: f32,
    ) -> Result<()> {
        let raster_scale = scale.min(16.0);
        if !self.0.contains_key(&icon) {
            if self.0.len() >= 64 {
                self.clear();
            }
            let (w, h, pixels) = rasterize(icon, raster_scale);
            self.0.insert(icon, texture(tc, w, h, &pixels)?);
        }
        let image = &self.0[&icon];
        let size = image.query();
        c.copy(
            image,
            None,
            FRect::new(
                (x as f32 * scale).round() / scale,
                (y as f32 * scale).round() / scale,
                size.width as f32 / raster_scale,
                size.height as f32 / raster_scale,
            ),
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vector_icons_rasterize_at_fractional_and_high_dpi_scales() {
        for icon in [
            Icon::Face(Mark::Cross),
            Icon::Face(Mark::Circle),
            Icon::Dpad(15),
            Icon::Positional(0),
            Icon::Keycap(30),
            Icon::Battery(Some(5), INK),
        ] {
            for scale in [1.0_f32, 1.25, 1.5, 2.0, 3.0] {
                let (w, h, data) = rasterize(icon, scale);
                assert_eq!(w, (icon.size().0 as f32 * scale).round() as u32);
                assert_eq!(h, (icon.size().1 as f32 * scale).round() as u32);
                for predicate in [0, 1, 255] {
                    assert!(
                        data.as_chunks::<4>().0.iter().any(|p| match predicate {
                            1 => (1..255).contains(&p[3]),
                            _ => p[3] == predicate,
                        }),
                        "{icon:?} at {scale}x lacked alpha class {predicate}"
                    );
                }
            }
        }
    }
}
