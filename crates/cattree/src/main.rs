// SPDX-License-Identifier: GPL-3.0-or-later
mod bindings;
mod controllers;
mod game_session;
mod input_settings;
mod ui;

use cattree_core::Launch;
use cattree_kyty::{
    config::{self, Config},
    library,
};
use std::{
    env,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("CatTree: {e}");
            ExitCode::FAILURE
        }
    }
}
#[derive(Default)]
struct Opts {
    demo: bool,
    fullscreen: bool,
    child: bool,
    frame: Option<PathBuf>,
    select: Option<PathBuf>,
    status: String,
    offload: Option<bool>,
}
fn run() -> Result<()> {
    let mut opts = Opts::default();
    let mut args = env::args_os().skip(1);
    let mut inspect = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--demo") => opts.demo = true,
            Some("--show-launch-args") => {
                inspect = Some(PathBuf::from(
                    args.next().ok_or("--show-launch-args needs a game path")?,
                ))
            }
            Some("--fullscreen") => opts.fullscreen = true,
            Some("--offload-menu") => opts.offload = Some(true),
            Some("--keep-menu") => opts.offload = Some(false),
            Some("--ui-worker") => opts.child = true,
            Some("--frame") => {
                opts.frame = Some(
                    args.next()
                        .ok_or("--frame needs an output BMP path")?
                        .into(),
                )
            }
            Some("--select") => {
                opts.select = Some(args.next().ok_or("--select needs a game path")?.into())
            }
            Some("--status") => {
                opts.status = args
                    .next()
                    .ok_or("--status needs text")?
                    .to_string_lossy()
                    .into()
            }
            Some("-V" | "--version") => {
                let base = env!("CARGO_PKG_VERSION");
                match option_env!("CATTREE_ALPHA").filter(|n| !n.is_empty()) {
                    Some(n) => println!("CatTree {base}a{n}"),
                    None => println!("CatTree {base}"),
                }
                return Ok(());
            }
            Some("-h" | "--help") => {
                println!(
                    "Usage: cattree [--demo] [--fullscreen] [--offload-menu | --keep-menu]\n       cattree --demo --frame preview.bmp\n       cattree --show-launch-args GAME"
                );
                return Ok(());
            }
            _ => return Err(format!("Unknown argument: {}", arg.to_string_lossy()).into()),
        }
    }
    let cfg = if opts.demo {
        Config::default()
    } else {
        config::read_config()?
    };
    if let Some(path) = inspect {
        let game = library::inspect(&path)?;
        let (cmd, imported) = library::preview_command(&cfg, &game)?;
        let args = cmd
            .get_args()
            .map(|x| x.to_string_lossy())
            .collect::<Vec<_>>();
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "kyty_settings":imported,
                "program":cmd.get_program().to_string_lossy(),
                "arguments":args,
            }))?
        );
        return Ok(());
    }
    let standalone_gamescope =
        env::var_os("CATTREE_STANDALONE_GAMESCOPE").as_deref() == Some(std::ffi::OsStr::new("1"));
    let offload = opts
        .offload
        .or(cfg.offload_menu)
        .unwrap_or(standalone_gamescope);
    if !opts.child && opts.frame.is_none() && !offload {
        ui::run(
            &cfg,
            opts.demo,
            opts.select.as_deref(),
            &opts.status,
            None,
            opts.fullscreen,
            Some(game_session::Resident::new(standalone_gamescope)),
        )?;
        return Ok(());
    }
    if opts.child || opts.frame.is_some() {
        let selected = ui::run(
            &cfg,
            opts.demo,
            opts.select.as_deref(),
            &opts.status,
            opts.frame.as_deref(),
            opts.fullscreen,
            None,
        )?;
        if let Some(launch) = selected {
            let mut out = io::stdout().lock();
            serde_json::to_writer(&mut out, &launch)?;
            out.flush()?;
        }
        return Ok(());
    }
    supervise(&cfg, opts, env::current_exe()?.as_path())
}
fn launch_game(cfg: &Config, launch: &Launch) -> String {
    game_session::summary(library::command(cfg, launch).and_then(library::PreparedLaunch::run))
}
fn supervise(cfg: &Config, mut opts: Opts, executable: &Path) -> Result<()> {
    loop {
        let mut c = Command::new(executable);
        c.arg("--ui-worker")
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        if opts.demo {
            c.arg("--demo");
        }
        if opts.fullscreen {
            c.arg("--fullscreen");
        }
        if let Some(p) = &opts.select {
            c.arg("--select").arg(p);
        }
        if !opts.status.is_empty() {
            c.arg("--status").arg(&opts.status);
        }
        let child = c.output()?;
        if !child.status.success() {
            return Err(format!("homescreen process exited with {}", child.status).into());
        }
        if child.stdout.is_empty() {
            return Ok(());
        }
        let launch: Launch = serde_json::from_slice(&child.stdout)?;
        // output() reaps the UI process before the runner starts. No SDL window,
        // texture cache, event pump or controller handles survive this boundary.
        opts.status = launch_game(cfg, &launch);
        if !opts.status.is_empty() {
            eprintln!("{}", opts.status);
        }
        opts.select = Some(launch.path);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};
    #[test]
    fn ui_is_reaped_before_launch_and_restored_after_failure() {
        let dir = env::temp_dir().join(format!("kyty-home-handoff-{}", std::process::id()));
        let game = dir.join("Test Game");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join("eboot.bin"), []).unwrap();
        let worker = dir.join("worker");
        let runner = dir.join("runner");
        let pid = dir.join("worker.pid");
        let passed = dir.join("passed");
        let response = serde_json::to_string(&Launch {
            id: "TEST".into(),
            path: game.clone(),
            once: None,
        })
        .unwrap();
        fs::write(
            &worker,
            format!(
                r#"#!/bin/sh
set -eu
if [ "$#" = 1 ]; then
  echo "$$" > '{}'
  printf '%s' '{}'
else
  [ "$2" = --select ] && [ "$3" = '{}' ] && [ "$4" = --status ]
  case "$5" in *"exit status: 7"*) ;; *) exit 2;; esac
  [ -f '{}' ]
fi
"#,
                pid.display(),
                response,
                game.display(),
                passed.display()
            ),
        )
        .unwrap();
        fs::write(
            &runner,
            format!(
                r#"#!/bin/sh
set -eu
if kill -0 "$(cat '{}')" 2>/dev/null; then exit 4; fi
[ "$1" = '{}' ] && [ "$2" = --launcher ] && [ "$3" = -- ] && [ "$4" = --game ]
touch '{}'
exit 7
"#,
                pid.display(),
                game.display(),
                passed.display()
            ),
        )
        .unwrap();
        for f in [&worker, &runner] {
            fs::set_permissions(f, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let cfg = Config {
            runner,
            import_kyty_settings: false,
            ..Config::default()
        };
        let result = supervise(&cfg, Opts::default(), &worker);
        fs::remove_dir_all(dir).unwrap();
        result.unwrap();
    }
}
