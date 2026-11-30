# TODO

## Bugs

- **Settings shows the wrong version** (seen 2026-11-30): the local `DystoPad_1.5.0-dev_amd64.deb` says "Version 1.4.0 · What's new" in Settings. Likely cause: the app shows the version from `Cargo.toml` at build time (`VERSION` in `src/app.rs`), and that build was made while `Cargo.toml` still said 1.4.0; `cargo deb --deb-version 1.5.0~dev` only renamed the package. The 1.5.0 release is built from `Cargo.toml` 1.5.0, so check that its Settings says 1.5.0. If it does, the fix is for preview builds: raise the version in `Cargo.toml` before building one (or show a dev build as such), so the app and the package agree.

## Typing sound (put off on 2026-11-30)

An optional typing noise: a soft, creamy, quiet click. Planned settings: a switch (off by default) and a volume slider (`theme::slider` already exists, the scroll speed uses it). Each click varies a little; Enter and Backspace sound a bit deeper. The click is synthesized in code, so no sound file is needed.

What's left:

1. On the Linux machine, install the build dependencies of the audio library: `sudo apt install pkg-config libasound2-dev`.
2. Add `cpal = "0.18"` to `Cargo.toml` (on Linux it links ALSA, so CI's and the release workflow's `apt-get install` lines need `libasound2-dev` too, and the README's list of Debian packages).
3. Write `src/sound.rs`: one output stream, opened on the first click and paused when idle; the audio callback mixes queued clicks (a short low sine "thock" with a fast decay plus a little low-passed noise). Clicks come from `Event::Text` and Enter, Backspace, Delete and Tab presses at the start of `Window::ui`, before `editor::keys` takes some of them out.
4. Add `typing_sound` and `typing_volume` to `Settings`, the switch and slider to the Settings dialog (play a click when the volume changes), English and German strings, a changelog entry.
