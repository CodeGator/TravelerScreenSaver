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
| `src/dissolve.rs` | The opening tear across the desktop |
| `src/gpu.rs`, `src/shader.wgsl` | Drawing |
| `src/atlas.rs` | The symbols and their glow |
| `src/capture.rs` | The picture of the desktop used by the dissolve |
| `src/saver.rs` | Windows, timer and input |
| `src/settings.rs` | Settings and About dialogs |
| `src/options.rs` | Settings stored in the registry |
| `fonts/`, `assets/` | The Travelers font and button icons |
| `screenshots/` | Reference pictures |
| `csharp/` | The original C# version, no longer developed |
