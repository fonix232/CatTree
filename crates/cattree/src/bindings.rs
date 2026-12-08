// SPDX-License-Identifier: GPL-3.0-or-later
use sdl3::{gamepad::Button, keyboard::Keycode, mouse::MouseButton};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Prev,
    Next,
    Up,
    Down,
    Play,
    Back,
    ToggleMusic,
}

impl Action {
    pub const ALL: [Self; 7] = [
        Self::Prev,
        Self::Next,
        Self::Up,
        Self::Down,
        Self::Play,
        Self::Back,
        Self::ToggleMusic,
    ];
    const NAMES: [&str; Self::ALL.len()] = [
        "previous",
        "next",
        "up",
        "down",
        "play",
        "back",
        "toggle_music",
    ];
    fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
    pub fn label(self) -> &'static str {
        [
            "Previous / Left",
            "Next / Right",
            "Up",
            "Down",
            "Play / Select",
            "Back",
            "Toggle title music",
        ][self as usize]
    }
    pub fn repeats(self) -> bool {
        matches!(self, Self::Prev | Self::Next | Self::Up | Self::Down)
    }
    fn required(self, device: Device) -> bool {
        match device {
            Device::Mouse => false,
            Device::Keyboard | Device::Controller => {
                // Escape always works, even when the keyboard Back row is unbound.
                !(self == Self::Back && device == Device::Keyboard)
                    && (self.repeats() || matches!(self, Self::Play | Self::Back))
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Device {
    Keyboard,
    Controller,
    Mouse,
}

impl Device {
    pub const ALL: [Self; 3] = [Self::Keyboard, Self::Controller, Self::Mouse];
    fn name(self) -> &'static str {
        ["keyboard", "controller", "mouse"][self as usize]
    }
    pub fn label(self) -> &'static str {
        ["Keyboard", "Controller", "Mouse"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Input {
    Key(Keycode),
    Button(Button),
    Mouse(MouseButton),
}

impl Input {
    pub fn device(self) -> Device {
        match self {
            Self::Key(_) => Device::Keyboard,
            Self::Button(_) => Device::Controller,
            Self::Mouse(_) => Device::Mouse,
        }
    }
    pub fn label(self) -> String {
        match self {
            Self::Key(key) => key.name(),
            Self::Button(button) => match button {
                Button::South => "A / Cross".into(),
                Button::East => "B / Circle".into(),
                Button::West => "X / Square".into(),
                Button::North => "Y / Triangle".into(),
                Button::Guide => "Home / PS".into(),
                Button::Start => "Menu / Options".into(),
                Button::Back => "View / Share".into(),
                Button::DPadLeft => "D-pad Left".into(),
                Button::DPadRight => "D-pad Right".into(),
                Button::DPadUp => "D-pad Up".into(),
                Button::DPadDown => "D-pad Down".into(),
                Button::LeftShoulder => "LB / L1".into(),
                Button::RightShoulder => "RB / R1".into(),
                Button::LeftStick => "Left stick click".into(),
                Button::RightStick => "Right stick click".into(),
                _ => self.wire_name().unwrap_or("Controller button").into(),
            },
            Self::Mouse(button) => match button {
                MouseButton::Left => "Left click",
                MouseButton::Right => "Right click",
                MouseButton::Middle => "Middle click",
                MouseButton::X1 => "Mouse 4",
                MouseButton::X2 => "Mouse 5",
                MouseButton::Unknown => "Unknown mouse button",
            }
            .into(),
        }
    }
    fn validate(self, action: Action) -> Result<(), &'static str> {
        match self {
            Self::Key(Keycode::Escape) if action != Action::Back => {
                Err("Esc is reserved for Back.")
            }
            Self::Mouse(MouseButton::Left) => Err("Left click is reserved for pointer selection."),
            Self::Key(key)
                if key == Keycode::Unknown || Keycode::from_name(&key.name()) != Some(key) =>
            {
                Err("That key cannot be saved.")
            }
            Self::Mouse(MouseButton::Unknown) => Err("That mouse button cannot be saved."),
            _ => Ok(()),
        }
    }
    fn wire_name(self) -> Option<&'static str> {
        match self {
            Self::Button(b) => PAD
                .iter()
                .find_map(|&(name, button)| (button == b).then_some(name)),
            Self::Mouse(b) => MOUSE
                .iter()
                .find_map(|&(name, button)| (button == b).then_some(name)),
            Self::Key(_) => None,
        }
    }
    fn encode(self) -> Option<String> {
        match self {
            Self::Key(key) => Some(key.name()),
            _ => Some(self.wire_name()?.into()),
        }
    }
    fn decode(device: Device, name: &str) -> Option<Self> {
        match device {
            Device::Keyboard => Keycode::from_name(name).map(Self::Key),
            Device::Controller => PAD
                .iter()
                .find_map(|&(code, b)| (code == name).then_some(Self::Button(b))),
            Device::Mouse => MOUSE
                .iter()
                .find_map(|&(code, b)| (code == name).then_some(Self::Mouse(b))),
        }
    }
}

const PAD: &[(&str, Button)] = &[
    ("north", Button::North),
    ("east", Button::East),
    ("south", Button::South),
    ("west", Button::West),
    ("back", Button::Back),
    ("guide", Button::Guide),
    ("start", Button::Start),
    ("left_stick", Button::LeftStick),
    ("right_stick", Button::RightStick),
    ("left_shoulder", Button::LeftShoulder),
    ("right_shoulder", Button::RightShoulder),
    ("dpad_up", Button::DPadUp),
    ("dpad_down", Button::DPadDown),
    ("dpad_left", Button::DPadLeft),
    ("dpad_right", Button::DPadRight),
    ("misc1", Button::Misc1),
    ("misc2", Button::Misc2),
    ("misc3", Button::Misc3),
    ("misc4", Button::Misc4),
    ("misc5", Button::Misc5),
    ("misc6", Button::Misc6),
    ("right_paddle1", Button::RightPaddle1),
    ("left_paddle1", Button::LeftPaddle1),
    ("right_paddle2", Button::RightPaddle2),
    ("left_paddle2", Button::LeftPaddle2),
    ("touchpad", Button::Touchpad),
];
const MOUSE: &[(&str, MouseButton)] = &[
    ("middle", MouseButton::Middle),
    ("right", MouseButton::Right),
    ("mouse4", MouseButton::X1),
    ("mouse5", MouseButton::X2),
];

const KEYS: [Keycode; Action::ALL.len()] = [
    Keycode::Left,
    Keycode::Right,
    Keycode::Up,
    Keycode::Down,
    Keycode::Return,
    Keycode::Escape,
    Keycode::M,
];
const BUTTONS: [Button; Action::ALL.len()] = [
    Button::DPadLeft,
    Button::DPadRight,
    Button::DPadUp,
    Button::DPadDown,
    Button::South,
    Button::East,
    Button::LeftShoulder,
];
const ALIASES: &[(Input, Action)] = &[
    (Input::Key(Keycode::A), Action::Prev),
    (Input::Key(Keycode::D), Action::Next),
    (Input::Key(Keycode::W), Action::Up),
    (Input::Key(Keycode::S), Action::Down),
    (Input::Key(Keycode::Space), Action::Play),
    (Input::Key(Keycode::KpEnter), Action::Play),
];

fn default_input(action: Action, device: Device) -> Option<Input> {
    match device {
        Device::Keyboard => Some(Input::Key(KEYS[action as usize])),
        Device::Controller => Some(Input::Button(BUTTONS[action as usize])),
        Device::Mouse if action == Action::Back => Some(Input::Mouse(MouseButton::Right)),
        Device::Mouse => None,
    }
}

// Outer None means inherit the default; inner None is an explicit unbind.
type Rows = [[Option<Option<Input>>; Action::ALL.len()]; Device::ALL.len()];
type Wire = BTreeMap<String, BTreeMap<String, Option<String>>>;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Bindings {
    overrides: Rows,
}

impl Bindings {
    pub fn has_custom(&self, action: Action, device: Device) -> bool {
        self.overrides[device as usize][action as usize].is_some()
    }

    pub fn binding(&self, action: Action, device: Device) -> Option<Input> {
        self.overrides[device as usize][action as usize]
            .unwrap_or_else(|| default_input(action, device))
    }
    fn owner(&self, input: Input) -> Option<Action> {
        Action::ALL
            .into_iter()
            .find(|&a| self.binding(a, input.device()) == Some(input))
    }
    pub fn action(&self, input: Input) -> Option<Action> {
        if input == Input::Key(Keycode::Escape) {
            return Some(Action::Back);
        }
        self.owner(input).or_else(|| {
            // A remapped primary shadows a default synonym; explicitly
            // editing an action also suppresses its stock synonyms.
            ALIASES.iter().find_map(|&(alias, action)| {
                (input == alias
                    && self.overrides[input.device() as usize][action as usize].is_none())
                .then_some(action)
            })
        })
    }
    pub fn bind(&mut self, action: Action, input: Input) -> Result<(), &'static str> {
        self.set(action, input.device(), Some(Some(input)))
    }
    pub fn clear(&mut self, action: Action, device: Device) -> Result<(), &'static str> {
        self.set(action, device, Some(None))
    }
    pub fn reset(&mut self, action: Action, device: Device) -> Result<(), &'static str> {
        self.set(action, device, None)
    }
    fn set(
        &mut self,
        action: Action,
        device: Device,
        choice: Option<Option<Input>>,
    ) -> Result<(), &'static str> {
        let current = self.binding(action, device);
        let next = choice.unwrap_or_else(|| default_input(action, device));
        let mut draft = self.clone();
        if let Some(next) = next {
            next.validate(action)?;
            if let Some(other) = self.owner(next).filter(|&other| other != action) {
                // Swap compatible bindings. Esc is never displaced; an optional
                // action may relinquish a binding when there is nothing to swap.
                let replacement = current.filter(|input| input.validate(other).is_ok());
                draft.overrides[device as usize][other as usize] = Some(replacement);
            }
        }
        draft.overrides[device as usize][action as usize] = choice;
        draft.validate()?;
        *self = draft;
        Ok(())
    }
    fn validate(&self) -> Result<(), &'static str> {
        for device in Device::ALL {
            let mut seen = Vec::new();
            for action in Action::ALL {
                match self.binding(action, device) {
                    Some(input) => {
                        input.validate(action)?;
                        if seen.contains(&input) {
                            return Err("Two actions use the same input.");
                        }
                        seen.push(input);
                    }
                    None if action.required(device) => {
                        return Err("Navigation, Select and controller Back need a binding.");
                    }
                    None => {}
                }
            }
        }
        Ok(())
    }
    pub fn load(path: &Path) -> io::Result<Self> {
        const LIMIT: u64 = 16 * 1024;
        match fs::metadata(path) {
            Ok(meta) if !meta.is_file() || meta.len() > LIMIT => {
                return Err(invalid("expected a bindings file under 16 KiB"));
            }
            Ok(_) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        }
        let mut data = Vec::new();
        fs::File::open(path)?
            .take(LIMIT + 1)
            .read_to_end(&mut data)?;
        if data.len() as u64 > LIMIT {
            return Err(invalid("bindings file exceeds 16 KiB"));
        }
        let overrides: Wire = serde_json::from_slice(&data)?;
        let mut result = Self::default();
        for (device, actions) in overrides {
            let device = Device::ALL
                .into_iter()
                .find(|d| d.name() == device)
                .ok_or_else(|| invalid("unknown input device"))?;
            for (action, input) in actions {
                // Ignore pre-navigation screen shortcuts while preserving
                // all other custom bindings. The next save drops these keys.
                if matches!(
                    action.as_str(),
                    "options" | "trophies" | "control_center" | "settings"
                ) {
                    continue;
                }
                let action = Action::ALL
                    .into_iter()
                    .find(|a| a.name() == action)
                    .ok_or_else(|| invalid("unknown launcher action"))?;
                let choice = input
                    .map(|s| {
                        Input::decode(device, &s).ok_or_else(|| invalid("unknown launcher input"))
                    })
                    .transpose()?;
                result.overrides[device as usize][action as usize] = Some(choice);
            }
        }
        result.validate().map_err(invalid)?;
        Ok(result)
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        self.validate().map_err(invalid)?;
        let mut wire = Wire::new();
        for device in Device::ALL {
            for action in Action::ALL {
                if let Some(choice) = self.overrides[device as usize][action as usize] {
                    let name = choice
                        .map(|input| {
                            input
                                .encode()
                                .ok_or_else(|| invalid("unknown launcher input"))
                        })
                        .transpose()?;
                    wire.entry(device.name().into())
                        .or_default()
                        .insert(action.name().into(), name);
                }
            }
        }
        let parent = path
            .parent()
            .ok_or_else(|| invalid("bindings path needs a directory"))?;
        fs::create_dir_all(parent)?;
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temp = parent.join(format!(
            ".bindings-{}-{stamp}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        let result = (|| {
            serde_json::to_writer_pretty(&mut file, &wire)?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub fn default_path() -> PathBuf {
    cattree_kyty::config::xdg("XDG_CONFIG_HOME", ".config").join("cattree/bindings.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_aliases_are_displaced_by_explicit_binds() {
        let mut bindings = Bindings::default();
        assert_eq!(bindings.action(Input::Key(Keycode::D)), Some(Action::Next));
        assert_eq!(bindings.action(Input::Button(Button::Start)), None);
        bindings
            .bind(Action::ToggleMusic, Input::Key(Keycode::D))
            .unwrap();
        assert_eq!(
            bindings.action(Input::Key(Keycode::D)),
            Some(Action::ToggleMusic)
        );
        assert_eq!(bindings.action(Input::Key(Keycode::M)), None);
        assert_eq!(
            bindings.action(Input::Key(Keycode::Right)),
            Some(Action::Next)
        );
        bindings
            .reset(Action::ToggleMusic, Device::Keyboard)
            .unwrap();
        assert_eq!(bindings.action(Input::Key(Keycode::D)), Some(Action::Next));
        assert_eq!(
            bindings.action(Input::Key(Keycode::M)),
            Some(Action::ToggleMusic)
        );
        assert!(Action::Next.repeats());
        assert!(!Action::Play.repeats());
        assert_eq!(Device::Controller.label(), "Controller");
        assert_eq!(Action::ToggleMusic.label(), "Toggle title music");
        assert_eq!(Input::Button(Button::North).label(), "Y / Triangle");
    }

    #[test]
    fn swaps_or_displaces_without_losing_recovery_controls() {
        let mut bindings = Bindings::default();
        bindings
            .bind(Action::Play, Input::Button(Button::LeftShoulder))
            .unwrap();
        assert_eq!(
            bindings.action(Input::Button(Button::South)),
            Some(Action::ToggleMusic)
        );
        assert_eq!(
            bindings.action(Input::Button(Button::LeftShoulder)),
            Some(Action::Play)
        );
        assert!(bindings.clear(Action::Back, Device::Controller).is_err());
        assert!(bindings.clear(Action::Play, Device::Keyboard).is_err());
        assert!(
            bindings
                .bind(Action::Play, Input::Key(Keycode::Escape))
                .is_err()
        );
        assert!(
            bindings
                .bind(Action::Back, Input::Key(Keycode::Return))
                .is_err()
        );
        assert_eq!(
            bindings.action(Input::Key(Keycode::Return)),
            Some(Action::Play)
        );
        assert!(
            bindings
                .bind(Action::Play, Input::Mouse(MouseButton::Left))
                .is_err()
        );
        bindings
            .bind(Action::ToggleMusic, Input::Mouse(MouseButton::Right))
            .unwrap();
        assert_eq!(
            bindings.action(Input::Mouse(MouseButton::Right)),
            Some(Action::ToggleMusic)
        );
        bindings.clear(Action::Back, Device::Keyboard).unwrap();
        assert_eq!(
            bindings.action(Input::Key(Keycode::Escape)),
            Some(Action::Back)
        );
    }

    #[test]
    fn persisted_gamepad_names_cover_normalized_sdl_buttons() {
        let mut seen = Vec::new();
        for &(name, button) in PAD {
            assert!(!seen.contains(&button));
            seen.push(button);
            let input = Input::Button(button);
            assert_eq!(input.encode().as_deref(), Some(name));
            assert_eq!(Input::decode(Device::Controller, name), Some(input));
        }
        let mut bindings = Bindings::default();
        assert!(!bindings.has_custom(Action::Play, Device::Controller));
        bindings
            .bind(Action::Play, Input::Button(Button::South))
            .unwrap();
        assert!(bindings.has_custom(Action::Play, Device::Controller));
        bindings.reset(Action::Play, Device::Controller).unwrap();
        assert!(!bindings.has_custom(Action::Play, Device::Controller));
    }

    #[test]
    fn round_trip_saves_modifications_and_rejects_ambiguous_files() {
        let p = std::env::temp_dir().join(format!("cattree-bindings-{}.json", std::process::id()));
        let mut bindings = Bindings::default();
        bindings
            .bind(Action::ToggleMusic, Input::Button(Button::Touchpad))
            .unwrap();
        bindings
            .bind(Action::ToggleMusic, Input::Mouse(MouseButton::X1))
            .unwrap();
        bindings
            .bind(Action::ToggleMusic, Input::Key(Keycode::F4))
            .unwrap();
        bindings.clear(Action::Back, Device::Keyboard).unwrap();
        bindings.save(&p).unwrap();
        assert_eq!(Bindings::load(&p).unwrap(), bindings);
        fs::write(&p, br#"{"keyboard":{"options": "O", "trophies":null,"toggle_music":"F4"},"controller":{"control_center":"guide","settings":"right_shoulder"}}"#).unwrap();
        let migrated = Bindings::load(&p).unwrap();
        assert_eq!(
            migrated.action(Input::Key(Keycode::F4)),
            Some(Action::ToggleMusic)
        );
        assert_eq!(migrated.action(Input::Key(Keycode::O)), None);
        assert_eq!(migrated.action(Input::Button(Button::Guide)), None);
        migrated.save(&p).unwrap();
        let saved = fs::read_to_string(&p).unwrap();
        for removed in ["options", "trophies", "control_center", "settings"] {
            assert!(!saved.contains(removed));
        }

        fs::write(&p, br#"{"keyboard":{"toggle_music":"Return"}}"#).unwrap();
        assert!(Bindings::load(&p).is_err());
        fs::write(&p, br#"{"keyboard":{"toggle_music":"Escape"}}"#).unwrap();
        assert!(Bindings::load(&p).is_err());
        fs::remove_file(&p).unwrap();
        assert_eq!(Bindings::load(&p).unwrap(), Bindings::default());
        assert!(default_path().ends_with("cattree/bindings.json"));
    }
}
