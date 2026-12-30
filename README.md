<p align="center">
  <img src="docs/readme/icon.webp" width="112" alt="">
</p>

<h1 align="center">KasaDesk</h1>

<p align="center">View and control another device's screen over KasaNet.</p>

<p align="center">
  <a href="https://github.com/2rami/kasadesk/releases/latest"><img src="https://img.shields.io/github/v/release/2rami/kasadesk?style=flat-square&label=release&color=19B7F2&labelColor=141414" alt="release"></a>
  <img src="https://img.shields.io/badge/macOS%20%C2%B7%20Windows-DCF26A?style=flat-square&labelColor=141414" alt="macOS · Windows">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/2rami/kasadesk?style=flat-square&color=FBFAF6&labelColor=141414" alt="MIT license"></a>
</p>

<p align="center">
  <a href="https://kasa.page">Website</a> ·
  <a href="https://kasa.page/#launcher">Download</a> ·
  <a href="README.ko.md">한국어</a>
</p>

KasaDesk shows the screens of your other computers and lets you work on them from where you sit. Computers signed in to the same KASA Account sit on desks in a 3D room, each showing its live screen, and you click one to open it. It is a standalone viewer for KasaTerm's screen sharing, so the picture stays up while KasaTerm restarts.

The interface is in Korean.

## Install

The easiest way is [KasaLauncher](https://kasa.page/#launcher). It installs KasaDesk and keeps it updated.

To install by hand, download from [Releases](https://github.com/2rami/kasadesk/releases/latest):

| Platform | File |
|---|---|
| macOS (Apple Silicon) | `KasaDesk-<version>-macos-arm64.dmg`, then drag KasaDesk to Applications |
| Windows (x64) | `KasaDesk-<version>-windows-x86_64.msi` |

Sign in with your KASA Account to list the computers on that account. A computer you want to reach needs KasaTerm running and signed in to the same account. Computers that are off or disconnected stay in the list as offline. Before you sign in, KasaDesk uses the machine list of KasaTerm on this computer.

KasaDesk also updates itself. On macOS, Sparkle checks every hour and swaps in the new version when you quit, and **업데이트 확인…** (Check for Updates) in the app menu installs it right away. On Windows, KasaDesk checks every hour, verifies the signature of the new MSI and shows a chip on the picker screen. Click the chip or quit the app to install it.

## The room

The picker is a room overlooking a riverside city. Laptops and desktops sit on a birch desk, and each Mac mini gets its own desk with a Studio Display. Every connected computer in view shows its live screen. KasaDesk asks for 15, 24 or 30 fps by distance, lowers the rate when many screens are visible and pauses screens that are out of view. The computer running KasaDesk shows up too, but clicking it does not open a remote view.

The window shows the current weather in Seoul from [Open-Meteo](https://open-meteo.com/), refreshed every 15 minutes, including rain, snow, fog and thunderstorms.

Move with `W` `A` `S` `D`, scroll to go forward and back, and hold the right mouse button to look around. `Home` returns to the starting view and `R` pauses the weather. Click a computer or press `Enter` to open its screen.

## Remote view

**조작 중** (Controlling) switches between control and view only. When the video has black bars above and below, pushing the pointer up pins it to the top row of the remote screen so you can open the menu bar or Dock, and pushing it down pins it to the bottom row. **입력 표시** (Input display) shows clicks, drags, scrolls and shortcuts as you send them.

KasaTerm on the other computer gives KasaDesk a screen-only key. It shows and controls the screen but cannot open port forwarding.

KasaDesk connects the two computers directly whenever it can. When it can't, it goes through a public relay far away: 1280×800 at up to 8 fps, without sound or room previews. The stream stays end-to-end encrypted. KasaDesk returns to full quality once a direct connection comes up, and if the computer can't be reached at all, the window says so.

## Power

Click the power button on a tower or the **전원** (Power) chip to wake a computer. Set the wake method per computer in `wake.json` inside the state folder, `~/Library/Application Support/kasaterm/desk` on macOS or `%LOCALAPPDATA%/kasaterm/desk` on Windows. Keys are account device IDs or KasaNet node IDs.

```json
{
  "desktop-id": { "mac": "02:11:22:33:44:55", "broadcast": "192.168.1.255" },
  "another-desktop-id": { "program": "/absolute/path/to/wake-pc", "args": ["on"] }
}
```

Wake-on-LAN works from the same LAN and needs WoL turned on in the PC's firmware and wired network adapter. From outside, point `program` at your own wake tool.

## Device models

KasaDesk can draw your computers with the 3D models Apple and Dell publish on their product pages. With Python 3 and Blender 4.4 or later installed, run this from the repository root and open KasaDesk:

```sh
python3 scripts/prepare-models.py
```

The script downloads the files listed in [scripts/official-models.json](scripts/official-models.json), checks their SHA-256 and converts meshes and textures. Use `--blender` to give a Blender path. Models go to `~/Library/Application Support/KasaDesk/Models` on macOS and `%LOCALAPPDATA%/KasaDesk/Models` on Windows, or to `KASADESK_MODEL_DIR` when it is set.

Without a matching model, a computer still appears as a MacBook Pro, a Mac mini or a monitor, guessed from its name. To pick the model for a computer yourself, add `bindings.json` to the model folder. Keys are KasaNet or account device IDs, or names from the machine list.

```json
{
  "Work PC": { "display": "aw3821dw" },
  "Work MacBook": { "computer": "m4" }
}
```

## Mobile

[`mobile/`](mobile/README.md) holds KasaDesk Mobile, a Flutter app for iPhone, iPad and Android. It has the same room and device list, a remote view with direct touch and trackpad modes, and a Hangul keyboard. There is no store release, so build it from that folder.

## Build from source

Shared crates such as `kasa-castview`, `kasa-net` and `kasa-gridview` come from the KasaTerm submodule at a pinned commit.

```sh
git clone --recurse-submodules https://github.com/2rami/kasadesk
cd kasadesk
cargo run                          # development build
./scripts/bundle-mac.sh            # dist/KasaDesk.app, ad-hoc signed without a signing identity
pwsh scripts/windows/package.ps1   # dist/KasaDesk-<version>-windows-x86_64.msi
```

The viewer protocol is described in KasaTerm's [docs/screen-service-split.md](https://github.com/2rami/kasaterm/blob/main/docs/screen-service-split.md).

## License

[MIT](LICENSE). Sources for the riverside background and the window weather are listed in [assets/river-sunshower.md](assets/river-sunshower.md).

<p align="center"><sub>
  <a href="https://kasa.page">kasa.page</a> ·
  <a href="https://kasa.page/terms/">Terms</a> ·
  <a href="https://kasa.page/privacy/">Privacy</a> ·
  <a href="mailto:support@kasa.page">support@kasa.page</a>
</sub></p>
