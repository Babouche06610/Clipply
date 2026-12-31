<p align="center"><img src="docs/logo.png" width="96" alt=""></p>
<h1 align="center">Clipply</h1>
<p align="center">Everything you copied, on cards.</p>

![Clipply](docs/screenshot.png)

<sub>The names in this picture are examples.</sub>

Clipply keeps what you copy, text and pictures, in a rotary card file. Turn it, find the card, copy it again.

Free, no ads, no account. Windows 10 and 11, 64-bit. One `.exe`, nothing to install.

**[Download Clipply](https://github.com/Babouche06610/Clipply/releases/latest/download/Clipply.exe)** · [Support BOX² Studio](https://buymeacoffee.com/box2studio)

## Why use it

- Ctrl+Shift+V opens it from anywhere.
- Pin the cards you use all the time, search the others.
- It respects the signal password managers send to say "do not keep this".

## How to use it

1. Copy with Ctrl+C as usual.
2. Scroll or use the arrows to turn the file, Enter to copy a card.
3. The options set how many cards are kept, and can pause it.

## Good to know

- The cards are stored on your PC without encryption. Anyone who can open your account can read them.
- Closing the window hides it. "Quit" is in the options.
- The program is not signed yet, so Windows may say "Unknown publisher" the first time.

## Where it comes from

Clipboard managers such as Ditto, and the card file that sat on every desk.

Clipply is part of a suite of Windows apps by **BOX² Studio**. The aim is the same for all of them: take a tool everybody needs, make it simple, and give it a place you like to be in.

## How it is written

Clipply is a native program in [Rust](https://www.rust-lang.org), with no web browser inside. The scene is real 3D, drawn by a small renderer of our own (`crates/gfx`: soft shadows, reflections, ambient occlusion, depth of field) in OpenGL 3.3. The interface on top uses [egui](https://github.com/emilk/egui).

```
apps/clipply/src/
  clip.rs   reads and writes the Windows clipboard
  store.rs  keeps the cards
  main.rs   the card file
crates/gfx      the 3D renderer, the buttons, the window
crates/sys      small Windows helpers: Recycle Bin, drives, settings
crates/suite    updates, shared by all the apps
```

Main libraries: `windows` (Windows API), `arboard` (clipboard), `global-hotkey` (shortcuts that work everywhere), `image` (pictures), `serde` (settings), `serde_json` (settings).

BOX² Studio designed and directed the app. The code was written with the help of Claude, an AI by Anthropic.

## Build it

Install [Rust](https://rustup.rs), then, in this folder:

```
cargo build --release
```

The program is `target/release/Clipply.exe`. `cargo test --release` runs the tests. On GitHub, the "Build" action does both, and the program on the releases page is the one it built from this code.

## Privacy

Clipply works on your PC. Once a day it asks the studio's server whether a newer version exists, and sends two things: `clipply` and its version number. The server adds one to a counter by day, version and country, and keeps no IP address and no identifier. You can turn this off in the `…` menu at the top of the window.

An update is never installed without your click, and only if its size and SHA-256 match what the server announced.

## Licence

[MIT](LICENSE). The fonts in `fonts/` keep their own licence (SIL Open Font License, see `fonts/licenses`).

**The BOX² Studio team:** Babouche (founder, lead developer) · killian.maro (co-lead developer) · slimecarlate (CMO) · SirMacFrog (designer) · lilayo (administrator)

Made by Babouche, [BOX² Studio](https://buymeacoffee.com/box2studio).
