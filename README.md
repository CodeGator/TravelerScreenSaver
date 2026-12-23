# TravelerScreenSaver

A screen saver for Windows inspired by the TV show *Travelers*, written in Rust.

- Your desktop tears away into layers of symbols streaming from left to right,
  with a faint back channel running the other way.
- Now and then the future sends a message. Its letters are pulled from symbols
  in the stream, translated and set into place. Alerts are brighter, and the
  critical ones are red.
- Moving the mouse or pressing a key cuts the connection.
- It can also start when the mouse rests in a corner of the screen.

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

A message arrives 45 to 90 seconds after the screen saver starts, and then
every 2 to 5 minutes. Choose **Messages...** in Settings to add, edit and delete
them, or to restore the built-in ones.

Your list is kept in `%APPDATA%\CodeGator\TravelerScreenSaver\messages.txt`,
one message per line:

```
# A comment
An ordinary message, in the chosen color.
!An alert, brighter.
!!A critical alert, red and framed.
A first line|and a second.
Traveler {ID} is at {LAT} N, {LON} W, {ELEVATION} meters up.
```

The words in braces become new random numbers each time.

## Hot corner

Choose a corner in Settings and press OK. A small background process
(`/w`) then watches the mouse, and is added to your Run key so that it starts
when you sign in. Choosing "Off" removes it. Starting the screen saver this way
does not lock the computer.

## Acknowledgements

- The symbols are the Travelers font by Mars Traveler, from
  [this thread on The RPF](https://www.therpf.com/forums/threads/travelers-font.299039/).
  Traveler Font Copyright (c) 2019 by Mars Traveler. All rights reserved.
- The original C# version of this screen saver started from Frank McCown's
  article on
  [writing a screen saver in .NET](https://sites.harding.edu/fmccown/screensaver/screensaver.html).

## License

MIT; see [LICENSE](LICENSE). The Traveler font is not covered by it.
