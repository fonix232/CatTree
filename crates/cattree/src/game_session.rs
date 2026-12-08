// SPDX-License-Identifier: GPL-3.0-or-later
use cattree_core::Launch;
use cattree_kyty::{config::Config, library};
use std::{
    io,
    process::ExitStatus,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

pub(crate) fn summary(result: io::Result<ExitStatus>) -> String {
    match result {
        Ok(status) if status.success() => String::new(),
        Ok(status) => format!("Kyty runner exited with {status}. Check its log."),
        Err(e) => format!("Could not start Kyty: {e}"),
    }
}

pub(crate) enum Update {
    Ready(library::PreparedLaunch),
    Finished(String),
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Preparing(Receiver<io::Result<library::PreparedLaunch>>),
    Running(library::RunningLaunch),
}

pub(crate) struct Resident {
    state: State,
    /// Standalone Gamescope needs to hand off its fullscreen surface.
    pub(crate) standalone_gamescope: bool,
}
impl Resident {
    pub(crate) fn new(standalone_gamescope: bool) -> Self {
        Self {
            state: State::Idle,
            standalone_gamescope,
        }
    }

    pub(crate) fn busy(&self) -> bool {
        !matches!(self.state, State::Idle)
    }

    pub(crate) fn start(&mut self, cfg: &Config, launch: Launch) -> io::Result<()> {
        if self.busy() {
            return Err(io::Error::other("a game is already starting or running"));
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let cfg = cfg.clone();
        thread::Builder::new()
            .name("cattree-game-prepare".into())
            .spawn(move || {
                let _ = tx.send(library::command(&cfg, &launch));
            })?;
        self.state = State::Preparing(rx);
        Ok(())
    }

    // Called after the window is hidden when Gamescope owns the physical display.
    pub(crate) fn spawn(&mut self, prepared: library::PreparedLaunch) -> io::Result<()> {
        self.state = State::Running(prepared.spawn()?);
        Ok(())
    }

    pub(crate) fn poll(&mut self) -> Option<Update> {
        let update = match &mut self.state {
            State::Idle => return None,
            State::Preparing(rx) => match rx.try_recv() {
                Ok(Ok(prepared)) => Update::Ready(prepared),
                Ok(Err(e)) => Update::Finished(summary(Err(e))),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    Update::Finished(summary(Err(io::Error::other("launch preparation stopped"))))
                }
            },
            State::Running(game) => match game.try_wait() {
                Ok(None) => return None,
                Ok(Some(status)) => Update::Finished(summary(Ok(status))),
                Err(e) => Update::Finished(summary(Err(e))),
            },
        };
        self.state = State::Idle;
        Some(update)
    }
}
