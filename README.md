# TravelerScreenSaver

A screen saver for Windows inspired by the TV show *Travelers*, written in Rust.
It is a port of my earlier screen saver, CG.Traveler, which was written in C#
and based on an article about writing a screen saver (see
[Acknowledgements](#acknowledgements)).

<p align="center">
  <a href="https://github.com/CodeGator/TravelerScreenSaver/actions/workflows/check.yml?query=branch%3Amain"><img alt="Check status" src="https://img.shields.io/github/actions/workflow/status/CodeGator/TravelerScreenSaver/check.yml?branch=main&style=flat-square&label=check&labelColor=16222c&logo=github&logoColor=white"></a>
  <a href="https://github.com/CodeGator/TravelerScreenSaver/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/CodeGator/TravelerScreenSaver?style=flat-square&label=release&labelColor=16222c&color=fad21e"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-fad21e?style=flat-square&labelColor=16222c"></a>
  <br>
  <img alt="Runs on Windows x64" src="https://img.shields.io/badge/runs%20on-Windows%20x64-fad21e?style=flat-square&labelColor=16222c">
  <img alt="Written in Rust" src="https://img.shields.io/badge/written%20in-Rust-fad21e?style=flat-square&labelColor=16222c&logo=rust&logoColor=white">
</p>

<p align="center">
  <a href="https://github.com/CodeGator/TravelerScreenSaver/releases/latest"><img alt="Download TravelerScreenSaver for Windows" height="40" src="https://img.shields.io/badge/Download%20for%20Windows-16222c?style=for-the-badge"></a>
</p>

![A message from the future over the stream of symbols](docs/images/message.png)

![A message being translated, its letters flying in from the stream](docs/images/translating.png)

![A critical alert, red and framed](docs/images/critical.png)

## Install

Download the `.msi` from the
[latest release](https://github.com/CodeGator/TravelerScreenSaver/releases/latest) and run it,
then choose **TravelerScreenSaver** in Windows' screen saver settings. The
installer is not code-signed, so Windows may warn before running it.

## Build

```powershell
cargo build --release
Copy-Item target\release\TravelerScreenSaver.exe target\release\TravelerScreenSaver.scr
```

Copy `TravelerScreenSaver.scr` somewhere permanent, then right click it and choose
**Install**. Windows runs the file from where it is.

## Switches

| Switch | Does |
| --- | --- |
| `/s` | Run full screen on every monitor |
| `/p <handle>` | Draw in the preview box |
| `/c` or none | Show the settings |
| `/w` | Watch the hot corner |
| `/x` | Remove the Run key entry, for the uninstaller |

## Where things are

| Path | Holds |
| --- | --- |
| `src/stream.rs` | The layers of data: depth, speed and gaps |
| `src/backchannel.rs` | The return traffic and the opening handshake |
| `src/glitch.rs` | Startup interference and the collapse on exit |
| `src/about.rs` | The About window |
| `src/messages.rs` | Messages from the future: text, timing and translation |
| `src/editor.rs` | The Messages window |
| `src/hotspot.rs` | The hot corner watcher |
| `src/host.rs` | Whether the computer is on its battery |
| `src/dissolve.rs` | The opening tear across the desktop |
| `src/gpu.rs`, `src/shader.wgsl` | Drawing |
| `src/atlas.rs` | The symbols and their glow |
| `src/capture.rs` | The picture of the desktop used by the dissolve |
| `src/saver.rs` | Windows, timer and input |
| `src/solo.rs` | Keeps CodeGator screen savers from running on top of one another |
| `src/settings.rs` | The Settings dialog |
| `src/options.rs` | Settings stored in the registry |
| `fonts/`, `assets/` | The Travelers font and the About icon |

## Messages

Settings has a window for managing the messages; choose **Messages...**. The messages that
come with the screen saver are always sent, and yours are sent along with them. The built-in ones
are listed first and cannot be changed, so new ones still arrive with later versions.

### The inbox

While the screen saver runs, anything added to `inbox.txt`, beside your messages in
`%APPDATA%\CodeGator\TravelerScreenSaver`, is sent as soon as nothing else is on the screen. Each
line is written like one in your own list: `!` marks an alert and `!!` a critical one. A script can
use it to reach you, for example `echo !!BUILD FAILED >> inbox.txt`. Only lines added after the
screen saver starts are sent.

<p>
  <img alt="The Settings window" src="docs/images/settings.png" width="304" align="top">
  <img alt="The Messages window" src="docs/images/messages.png" width="560" align="top">
</p>

## Hot corner

Choose a corner in Settings and press OK. A small background process
(`/w`) then watches the mouse, and is added to your Run key so that it starts
when you sign in. Choosing "Off" removes it, and so does uninstalling, for the
person who uninstalls. Starting the screen saver this way
does not lock the computer.

Only one CodeGator screen saver runs at a time, so two hot corners on the same spot start just one.
If Windows then starts its own screen saver, the one from the hot corner makes way for it.

- **Cold Corner** is a second corner. While the mouse rests there, Windows does not start the
  screen saver, which is handy during a film or a presentation. It must differ from the hot corner.
- **Not while something is full screen** keeps the hot corner from starting the screen saver
  while a program is full screen, a presentation is on, or Windows is holding notifications back.

## Battery

With **Dim and slow down on battery**, the screen saver is dimmer and draws about half as often
while the computer is unplugged.

## Acknowledgements

- The symbols are the Travelers font by Mars Traveler, from
  [this thread on The RPF](https://www.therpf.com/forums/threads/travelers-font.299039/).
  Traveler Font Copyright (c) 2019 by Mars Traveler. All rights reserved.
- This screen saver is a port of CG.Traveler, my earlier screen saver in C#. CG.Traveler was
  based on Frank McCown's article on
  [writing a screen saver in .NET](https://sites.harding.edu/fmccown/screensaver/screensaver.html).

## License

MIT; see [LICENSE](LICENSE). The Traveler font is not covered by it.

Copyright (c) 2020-2026 CodeGator
