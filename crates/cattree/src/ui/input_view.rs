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
    pub(super) fn hint(&self, action: Action) -> String {
        self.binding(
            action,
            if self.pads.active_id().is_some() {
                Device::Controller
            } else {
                Device::Keyboard
            },
        )
    }
    pub(super) fn nav(&self, first: Action, second: Action) -> String {
        let compact = |action| {
            let key = self.hint(action);
            match key.as_str() {
                "Up" => "↑".into(),
                "Down" => "↓".into(),
                "Left" => "←".into(),
                "Right" => "→".into(),
                "D-pad Up" => "D↑".into(),
                "D-pad Down" => "D↓".into(),
                "D-pad Left" => "D←".into(),
                "D-pad Right" => "D→".into(),
                _ => short(&key, 10),
            }
        };
        format!("{} / {}", compact(first), compact(second))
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
            let label = if inputs.capture.is_some() && index == inputs.selected {
                "Waiting for input…".into()
            } else {
                prompts.binding(action, device)
            };
            text.draw(c, tc, action.label(), 16, (r.x() + 12, r.y() + 3), white)?;
            text.draw(
                c,
                tc,
                &short(&label, 50),
                16,
                (r.x() + 490, r.y() + 3),
                accent,
            )?;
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
        text.draw(
            c,
            tc,
            &format!(
                "{} Action   {} Device",
                prompts.nav(Action::Up, Action::Down),
                prompts.nav(Action::Prev, Action::Next)
            ),
            15,
            (250, 412),
            pale,
        )?;
    }
    text.draw(
        c,
        tc,
        &format!(
            "{} Select   {} Back",
            prompts.hint(Action::Play),
            prompts.hint(Action::Back)
        ),
        15,
        (250, 445),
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
