# Desktop switching: research, not enabled by default

## First prototype: nested Plasma, no logout

Keep CatTree's existing standalone Gamescope login session as the baseline.
Offer a separate, optional desktop mode that starts Plasma lazily inside
Gamescope. Keep CatTree's session supervisor alive; start Kyty beside Plasma
under the outer Gamescope rather than inside KWin. Switch back to the same
Plasma processes when the game exits. This preserves work, not necessarily
RAM or VRAM; don't add freezing or claim resource savings before measuring.
It also doesn't preserve a GNOME session already running elsewhere.

[Valve's nested desktop release notes](https://store.steampowered.com/news/app/1675200/view/4676514574283544994)
show the precedent; [KWin's nested options](https://github.com/KDE/kwin/blob/master/src/main_wayland.cpp)
provide a starting point. Keep this opt-in while testing focus, device and
audio handoff, session isolation, lock handling, and portals. [SteamOS issue
#1820](https://github.com/ValveSoftware/SteamOS/issues/1820) reports a nested
desktop sizing problem; don't assume Deck defaults work at 3440×1440.

Acceptance on BC‑250: leave unsaved text in an editor, switch to CatTree,
launch known-good GTA using the effective saved Kyty arguments, exit, and
return to the same editor process and buffer. Confirm 3440×1440 output,
exclusive game focus, and DualSense input on both ends. Repeat with early
game exit and with desktop exit; neither should kill the standalone session
unexpectedly. Measure idle RAM and compare frametimes separately.

## Alternatives

- **CatTree in Gamescope inside an existing desktop:** Keeps open apps
  without logout, but leaves the desktop as the outer display owner.
  [Gamescope modes](https://github.com/ValveSoftware/gamescope/blob/master/README.md)
- **Display-manager handoff:** A fresh desktop session can omit a manual
  sign-in; it does not preserve apps. Defer this rather than changing
  autologin or restarting the display manager. CachyOS reports a [handoff
  regression](https://github.com/CachyOS/CachyOS-Handheld/issues/149); GDM's
  [documented autologin](https://help.gnome.org/system-admin-guide/login-automatic.html)
  is a persistent setting.
- **Second login session:** [logind activation](https://www.freedesktop.org/software/systemd/man/latest/org.freedesktop.login1.html)
  can foreground an existing session; it doesn't create one and both
  stacks remain loaded.
