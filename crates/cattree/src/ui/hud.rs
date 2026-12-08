// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Creator, Result, Screen, Typeface, fill};
use crate::controllers::{Battery, BatteryState, ControllerStatus};
use sdl3::{
    pixels::Color,
    rect::Rect,
    sys::time::{SDL_DateTime, SDL_GetCurrentTime, SDL_TimeToDateTime},
};

const HEADER_TOP: i32 = 26;
const HEADER_HEIGHT: u32 = 33;
const CLOCK_WIDTH: u32 = 76;
const GAP: i32 = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Clock(u8, u8);

impl Clock {
    fn from_parts(hour: i32, minute: i32) -> Option<Self> {
        if !(0..24).contains(&hour) || !(0..60).contains(&minute) {
            return None;
        }
        Some(Self(hour as u8, minute as u8))
    }

    pub(super) fn local() -> Option<Self> {
        let mut ticks = 0;
        let mut date = SDL_DateTime::default();
        // SAFETY: SDL initializes caller-owned stack values through these
        // pointers. A true third argument requests the system's local time.
        if !unsafe { SDL_GetCurrentTime(&mut ticks) && SDL_TimeToDateTime(ticks, &mut date, true) }
        {
            return None;
        }
        Self::from_parts(date.hour, date.minute)
    }

    fn label(self) -> String {
        format!("{:02}:{:02}", self.0, self.1)
    }
}

fn battery_label(battery: Option<Battery>) -> String {
    let Some(battery) = battery else {
        return "Battery unknown".into();
    };
    let state = match battery.state {
        BatteryState::OnBattery => "Discharging",
        BatteryState::Charging => "Charging",
        BatteryState::Charged => "Full",
    };
    match battery.percent {
        Some(level) => format!("{state} · {level}%"),
        None => state.into(),
    }
}

fn label_width(text: &Typeface<'_>, label: &str, size: u16) -> u32 {
    label
        .chars()
        .map(|ch| text.font.metrics(ch, f32::from(size)).advance_width)
        .sum::<f32>()
        .ceil() as u32
        + 2
}

pub(super) fn draw<'a>(
    c: &mut Screen,
    tc: &'a Creator,
    text: &mut Typeface<'a>,
    right: i32,
    clock: Option<Clock>,
    controller: Option<&ControllerStatus>,
) -> Result<()> {
    let white = (241, 248, 255);
    let pale = (164, 185, 215);
    let pane = Color::RGBA(4, 10, 21, 222);
    let clock_x = right - CLOCK_WIDTH as i32;
    fill(
        c,
        Rect::new(clock_x, HEADER_TOP, CLOCK_WIDTH, HEADER_HEIGHT),
        pane,
    )?;
    let label = clock.map_or_else(|| "--:--".into(), Clock::label);
    let shift = (CLOCK_WIDTH.saturating_sub(label_width(text, &label, 20))) as i32 / 2;
    text.draw(c, tc, &label, 20, (clock_x + shift, HEADER_TOP + 6), white)?;

    let Some(controller) = controller else {
        return Ok(());
    };
    let battery = controller.battery;
    let label = battery_label(battery);
    let width = label_width(text, &label, 15) + 54;
    let x = clock_x - GAP - width as i32;
    fill(c, Rect::new(x, HEADER_TOP, width, HEADER_HEIGHT), pane)?;
    let ink = match battery {
        Some(Battery {
            state: BatteryState::Charging | BatteryState::Charged,
            ..
        }) => (138, 222, 182),
        Some(Battery {
            percent: Some(0..=15),
            ..
        }) => (251, 162, 115),
        Some(_) => (134, 199, 255),
        None => pale,
    };
    let color = Color::RGB(ink.0, ink.1, ink.2);
    let body = Rect::new(x + 10, HEADER_TOP + 10, 26, 13);
    c.set_draw_color(color);
    c.draw_rect(body)?;
    fill(c, Rect::new(body.right(), body.y() + 4, 2, 5), color)?;
    if let Some(percent) = battery.and_then(|b| b.percent).filter(|p| *p != 0) {
        let fill_width = (22 * u32::from(percent.min(100))).div_ceil(100);
        fill(
            c,
            Rect::new(body.x() + 2, body.y() + 2, fill_width, 9),
            color,
        )?;
    }
    text.draw(
        c,
        tc,
        &label,
        15,
        (x + 43, HEADER_TOP + 8),
        if battery.is_some() { white } else { pale },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_formats_midnight_noon_and_end_of_day() {
        for (hour, minute, expected) in [(0, 5, "00:05"), (12, 0, "12:00"), (23, 59, "23:59")] {
            assert_eq!(Clock::from_parts(hour, minute).unwrap().label(), expected);
        }
        assert!(Clock::from_parts(24, 0).is_none());
        assert!(Clock::from_parts(0, 60).is_none());
        assert!(Clock::local().is_some());
    }

    #[test]
    fn battery_label_does_not_invent_a_level_or_hide_real_zero() {
        assert_eq!(battery_label(None), "Battery unknown");
        for (state, percent, expected) in [
            (BatteryState::OnBattery, Some(0), "Discharging · 0%"),
            (BatteryState::Charging, Some(73), "Charging · 73%"),
            (BatteryState::Charging, None, "Charging"),
            (BatteryState::Charged, Some(100), "Full · 100%"),
            (BatteryState::Charged, None, "Full"),
        ] {
            assert_eq!(battery_label(Some(Battery { state, percent })), expected);
        }
    }
}
