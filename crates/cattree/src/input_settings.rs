// SPDX-License-Identifier: GPL-3.0-or-later
use crate::bindings::{self, Action, Bindings, Device, Input};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

pub const DEVICES: [Device; 3] = [Device::Controller, Device::Keyboard, Device::Mouse];
pub const ROWS: usize = 7;
const CAPTURE_TIME: Duration = Duration::from_secs(10);

pub struct InputSettings {
    pub bindings: Bindings,
    path: PathBuf,
    pub device: usize,
    pub selected: usize,
    pub first: usize,
    pub capture: Option<Instant>,
    pub edit: Option<usize>,
    pub status: String,
}

impl InputSettings {
    pub fn load(demo: bool) -> Self {
        let path = bindings::default_path();
        let mut status = String::new();
        let bindings = if demo {
            Bindings::default()
        } else {
            Bindings::load(&path).unwrap_or_else(|e| {
                status = format!(
                    "Saved bindings unreadable; using defaults. Reset or rebind to repair: {e}"
                );
                Bindings::default()
            })
        };
        Self {
            bindings,
            path,
            device: 0,
            selected: 0,
            first: 0,
            capture: None,
            edit: None,
            status,
        }
    }
    pub fn open(&mut self, connected: bool) {
        self.device = usize::from(!connected);
        self.select(0);
        self.capture = None;
        self.edit = None;
    }
    pub fn select(&mut self, row: usize) {
        self.selected = row.min(Action::ALL.len());
        if self.selected < self.first {
            self.first = self.selected;
        }
        if self.selected >= self.first + ROWS {
            self.first = self.selected + 1 - ROWS;
        }
    }
    pub fn choose_device(&mut self, index: usize) {
        self.device = index.min(DEVICES.len() - 1);
        self.capture = None;
        self.edit = None;
    }
    pub fn activate(&mut self, controller: bool, demo: bool) {
        if self.selected == Action::ALL.len() {
            self.save(Bindings::default(), "Restored default bindings.", demo);
        } else if self.device == 0 && !controller {
            self.status = "Connect a controller to record a button.".into();
        } else {
            self.capture = Some(Instant::now());
            self.status = match DEVICES[self.device] {
                Device::Controller => "Press a controller button.",
                Device::Keyboard => "Press a key. Esc cancels.",
                Device::Mouse => "Press a secondary, middle, or side mouse button.",
            }
            .into();
        }
    }
    pub fn change_current(&mut self, clear: bool, demo: bool) {
        let Some(&action) = Action::ALL.get(self.selected) else {
            return;
        };
        let mut candidate = self.bindings.clone();
        let device = DEVICES[self.device];
        let result = if clear {
            candidate.clear(action, device)
        } else {
            candidate.reset(action, device)
        };
        match result {
            Ok(()) => self.save(
                candidate,
                if clear {
                    "Binding cleared."
                } else {
                    "Binding reset."
                },
                demo,
            ),
            Err(error) => self.status = error.into(),
        }
    }
    pub fn tick(&mut self) -> bool {
        if self.capture.is_some_and(|at| at.elapsed() >= CAPTURE_TIME) {
            self.cancel("Mapping timed out. No changes made.");
            true
        } else {
            false
        }
    }
    pub fn cancel(&mut self, message: &str) {
        self.capture = None;
        self.status = message.into();
    }
    pub fn record(&mut self, input: Input, demo: bool) {
        if input.device() != DEVICES[self.device] {
            self.status = format!(
                "Detected {}. Use the {} tab to bind it.",
                input.label(),
                input.device().label(),
            );
            return;
        }
        let mut candidate = self.bindings.clone();
        match candidate.bind(Action::ALL[self.selected], input) {
            Ok(()) => {
                self.capture = None;
                self.edit = None;
                self.save(candidate, "Binding saved.", demo);
            }
            Err(error) => self.status = error.into(),
        }
    }
    fn save(&mut self, candidate: Bindings, message: &str, demo: bool) {
        if !demo && let Err(e) = candidate.save(&self.path) {
            self.status = format!("Could not save bindings: {e}");
            return;
        }
        self.bindings = candidate;
        self.status = if demo {
            "Preview only; bindings aren’t saved.".into()
        } else {
            message.into()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdl3::keyboard::Keycode;

    #[test]
    fn function_key_from_mouse_is_reported_as_keyboard() {
        let mut menu = InputSettings::load(true);
        menu.select(
            Action::ALL
                .iter()
                .position(|&a| a == Action::ToggleMusic)
                .unwrap(),
        );
        menu.choose_device(2); // Mouse
        menu.activate(false, true);
        menu.record(Input::Key(Keycode::F14), true);
        assert_eq!(
            menu.status,
            "Detected F14. Use the Keyboard tab to bind it."
        );
        assert!(menu.capture.is_some());
        assert_eq!(menu.bindings.action(Input::Key(Keycode::F14)), None);
        menu.choose_device(1); // Keyboard
        menu.activate(false, true);
        menu.record(Input::Key(Keycode::F14), true);
        assert!(menu.capture.is_none());
        assert_eq!(
            menu.bindings.action(Input::Key(Keycode::F14)),
            Some(Action::ToggleMusic)
        );
        menu.change_current(false, true);
        assert_eq!(menu.bindings.action(Input::Key(Keycode::F14)), None);
    }
}
