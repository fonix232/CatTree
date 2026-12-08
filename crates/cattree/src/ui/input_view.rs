// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

pub(super) struct Prompts<'a> {
    pub(super) pads: &'a Controllers,
    pub(super) bindings: &'a Bindings,
}
fn swap_face(button: Button) -> Button {
    match button {
        Button::South => Button::East,
        Button::East => Button::South,
        _ => button,
    }
}
pub(super) fn physical(button: Button, swap: bool) -> Button {
    if swap { swap_face(button) } else { button }
}
impl Prompts<'_> {
    fn nintendo(&self) -> bool {
        self.pads.label(Button::South) == Some(ButtonLabel::B)
            && self.pads.label(Button::East) == Some(ButtonLabel::A)
    }
    fn switch_style(&self) -> bool {
        self.nintendo()
            && !self.bindings.has_custom(Action::Play, Device::Controller)
            && !self.bindings.has_custom(Action::Back, Device::Controller)
    }
    pub(super) fn action(&self, input: Input) -> Option<Action> {
        let input = match input {
            Input::Button(button) => Input::Button(physical(button, self.switch_style())),
            _ => input,
        };
        self.bindings.action(input)
    }
    fn binding(&self, action: Action, device: Device) -> String {
        let Some(input) = self.bindings.binding(action, device) else {
            return "Unbound".into();
        };
        if let Input::Button(b) = input {
            let button = physical(b, self.switch_style());
            if let Some(label) = self.pads.label(button) {
                return label_text(label).into();
            }
            if self.pads.active_id().is_some() {
                let sony = self.pads.label(Button::South) == Some(ButtonLabel::Cross);
                let label = match button {
                    Button::South => "Bottom face",
                    Button::East => "Right face",
                    Button::West => "Left face",
                    Button::North => "Top face",
                    Button::Guide if sony => "PS",
                    Button::Guide => "Home",
                    Button::Start if sony => "Options",
                    Button::Start if self.nintendo() => "+",
                    Button::Start => "Menu",
                    Button::Back if sony => "Create",
                    Button::Back if self.nintendo() => "−",
                    Button::Back => "View",
                    Button::LeftShoulder if sony => "L1",
                    Button::RightShoulder if sony => "R1",
                    Button::LeftShoulder if self.nintendo() => "L",
                    Button::RightShoulder if self.nintendo() => "R",
                    Button::LeftShoulder => "LB",
                    Button::RightShoulder => "RB",
                    _ => return Input::Button(button).label(),
                };
                return label.into();
            }
            return Input::Button(button).label();
        }
        input.label()
    }
    fn device(&self) -> Device {
        if self.pads.active_id().is_some() {
            Device::Controller
        } else {
            Device::Keyboard
        }
    }

    fn glyph(&self, action: Action, device: Device) -> Option<Glyph> {
        let Input::Button(button) = self.bindings.binding(action, device)? else {
            return None;
        };
        let button = physical(button, self.switch_style());
        Some(
            button_glyph(button, self.pads.label(button))
                .unwrap_or_else(|| Glyph::Cap(short(&self.binding(action, device), 14))),
        )
    }
}
pub(super) fn label_text(label: ButtonLabel) -> &'static str {
    match label {
        ButtonLabel::A => "A",
        ButtonLabel::B => "B",
        ButtonLabel::X => "X",
        ButtonLabel::Y => "Y",
        ButtonLabel::Cross => "Cross",
        ButtonLabel::Circle => "Circle",
        ButtonLabel::Square => "Square",
        ButtonLabel::Triangle => "Triangle",
        ButtonLabel::Unknown => "Button",
    }
}
#[derive(Debug, Eq, PartialEq)]
enum Glyph {
    Face(ButtonLabel),
    Positional(Button),
    Dpad(u8),
    Cap(String),
}

fn button_glyph(button: Button, label: Option<ButtonLabel>) -> Option<Glyph> {
    match button {
        Button::South | Button::East | Button::West | Button::North => Some(
            label
                .filter(|&l| l != ButtonLabel::Unknown)
                .map_or(Glyph::Positional(button), Glyph::Face),
        ),
        Button::DPadUp => Some(Glyph::Dpad(1)),
        Button::DPadRight => Some(Glyph::Dpad(2)),
        Button::DPadDown => Some(Glyph::Dpad(4)),
        Button::DPadLeft => Some(Glyph::Dpad(8)),
        _ => None,
    }
}

const ICON: u32 = 22;
const ICON_INK: Color = Color::RGB(228, 239, 255);
const ICON_BG: Color = Color::RGB(43, 61, 87);
const ICON_EDGE: Color = Color::RGB(108, 139, 179);

// Keep icons geometric at every render scale; circle diameters are small.
fn disc(c: &mut Screen, center: (i32, i32), radius: i32, color: Color) -> Result<()> {
    for y in -radius..=radius {
        let x = ((radius * radius - y * y) as f32).sqrt().floor() as i32;
        fill(
            c,
            Rect::new(center.0 - x, center.1 + y, (2 * x + 1) as u32, 1),
            color,
        )?;
    }
    Ok(())
}

fn draw_glyph<'a>(
    c: &mut Screen,
    tc: &'a Creator,
    text: &mut Typeface<'a>,
    pos: (i32, i32),
    glyph: &Glyph,
) -> Result<i32> {
    let (x, y) = pos;
    let mid = (x + 11, y + 11);
    match glyph {
        Glyph::Face(label) => {
            disc(c, mid, 10, ICON_EDGE)?;
            disc(c, mid, 9, ICON_BG)?;
            c.set_draw_color(ICON_INK);
            match label {
                ButtonLabel::Cross => {
                    for delta in [0, 1] {
                        c.draw_line((x + 7 + delta, y + 7), (x + 14 + delta, y + 14))?;
                        c.draw_line((x + 14 + delta, y + 7), (x + 7 + delta, y + 14))?;
                    }
                }
                ButtonLabel::Circle => {
                    disc(c, mid, 5, ICON_INK)?;
                    disc(c, mid, 3, ICON_BG)?;
                }
                ButtonLabel::Square => {
                    fill(c, Rect::new(x + 6, y + 6, 11, 11), ICON_INK)?;
                    fill(c, Rect::new(x + 8, y + 8, 7, 7), ICON_BG)?;
                }
                ButtonLabel::Triangle => {
                    for delta in [0, 1] {
                        c.draw_line((x + 11, y + 6 + delta), (x + 6, y + 15 + delta))?;
                        c.draw_line((x + 11, y + 6 + delta), (x + 16, y + 15 + delta))?;
                        c.draw_line((x + 6, y + 15 + delta), (x + 16, y + 15 + delta))?;
                    }
                }
                ButtonLabel::Unknown => {}
                letter => {
                    text.draw(
                        c,
                        tc,
                        label_text(*letter),
                        14,
                        (x + 6, y + 4),
                        (228, 239, 255),
                    )?;
                }
            }
        }
        Glyph::Positional(button) => {
            for (candidate, dx, dy) in [
                (Button::North, 0, -6),
                (Button::East, 6, 0),
                (Button::South, 0, 6),
                (Button::West, -6, 0),
            ] {
                disc(
                    c,
                    (mid.0 + dx, mid.1 + dy),
                    3,
                    if candidate == *button {
                        ICON_INK
                    } else {
                        ICON_EDGE
                    },
                )?;
            }
        }
        Glyph::Dpad(arms) => {
            fill(c, Rect::new(x + 7, y + 1, 8, 20), ICON_EDGE)?;
            fill(c, Rect::new(x + 1, y + 7, 20, 8), ICON_EDGE)?;
            fill(c, Rect::new(x + 8, y + 2, 6, 18), ICON_BG)?;
            fill(c, Rect::new(x + 2, y + 8, 18, 6), ICON_BG)?;
            for (mask, dx, dy) in [(1, 9, 3), (2, 15, 9), (4, 9, 15), (8, 3, 9)] {
                if arms & mask != 0 {
                    fill(c, Rect::new(x + dx, y + dy, 4, 4), ICON_INK)?;
                }
            }
        }
        Glyph::Cap(label) => {
            let width = (text_width(text, label, 12) + 12).max(22) as u32;
            fill(c, Rect::new(x, y + 1, width, 20), ICON_BG)?;
            c.set_draw_color(ICON_EDGE);
            c.draw_rect(Rect::new(x, y + 1, width, 20))?;
            text.draw(c, tc, label, 12, (x + 6, y + 5), (228, 239, 255))?;
            return Ok(width as i32);
        }
    }
    Ok(ICON as i32)
}

fn text_width(text: &Typeface<'_>, value: &str, size: u16) -> i32 {
    value
        .chars()
        .map(|ch| text.font.metrics(ch, f32::from(size)).advance_width)
        .sum::<f32>()
        .ceil() as i32
}

fn draw_binding<'a>(
    c: &mut Screen,
    tc: &'a Creator,
    text: &mut Typeface<'a>,
    pos: (i32, i32),
    prompts: &Prompts<'_>,
    (action, device): (Action, Device),
    color: (u8, u8, u8),
) -> Result<i32> {
    if let Some(glyph) = prompts.glyph(action, device) {
        return draw_glyph(c, tc, text, pos, &glyph);
    }
    let label = short(&prompts.binding(action, device), 14);
    text.draw(c, tc, &label, 15, (pos.0, pos.1 + 3), color)?;
    Ok(text_width(text, &label, 15))
}

pub(super) fn draw_prompt_row<'a>(
    c: &mut Screen,
    tc: &'a Creator,
    text: &mut Typeface<'a>,
    prompts: &Prompts<'_>,
    (start, y): (i32, i32),
    groups: &[(&[Action], &str)],
    color: (u8, u8, u8),
) -> Result<()> {
    let mut x = start;
    let device = prompts.device();
    for &(actions, caption) in groups {
        // A D-pad pair shares one glyph, but custom mappings retain their own icons.
        let arms =
            actions
                .iter()
                .try_fold(0, |mask, &action| match prompts.glyph(action, device) {
                    Some(Glyph::Dpad(arms)) => Some(mask | arms),
                    _ => None,
                });
        if let Some(arms) = arms.filter(|&arms| arms != 0) {
            x += draw_glyph(c, tc, text, (x, y), &Glyph::Dpad(arms))? + 7;
        } else {
            for &action in actions {
                x += draw_binding(c, tc, text, (x, y), prompts, (action, device), color)? + 7;
            }
        }
        text.draw(c, tc, caption, 15, (x, y + 3), color)?;
        x += text_width(text, caption, 15) + 24;
    }
    Ok(())
}

pub(super) fn controller_line(info: Option<&ControllerStatus>) -> String {
    let Some(info) = info else {
        return "No controller detected".into();
    };
    let name = short(info.name.as_deref().unwrap_or("Controller"), 38);
    let Some(battery) = info.battery else {
        return format!("{name} • Battery not reported");
    };
    let state = match battery.state {
        BatteryState::OnBattery => "Discharging",
        BatteryState::Charging => "Charging",
        BatteryState::Charged => "Full",
    };
    match battery.percent {
        Some(percent) => format!("{name} • {state} · {percent}%"),
        None => format!("{name} • {state}"),
    }
}
pub(super) fn input_tab(index: usize) -> Rect {
    Rect::new(250 + 180 * index as i32, 106, 172, 31)
}
pub(super) fn input_row(slot: usize) -> Rect {
    Rect::new(250, 147 + 32 * slot as i32, 780, 29)
}
pub(super) fn input_back() -> Rect {
    Rect::new(890, 78, 140, 33)
}
pub(super) fn input_edit(index: usize) -> Rect {
    Rect::new(250 + index as i32 * 179, 408, 167, 31)
}
pub(super) fn control_row(index: usize) -> Rect {
    Rect::new(263, 237 + 51 * index as i32, 751, 43)
}

pub(super) fn draw_input_settings<'a>(
    c: &mut Screen,
    tc: &'a Creator,
    text: &mut Typeface<'a>,
    inputs: &InputSettings,
    prompts: &Prompts<'_>,
) -> Result<()> {
    let white = (241, 248, 255);
    let pale = (164, 185, 215);
    let accent = (134, 199, 255);
    let rect = Rect::new(227, 63, 826, 411);
    fill(c, rect, Color::RGB(16, 28, 47))?;
    c.set_draw_color(Color::RGB(75, 114, 164));
    c.draw_rect(rect)?;
    text.draw(c, tc, "Input Settings", 26, (250, 66), white)?;
    let back = if inputs.capture.is_some() {
        "Cancel"
    } else {
        "Back"
    };
    fill(c, input_back(), Color::RGB(38, 59, 90))?;
    text.draw(c, tc, back, 16, (914, 83), white)?;
    for (index, device) in DEVICES.into_iter().enumerate() {
        let r = input_tab(index);
        fill(
            c,
            r,
            if index == inputs.device {
                Color::RGB(61, 94, 139)
            } else {
                Color::RGB(24, 39, 64)
            },
        )?;
        text.draw(c, tc, device.label(), 16, (r.x() + 13, r.y() + 3), white)?;
    }
    let device = DEVICES[inputs.device];
    for (slot, index) in (inputs.first..=Action::ALL.len())
        .take(input_settings::ROWS)
        .enumerate()
    {
        let r = input_row(slot);
        fill(
            c,
            r,
            if index == inputs.selected {
                Color::RGB(61, 94, 139)
            } else {
                Color::RGB(24, 39, 64)
            },
        )?;
        if let Some(action) = Action::ALL.get(index).copied() {
            text.draw(c, tc, action.label(), 16, (r.x() + 12, r.y() + 3), white)?;
            if inputs.capture.is_some() && index == inputs.selected {
                text.draw(
                    c,
                    tc,
                    "Waiting for input…",
                    16,
                    (r.x() + 490, r.y() + 3),
                    accent,
                )?;
            } else {
                draw_binding(
                    c,
                    tc,
                    text,
                    (r.x() + 490, r.y() + 3),
                    prompts,
                    (action, device),
                    accent,
                )?;
            }
        } else {
            text.draw(
                c,
                tc,
                "Restore all defaults",
                16,
                (r.x() + 12, r.y() + 3),
                white,
            )?;
        }
    }
    let message = if inputs.status.is_empty() {
        match device {
            Device::Mouse => "Primary click stays available; the wheel scrolls.",
            _ => "CatTree homescreen only. Kyty game bindings are unchanged.",
        }
    } else {
        &inputs.status
    };
    text.draw(c, tc, &short(message, 85), 15, (250, 381), accent)?;
    if let Some(selected) = inputs.edit {
        for (index, label) in ["Rebind", "Reset binding", "Clear"].into_iter().enumerate() {
            let r = input_edit(index);
            fill(
                c,
                r,
                if selected == index {
                    Color::RGB(61, 94, 139)
                } else {
                    Color::RGB(38, 59, 90)
                },
            )?;
            text.draw(c, tc, label, 15, (r.x() + 12, r.y() + 5), white)?;
        }
    } else {
        draw_prompt_row(
            c,
            tc,
            text,
            prompts,
            (250, 409),
            &[
                (&[Action::Up, Action::Down], "Action"),
                (&[Action::Prev, Action::Next], "Device"),
            ],
            pale,
        )?;
    }
    draw_prompt_row(
        c,
        tc,
        text,
        prompts,
        (250, 442),
        &[(&[Action::Play], "Select"), (&[Action::Back], "Back")],
        pale,
    )?;
    text.draw(
        c,
        tc,
        &format!("{}/{}", inputs.selected + 1, Action::ALL.len() + 1),
        14,
        (963, 448),
        pale,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyphs_keep_sdl_symbols_and_positional_fallback() {
        for (button, label) in [
            (Button::South, ButtonLabel::Cross),
            (Button::East, ButtonLabel::Circle),
            (Button::West, ButtonLabel::Square),
            (Button::North, ButtonLabel::Triangle),
            (Button::South, ButtonLabel::A), // Xbox
            (Button::South, ButtonLabel::B), // Nintendo
            (Button::East, ButtonLabel::A),  // Nintendo confirm
        ] {
            assert_eq!(button_glyph(button, Some(label)), Some(Glyph::Face(label)));
        }
        assert_eq!(
            button_glyph(Button::West, Some(ButtonLabel::Unknown)),
            Some(Glyph::Positional(Button::West))
        );
        assert_eq!(button_glyph(Button::DPadDown, None), Some(Glyph::Dpad(4)));
        assert_eq!(button_glyph(Button::Guide, None), None); // Model-specific keycap.
    }

    #[test]
    fn connected_gamepad_replaces_keyboard_prompt_in_the_renderer() {
        use sdl3::joystick::{JoystickType, VirtualJoystickDescription};
        sdl3::hint::set("SDL_VIDEO_DRIVER", "dummy");
        sdl3::hint::set("SDL_RENDER_DRIVER", "software");
        let sdl = sdl3::init().unwrap();
        let video = sdl.video().unwrap();
        let joystick = sdl.joystick().unwrap();
        let mut pads = Controllers::new(sdl.gamepad().unwrap());
        let bindings = Bindings::default();
        let mut c = video
            .window("Prompt renderer", 320, 100)
            .hidden()
            .build()
            .unwrap()
            .into_canvas();
        let tc = c.texture_creator();
        let mut text = Typeface::new().unwrap();
        let mut render = |pads: &Controllers| {
            c.set_draw_color(Color::RGB(0, 0, 0));
            c.clear();
            draw_prompt_row(
                &mut c,
                &tc,
                &mut text,
                &Prompts {
                    pads,
                    bindings: &bindings,
                },
                (0, 0),
                &[(&[Action::Play], "Select")],
                (228, 239, 255),
            )
            .unwrap();
            let frame = c
                .read_pixels(None)
                .unwrap()
                .convert_format(PixelFormat::RGBA32)
                .unwrap();
            let offset = frame.pitch() as usize + 11 * 4; // Top of the button outline.
            frame.with_lock(|rgba| <[u8; 3]>::try_from(&rgba[offset..offset + 3]).unwrap())
        };

        assert_eq!(render(&pads), [0, 0, 0]); // Keyboard text begins below this pixel.
        let pad = joystick
            .attach_virtual_joystick(
                VirtualJoystickDescription::new()
                    .name("CatTree glyph test")
                    .joystick_type(JoystickType::Gamepad)
                    .with_button(Button::South),
            )
            .unwrap();
        assert!(pads.add(pad.id()));
        assert_eq!(render(&pads), [108, 139, 179]); // Actual graphics, not a text-only A.
        let id = pad.id();
        drop(pad);
        assert!(pads.remove(id));
        assert_eq!(render(&pads), [0, 0, 0]);
    }
}
