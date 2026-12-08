// SPDX-License-Identifier: GPL-3.0-or-later
//! Own the homescreen's SDL gamepad handles and choose a status source.
use std::collections::{BTreeMap, btree_map::Entry};

use sdl3::{
    GamepadSubsystem,
    gamepad::{Button, ButtonLabel, Gamepad},
    joystick::{JoystickId, PowerInfo, PowerLevel},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BatteryState {
    OnBattery,
    Charging,
    Charged,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Battery {
    pub state: BatteryState,
    pub percent: Option<u8>,
}

impl Battery {
    fn from_sdl(info: PowerInfo) -> Option<Self> {
        let state = match info.state {
            PowerLevel::OnBattery => BatteryState::OnBattery,
            PowerLevel::Charging => BatteryState::Charging,
            PowerLevel::Charged => BatteryState::Charged,
            PowerLevel::Unknown | PowerLevel::Error | PowerLevel::NoBattery => return None,
        };
        Some(Self {
            state,
            percent: u8::try_from(info.percentage).ok().filter(|p| *p <= 100),
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ControllerStatus {
    pub name: Option<String>,
    pub battery: Option<Battery>,
}

pub(crate) struct Controllers {
    // Drop all gamepad handles before the subsystem they rely on.
    pads: BTreeMap<JoystickId, Gamepad>,
    subsystem: GamepadSubsystem,
    // Only intentional, accepted inputs are recorded. Stick drift, reset
    // events at open/disconnect, etc. must not steal the status display.
    recent: Vec<JoystickId>,
}

impl Controllers {
    pub(crate) fn new(subsystem: GamepadSubsystem) -> Self {
        let current = subsystem.gamepads().unwrap_or_default();
        let mut controllers = Self {
            pads: BTreeMap::new(),
            subsystem,
            recent: Vec::new(),
        };
        for id in current {
            controllers.add(id);
        }
        controllers
    }

    /// Open once; SDL can enqueue an Added event for an enumerated device.
    pub(crate) fn add(&mut self, id: JoystickId) -> bool {
        if let Entry::Vacant(slot) = self.pads.entry(id)
            && let Ok(gamepad) = self.subsystem.open(id)
        {
            slot.insert(gamepad);
            return true;
        }
        false
    }

    pub(crate) fn remove(&mut self, id: JoystickId) -> bool {
        self.recent.retain(|&recent| recent != id);
        self.pads.remove(&id).is_some()
    }

    /// Record an accepted button press or deliberate axis navigation.
    /// Returns false for inputs from devices that are no longer connected.
    pub(crate) fn note_activity(&mut self, id: JoystickId) -> bool {
        if !self.pads.get(&id).is_some_and(Gamepad::connected) {
            return false;
        }
        if self.recent.last() != Some(&id) {
            self.recent.retain(|&recent| recent != id);
            self.recent.push(id);
        }
        true
    }

    pub(crate) fn active_id(&self) -> Option<JoystickId> {
        self.recent
            .iter()
            .rev()
            .copied()
            .find(|id| self.pads.get(id).is_some_and(Gamepad::connected))
            .or_else(|| {
                self.pads
                    .iter()
                    .find(|(_, pad)| pad.connected())
                    .map(|(&id, _)| id)
            })
    }

    pub(crate) fn label(&self, button: Button) -> Option<ButtonLabel> {
        let pad = self.pads.get(&self.active_id()?)?;
        if !pad.has_button(button) {
            return None;
        }
        match pad.button_label_for_gamepad_type(button) {
            ButtonLabel::Unknown => None,
            label => Some(label),
        }
    }

    pub(crate) fn active_status(&self) -> Option<ControllerStatus> {
        let pad = self.pads.get(&self.active_id()?)?;
        Some(ControllerStatus {
            name: pad.name(),
            // SDL_GetGamepadPowerInfo (SDL 3.2+) uses this same handle.
            // Do not open a second device or enable enhanced HID reports.
            battery: Battery::from_sdl(pad.power_info()),
        })
    }

    pub(crate) fn clear(&mut self) {
        self.recent.clear();
        self.pads.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdl3::{
        event::Event,
        gamepad::Axis,
        joystick::{JoystickType, VirtualJoystickDescription},
    };

    #[test]
    fn maps_only_reported_power_and_percent() {
        let read = |state, percentage| Battery::from_sdl(PowerInfo { state, percentage });
        assert_eq!(read(PowerLevel::Unknown, 0), None);
        assert_eq!(read(PowerLevel::Error, 0), None);
        assert_eq!(read(PowerLevel::NoBattery, 100), None);
        assert_eq!(
            read(PowerLevel::OnBattery, 0),
            Some(Battery {
                state: BatteryState::OnBattery,
                percent: Some(0)
            })
        );
        assert_eq!(
            read(PowerLevel::Charging, 56),
            Some(Battery {
                state: BatteryState::Charging,
                percent: Some(56)
            })
        );
        assert_eq!(
            read(PowerLevel::Charged, -1),
            Some(Battery {
                state: BatteryState::Charged,
                percent: None
            })
        );
        assert_eq!(read(PowerLevel::Charging, 101).unwrap().percent, None);
    }

    #[test]
    fn enumerates_and_follows_virtual_hotplug() {
        let sdl = sdl3::init().unwrap();
        let joystick = sdl.joystick().unwrap();
        let gamepads = sdl.gamepad().unwrap();
        let mut pump = sdl.event_pump().unwrap();
        let make = |name| {
            joystick
                .attach_virtual_joystick(
                    VirtualJoystickDescription::new()
                        .name(name)
                        .joystick_type(JoystickType::Gamepad)
                        .with_axis(Axis::LeftX)
                        .with_button(Button::South),
                )
                .unwrap()
        };
        let one = make("CatTree test pad one");
        let id1 = one.id();
        let mut controllers = Controllers::new(gamepads);
        assert!(!controllers.add(id1)); // Already enumerated.
        assert!(controllers.note_activity(id1));
        assert_eq!(controllers.active_id(), Some(id1));
        let status = controllers.active_status().unwrap();
        assert_eq!(status.name.as_deref(), Some("CatTree test pad one"));
        assert_eq!(status.battery, None); // SDL virtual pads report no battery.
        assert!(controllers.label(Button::South).is_some());
        assert_eq!(controllers.label(Button::East), None); // Unmapped.

        let two = make("CatTree test pad two");
        let id2 = two.id();
        let mut add_event = false;
        for event in pump.poll_iter() {
            if let Event::GamepadAdded { which, .. } = event {
                add_event |= which == id2;
                controllers.add(which);
            }
        }
        assert!(add_event, "SDL failed to report GamepadAdded");
        assert_eq!(controllers.active_id(), Some(id1)); // Hotplug alone doesn't steal activity.
        let virtual_pad = joystick.open(id2).unwrap();
        virtual_pad.set_virtual_button(0, true).unwrap();
        let mut pressed = false;
        for event in pump.poll_iter() {
            if let Event::GamepadButtonDown {
                which,
                button: Button::South,
                ..
            } = event
                && which == id2
            {
                assert!(controllers.note_activity(which));
                pressed = true;
                assert_eq!(
                    crate::bindings::Bindings::default()
                        .action(crate::bindings::Input::Button(Button::South)),
                    Some(crate::bindings::Action::Play)
                );
            }
        }
        assert!(pressed, "SDL virtual pad did not send Confirm");
        assert_eq!(controllers.active_id(), Some(id2));
        drop(virtual_pad);

        drop(two);
        let mut remove_event = false;
        for event in pump.poll_iter() {
            if let Event::GamepadRemoved { which, .. } = event {
                remove_event |= which == id2;
                controllers.remove(which);
            }
        }
        assert!(remove_event, "SDL failed to report GamepadRemoved");
        assert!(!controllers.note_activity(id2));
        assert_eq!(controllers.active_id(), Some(id1));
        controllers.clear();
        assert!(controllers.active_status().is_none());
        assert_eq!(controllers.label(Button::South), None);
    }
}
