# hertx

A free beat-making studio for Windows, Linux and macOS, in the spirit of FL Studio's channel rack: put sounds on a rack, click steps to make a pattern, chain patterns into a song, mix, and export a WAV. It is a single native binary written in Rust with [egui](https://github.com/emilk/egui), with no account, no telemetry and no network access.

![hertx playing the starter beat](docs/screenshot.png)

This first version does the essentials for making a beat. A piano roll, built-in synthesisers, effects and plugin hosting (CLAP) will come later.

## Download

One file per system, from the [latest release](https://github.com/org-helix/hertx/releases/latest):

| System | File | How to install |
|---|---|---|
| Windows 10 and 11 (x64) | [`hertx-windows-setup.exe`](https://github.com/org-helix/hertx/releases/latest/download/hertx-windows-setup.exe) | Run it. hertx installs for your account only, without administrator rights, and adds a Start menu entry. `.hertx` files then open in hertx. Uninstall it from Settings → Apps. |
| macOS 11 or later (Apple Silicon and Intel) | [`hertx-macos.dmg`](https://github.com/org-helix/hertx/releases/latest/download/hertx-macos.dmg) | Open it and drag hertx to Applications. |
| Linux (x86-64) | [`hertx-linux.AppImage`](https://github.com/org-helix/hertx/releases/latest/download/hertx-linux.AppImage) | Make it executable (`chmod +x hertx-linux.AppImage`, or Properties → Allow executing as program), then run it. |

The downloads are not code-signed yet:
- Windows: SmartScreen may show "Windows protected your PC". Choose **More info → Run anyway**.
- macOS: the first time, macOS refuses to open the app. Go to **System Settings → Privacy & Security** and choose **Open Anyway** (or run `xattr -dr com.apple.quarantine /Applications/hertx.app`).

## Features

- **Helix kit**: kick, clap, snare, closed and open hats, rim, tom and an 808, synthesised by hertx itself (no third-party samples, nothing to license). A new project starts with the kit on the rack and a first beat.
- **Channel rack**: one row per sound, with a mute light, its name (click to hear it), volume, pan and pitch knobs, and the mixer track it plays on. Right-click a name to rename, change the sample, move, duplicate or delete the channel. Drop a sample on a name to replace its sound, or below the rack to add a channel.
- **Step sequencer**: 16, 32 or 64 steps per pattern. Click to toggle a step, drag to paint across steps and rows, right-click (or right-drag) to erase. `Ctrl` + mouse wheel on a lit step sets its velocity (shown by its height). The playing step is outlined.
- **Patterns and song**: as many patterns as you like (tabs above the rack: click to edit, double-click to rename, right-click for duplicate, clear, delete). The song is a chain of patterns below the rack; **Pattern** mode loops the selected pattern, **Song** mode plays the chain and loops.
- **Transport**: play / stop (`Space`), tempo from 40 to 300 BPM, swing, master volume, position (bar.beat.step).
- **Mixer**: a master and 8 insert tracks, each with a level meter, a fader (double-click: 0 dB), pan, mute and solo. Each new channel gets its own track.
- **Browser**: the Helix kit and your own sample folders (WAV, AIFF, FLAC, MP3, Ogg Vorbis). Click to listen, double-click or drag to the rack to use. Files and folders can also be dropped on the window.
- **Projects**: `.hertx` files (JSON). Samples in the project's folder are stored with relative paths, so the folder can be moved or shared as a whole. Unsaved changes are marked in the title bar and asked about before closing.
- **Undo / redo** for every edit (a knob drag is a single step).
- **WAV export** (`Ctrl+E`): the song in Song mode, the selected pattern otherwise, plus up to four seconds for the last notes to ring out. Samples still playing after that are cut off. Exports are 16-bit, 24-bit or 32-bit float at 44.1 kHz.
- **Themes and languages**: dark (default) or light, French (default) or English, under **View**. Both are remembered.

## Shortcuts

| Shortcut | Action |
|---|---|
| `Space` | Play / stop |
| `Ctrl+Z`, `Ctrl+Y` (`Ctrl+Shift+Z`) | Undo, redo |
| `Ctrl+N`, `Ctrl+O` | New project, open |
| `Ctrl+S`, `Ctrl+Shift+S` | Save, save as |
| `Ctrl+E` | Export as WAV |
| Click / drag on steps | Turn steps on |
| Right-click / right-drag on steps | Erase steps |
| `Ctrl` + wheel on a step | Step velocity |
| Drag a knob or fader (`Shift`: fine) | Change the value |
| Double-click a knob or fader | Reset it |

## How it works

- **Audio engine** ([src/audio/engine.rs](src/audio/engine.rs)): pure DSP with no I/O. The same code plays through the sound card ([src/audio/device.rs](src/audio/device.rs), with [cpal](https://github.com/RustAudio/cpal)), renders the WAV export ([src/render.rs](src/render.rs)) and runs in the tests.
- **Timing** ([src/audio/sequencer.rs](src/audio/sequencer.rs)): steps fire on the exact sample they fall on. Step times are computed from an anchor rather than summed, so rounding never drifts; a tempo change moves the anchor.
- **Real time**: the audio thread never allocates, locks or does I/O. The interface sends the whole playback state through a lock-free queue ([rtrb](https://github.com/mgeier/rtrb)) after each edit, and gets the replaced state back to free it on its own thread. Samples stay cached on the interface side for the session, so the audio thread never holds the last reference to one.
- **Instruments** ([src/audio/instrument.rs](src/audio/instrument.rs)): a channel plays through the `Instrument` trait. The built-in sampler is the only one for now (cubic interpolation, so any sample rate and pitch play directly); a hosted plugin will be another implementation.
- **Decoding** with [symphonia](https://github.com/pdeljanov/Symphonia), WAV writing with [hound](https://github.com/ruuda/hound).

## Development

```sh
cargo run              # debug build (dependencies optimised)
cargo test             # engine timing, mixer, song mode, export, files, undo, theme contrast
cargo build --release  # target/release/hertx
```

On Linux, building needs the ALSA headers (`libasound2-dev` on Debian and Ubuntu) besides the usual egui libraries.

The icons (`assets/icon/hertx.png`, `.ico`, `.icns`) and the Windows installer images (`packaging/windows/wizard-*.bmp`) are generated from `assets/icon/hertx.svg`:

```sh
cargo run --manifest-path tools/make-icons/Cargo.toml
```

**Releases**: push a tag `v*` (matching the version in `Cargo.toml`). The Release workflow builds `hertx-windows-setup.exe` (Inno Setup, no administrator rights), `hertx-macos.dmg` (universal, ad hoc signed) and `hertx-linux.AppImage`, then publishes them with [.github/release-notes.md](.github/release-notes.md).

## Design

hertx uses the Helix palette on the Dusk structure: terracotta `#B24E30` as the only action accent, Pale Amber `#FAF6ED`, ink `#322921`; Bricolage Grotesque for titles and Geist for text; 4 px grid, radii 8/12/16, no shadows. Colours and widgets are in [src/theme.rs](src/theme.rs), with tests that check text contrast (WCAG AA) and the contrast of steps, playhead and meters (3:1). The fonts are under the SIL Open Font License ([assets/fonts](assets/fonts)).

## Licence

GPL-3.0-only, see [LICENSE](LICENSE). Contributions welcome: see the Helix [contributing guide](https://github.com/org-helix/.github/blob/main/CONTRIBUTING.md) and [security policy](https://github.com/org-helix/.github/blob/main/SECURITY.md).
