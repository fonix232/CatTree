#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Drive a dynamically linked CatTree through SDL's dummy video backend.

Pass a built cattree binary. Requires a C compiler and SDL3 headers:
  python3 packaging/test-launch-headless.py target/debug/cattree
Set SDL3_INCLUDE_DIR to override the include directory (/usr/include).
"""
import json
import os
from pathlib import Path
import signal
import subprocess as S
import sys
import tempfile
import time

SHIM = r'''
#define _GNU_SOURCE
#include <SDL3/SDL.h>
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

static void record(const char *kind) {
    fprintf(stderr,"TEST %s %ld\n",kind,(long)getpid());
}
bool SDL_HideWindow(SDL_Window *window) {
    static bool (*next)(SDL_Window*);
    if (!next) next = dlsym(RTLD_NEXT, "SDL_HideWindow");
    bool ok = next(window);
    if (ok) record("hide");
    return ok;
}
bool SDL_ShowWindow(SDL_Window *window) {
    static bool (*next)(SDL_Window*);
    if (!next) next = dlsym(RTLD_NEXT, "SDL_ShowWindow");
    bool ok = next(window);
    if (ok) record("show");
    return ok;
}
bool SDL_WaitEventTimeout(SDL_Event *event, Sint32 timeout) {
    static bool (*next)(SDL_Event*, Sint32);
    static bool first = true;
    if (!next) next = dlsym(RTLD_NEXT, "SDL_WaitEventTimeout");
    if (first) { first = false; record("loop"); }
    const char *path = getenv("CATTREE_TEST_KEYS");
    FILE *f = path ? fopen(path,"r") : NULL;
    if (f) {
        char key = fgetc(f);
        fclose(f);
        unlink(path);
        *event = (SDL_Event){0};
        event->type = SDL_EVENT_KEY_DOWN;
        event->key.key = key == 'r' ? SDLK_RIGHT : key == 'l' ? SDLK_LEFT :
                         key == 'e' ? SDLK_ESCAPE : SDLK_RETURN;
        return true;
    }
    return next(event, timeout > 25 ? 25 : timeout);
}
'''


def test(executable, preload, tmp, spec):
    name, standalone, setting, switches, mode = spec
    d = tmp/name
    d.mkdir()
    games = d/"games"
    for title in ("Alpha", "Bravo"):
        game = games/title
        game.mkdir(parents=True)
        (game/"eboot.bin").touch()
    (d/"runtime").mkdir(mode=0o700)
    runner = d/"runner"
    runner.write_text(
        '#!/bin/sh\n'
        'set -eu\n'
        '[ "$2" = --launcher ] && [ "$3" = -- ] && [ "$4" = --game ] && [ "$5" = "$1" ] || exit 20\n'
        'printf "%s\\n" "$1" >> "$CATTREE_TEST_DIR/launches"\n'
        'while [ ! -f "$CATTREE_TEST_DIR/finish" ]; do sleep 0.03; done\n'
        'rm -f "$CATTREE_TEST_DIR/finish"\n'
        'exit 7\n'
    )
    runner.chmod(0o700)
    config = d/"config.json"
    config.write_text(json.dumps({
        "game_dirs": [str(games)], "runner": str(runner), "title_music": False,
        "import_kyty_settings": False, "offload_menu": setting,
    }))
    keypath, launchpath, logfile = (d/p for p in ("key", "launches", "log"))
    env = dict(os.environ, SDL_VIDEO_DRIVER="dummy", SDL_RENDER_DRIVER="software",
               CATTREE_CONFIG=str(config), XDG_CONFIG_HOME=str(d), XDG_DATA_HOME=str(d),
               XDG_RUNTIME_DIR=str(d/"runtime"), LD_PRELOAD=str(preload),
               CATTREE_TEST_DIR=str(d), CATTREE_TEST_KEYS=str(keypath))
    env.pop("CATTREE_STANDALONE_GAMESCOPE", None)
    if standalone:
        env["CATTREE_STANDALONE_GAMESCOPE"] = "1"
    with logfile.open("wb") as log:
        proc = S.Popen([executable, *switches], env=env, stdout=log, stderr=log,
                       start_new_session=True)
        try:
            def wait(condition, label):
                end = time.monotonic()+6
                while time.monotonic()<end:
                    observed = condition()
                    if observed:
                        return observed
                    if proc.poll() is not None:
                        break
                    time.sleep(.015)
                raise AssertionError((name, label, proc.poll(), logfile.read_text()))

            def events(kind):
                return [int(l.split()[-1]) for l in logfile.read_text().splitlines()
                        if l.startswith("TEST "+kind+" ")]

            def keys(*tokens):
                for token in tokens:
                    pending = keypath.with_suffix(".new")
                    pending.write_text(token)
                    pending.replace(keypath)
                    wait(lambda: not keypath.exists(), f"consume key {token}")

            def launches():
                return launchpath.read_text().splitlines() if launchpath.exists() else []

            before = wait(lambda: events("loop"), "initial UI")[0]
            assert (before == proc.pid) == (mode != "offload"), (before, proc.pid)
            keys("r", "p")
            wait(lambda: len(launches()) == 1, "first launch")
            assert launches() == [str(games/"Bravo")], launches()
            if mode == "desktop":
                assert not events("hide")
                keys("l", "p")
                time.sleep(.15)
                assert len(launches()) == 1, "duplicate launch slipped through"
            elif mode == "hidden":
                assert events("hide") == [before], logfile.read_text()
            else:
                try:
                    os.kill(before, 0)
                except ProcessLookupError:
                    pass
                else:
                    raise AssertionError("offloaded worker is still running")
            (d/"finish").touch()
            wait(lambda: "exit status: 7" in logfile.read_text(), "failure visible")
            if mode == "offload":
                new = wait(lambda: events("loop") if len(events("loop")) >= 2 else None,
                           "replacement UI")
                assert new[1] != before
            elif mode == "hidden":
                wait(lambda: before in events("show"), "resident menu restored")
            keys("p")
            wait(lambda: len(launches()) == 2, "second launch")
            expected = "Alpha" if mode == "desktop" else "Bravo"
            assert launches()[-1] == str(games/expected), launches()
            (d/"finish").touch()
            wait(lambda: logfile.read_text().count("exit status: 7") == 2, "second runner return")
            keys("e")
            assert proc.wait(timeout=6) == 0
        finally:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGTERM)
                proc.wait(timeout=6)
    print(f"PASS {name}")


if __name__ == "__main__":
    binary = str(Path(sys.argv[1]).resolve())
    with tempfile.TemporaryDirectory(prefix="cattree-headless-") as temp:
        tmp = Path(temp)
        source, shim = tmp/"input.c", tmp/"input.so"
        source.write_text(SHIM)
        include = os.environ.get("SDL3_INCLUDE_DIR", "/usr/include")
        S.run([os.environ.get("CC", "cc"), "-shared", "-fPIC", "-I", include,
               "-o", shim, source, "-ldl"], check=True)
        for case in (
            ("desktop-resident-auto", False, None, [], "desktop"),
            ("desktop-offload-cli", False, False, ["--offload-menu"], "offload"),
            ("gamescope-offload-auto", True, None, ["--fullscreen"], "offload"),
            ("gamescope-resident-config", True, False, ["--fullscreen"], "hidden"),
        ):
            test(binary, shim, tmp, case)
