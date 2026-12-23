# TravelerScreenSaver

A screen saver for Windows inspired by the TV show *Travelers*, written in Rust.
It is a port of my earlier screen saver, CG.Traveler, which was written in C#
and based on an article about writing a screen saver (see
[Acknowledgements](#acknowledgements)).

![A message from the future over the stream of symbols](docs/images/message.png)

![A message being translated, its letters flying in from the stream](docs/images/translating.png)

![A critical alert, red and framed](docs/images/critical.png)

## Install

Download the `.msi` from the
[latest release](https://github.com/CodeGator/TravelerScreenSaver/releases/latest) and run it,
then choose **TravelerScreenSaver** in Windows' screen saver settings. The
installer is not code-signed, so Windows may warn before running it.

Upgrading from 0.2.0, when it was called CG_Traveler: choose it again in
Windows, then open its settings once. That brings your settings, messages and
hot corner across.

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
| `src/dissolve.rs` | The opening tear across the desktop |
| `src/gpu.rs`, `src/shader.wgsl` | Drawing |
| `src/atlas.rs` | The symbols and their glow |
| `src/capture.rs` | The picture of the desktop used by the dissolve |
| `src/saver.rs` | Windows, timer and input |
| `src/settings.rs` | The Settings dialog |
| `src/options.rs` | Settings stored in the registry |
| `src/upgrade.rs` | Carrying settings over from 0.2.0 |
| `fonts/`, `assets/` | The Travelers font and the About icon |

## Messages

Settings has a window for managing the messages; choose **Messages...**. The messages that
come with the screen saver are always sent, and yours are sent along with them. The built-in ones
are listed first and cannot be changed, so new ones still arrive with later versions.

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

## Acknowledgements

- The symbols are the Travelers font by Mars Traveler, from
  [this thread on The RPF](https://www.therpf.com/forums/threads/travelers-font.299039/).
  Traveler Font Copyright (c) 2019 by Mars Traveler. All rights reserved.
- This screen saver is a port of CG.Traveler, my earlier screen saver in C#. CG.Traveler was
  based on Frank McCown's article on
  [writing a screen saver in .NET](https://sites.harding.edu/fmccown/screensaver/screensaver.html).

## License

MIT; see [LICENSE](LICENSE). The Traveler font is not covered by it.
