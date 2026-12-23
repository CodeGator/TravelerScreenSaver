# CG_Traveler

A screen saver for Windows inspired by the TV show *Travelers*, written in Rust.

## Build

```powershell
cargo build --release
Copy-Item target\release\cg_traveler.exe target\release\CG_Traveler.scr
```

Copy `CG_Traveler.scr` somewhere permanent, then right click it and choose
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
| `src/messages.rs` | Messages from the future: text, timing and translation |
| `src/hotspot.rs` | The hot corner watcher |
| `src/dissolve.rs` | The opening tear across the desktop |
| `src/gpu.rs`, `src/shader.wgsl` | Drawing |
| `src/atlas.rs` | The symbols and their glow |
| `src/capture.rs` | The picture of the desktop used by the dissolve |
| `src/saver.rs` | Windows, timer and input |
| `src/settings.rs` | Settings and About dialogs |
| `src/options.rs` | Settings stored in the registry |
| `fonts/` | The Travelers font |
| `screenshots/` | Reference pictures |
| `csharp/` | The original C# version, no longer developed |

## Messages

A message arrives 45 to 90 seconds after the screen saver starts, and then
every 2 to 5 minutes. To add your own, put one per line in
`%APPDATA%\CodeGator\CG_Traveler\messages.txt`:

```
# A comment
An ordinary message, in the chosen color.
!An alert, brighter.
!!A critical alert, red and framed.
A first line|and a second.
```

## Hot corner

Choose a corner in Settings and press OK. A small background process
(`/w`) then watches the mouse, and is added to your Run key so that it starts
when you sign in. Choosing "Off" removes it. Starting the screen saver this way
does not lock the computer.
