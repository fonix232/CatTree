// SPDX-License-Identifier: GPL-3.0-or-later
use super::{H, Result, Screen, W};
use sdl3::{rect::Rect, sys::render};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Layout {
    width: u32,
    height: u32,
    pixels: (u32, u32),
}

impl Layout {
    pub(super) fn for_output((width, height): (u32, u32)) -> Self {
        let pixels = (width.max(1), height.max(1));
        let (width, height) = (f64::from(pixels.0), f64::from(pixels.1));
        let scale = (width / f64::from(W)).min(height / f64::from(H));
        Self {
            width: (width / scale).round().min(f64::from(i32::MAX)) as u32,
            height: (height / scale).round().min(f64::from(i32::MAX)) as u32,
            pixels,
        }
    }
    pub(super) fn pixel_scale(self) -> f32 {
        (self.pixels.0 as f32 / self.width as f32).min(self.pixels.1 as f32 / self.height as f32)
    }
    pub(super) fn apply(self, renderer: &mut Screen) -> Result<()> {
        renderer.set_logical_size(
            self.width,
            self.height,
            render::SDL_LOGICAL_PRESENTATION_LETTERBOX,
        )?;
        renderer.set_viewport(self.content());
        Ok(())
    }
    pub(super) fn full(self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }
    pub(super) fn content(self) -> Rect {
        Rect::new(
            ((self.width - W) / 2) as i32,
            ((self.height - H) / 2) as i32,
            W,
            H,
        )
    }
    pub(super) fn cover(self, width: u32, height: u32) -> Rect {
        fn scaled(n: u32, mul: u32, div: u32) -> u32 {
            (u64::from(n) * u64::from(mul) / u64::from(div)).clamp(1, u64::from(u32::MAX)) as u32
        }
        let w = width.min(scaled(height, self.width, self.height));
        let h = height.min(scaled(width, self.height, self.width));
        Rect::new(((width - w) / 2) as i32, ((height - h) / 2) as i32, w, h)
    }
}

pub(super) fn pointer(renderer: &Screen, x: f32, y: f32) -> (i32, i32) {
    let (mut out_x, mut out_y) = (0.0, 0.0);
    // SAFETY: The live renderer belongs to the calling UI thread, and both
    // output pointers reference valid stack floats until SDL returns.
    let ok = unsafe {
        render::SDL_RenderCoordinatesFromWindow(renderer.raw(), x, y, &mut out_x, &mut out_y)
    };
    if ok {
        (out_x.floor() as i32, out_y.floor() as i32)
    } else {
        (i32::MIN, i32::MIN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_windowed_tv_and_ultrawide_drawables_without_changing_tile_geometry() {
        for ((width, height), expected) in [
            ((1845, 906), (1280, 629)),
            ((1920, 1080), (1280, 720)),
            ((3440, 1440), (1280, 536)),
            ((3840, 1080), (1906, 536)),
            ((900, 1200), (1280, 1707)),
        ] {
            let layout = Layout::for_output((width, height));
            assert_eq!((layout.width, layout.height), expected);
            let content = layout.content();
            assert_eq!((content.width(), content.height()), (W, H));
            assert!(content.x() >= 0 && content.y() >= 0);
            let crop = layout.cover(1280, 720);
            assert!(crop.width() <= 1280 && crop.height() <= 720);
        }
    }

    #[test]
    fn proportional_resize_changes_pixel_scale_even_when_layout_geometry_matches() {
        let small = Layout::for_output((640, 268));
        let base = Layout::for_output((1280, 536));
        let large = Layout::for_output((2560, 1072));
        assert_eq!(small.content(), large.content());
        assert_eq!(small.full(), large.full());
        assert_ne!(small, large);
        assert_eq!(small.pixel_scale(), 0.5);
        assert_eq!(base.pixel_scale(), 1.0);
        assert_eq!(large.pixel_scale(), 2.0);
    }
}
