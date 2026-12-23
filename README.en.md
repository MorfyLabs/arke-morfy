<p align="center"><img src="crates/app/assets/brand/arke.svg" width="96" alt="Arke logo"></p>

<h1 align="center">Arke Morfy</h1>

<p align="center"><b>English</b> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a> · <a href="README.ja.md">日本語</a> · <a href="README.de.md">Deutsch</a> · <a href="README.es.md">Español</a> · <a href="README.pt-BR.md">Português (Brasil)</a> · <a href="README.ru.md">Русский</a> · <a href="README.fr.md">Français</a> · <a href="README.ko.md">한국어</a></p>

<p align="center"><a href="https://github.com/Koimsurai/Arke">Arke</a> laid out like Windows' File Explorer, with an optional taskbar of its own. Written in Rust, a single exe.</p>

> [!NOTE]
> This is a **modified version** of [Arke](https://github.com/Koimsurai/Arke) by Koimsurai, changed in
> December 2026 and maintained by MorfyLabs. It is not the original project and its author does not
> support it. Same license: [AGPL-3.0](LICENSE).

**🇧🇷 [Leia em português](README.pt-BR.md)**

## Download

[**arke.exe** (Windows x64, no installer)](https://github.com/MorfyLabs/arke-morfy/releases/latest)

Download it only from [this repository](https://github.com/MorfyLabs/arke-morfy/releases); it has no
website. The app updates itself from the releases published here and installs only files signed with
this project's update key.

> [!IMPORTANT]
> The latest release, **0.15.1**, has the File Explorer look. The **Morfy Bar** and the portable-copy
> integration described below are in the source code and are not in a release yet: to use them,
> [build from source](#building).

## Arke and Arke Morfy

| | Arke | Arke Morfy |
|---|---|---|
| Window | Its own layout | File Explorer's layout (Arke's own stays with tabs in the sidebar) |
| Colors and icons | Arke's themes | Windows' |
| Taskbar | None | The optional Morfy Bar |
| Portable copy | Never changes Windows | Can stand in for File Explorer if you ask it to |
| Updates | Arke's releases | This repository, with its own signing key |

Everything else is Arke: tabs and panes, search, previews, archives and the rest. See
[docs/features.md](docs/features.md).

## The File Explorer look

- Tabs in the title bar, address row, command bar (New, cut, copy, paste, rename, share, delete,
  Sort, View, Details) and status bar.
- File Explorer's navigation pane, with nothing listed twice: Home, Gallery, OneDrive, pinned
  folders, This PC and Network.
- Windows' colors, sizes, icons and folder names.
- Comma as the decimal separator when the app is in Portuguese.

## The Morfy Bar

A taskbar written in Rust that takes the Windows taskbar's place. **It is off by default.** Turn it on
in **See more > Morfy bar** or in **Settings > General**; it can also open when Windows starts. The
Windows taskbar is only hidden, and comes back when the bar closes.

- **Start:** pinned and recent items, Shut down, and its own search for programs and for the files in
  your folders, with no web results.
- **Programs:** the Windows taskbar's pins, pin and unpin, drag to reorder, window thumbnails on
  hover, a right-click menu to switch or close windows, notification counts, and holding a dragged
  file over an icon brings its window up.
- **Downloads:** the newest downloads one click away.
- **Quick settings:** Wi-Fi, Bluetooth, airplane mode, night light, energy saver, mobile hotspot,
  nearby sharing, cast, project, accessibility, live captions, brightness, volume, sound output and
  battery.
- **Notifications and calendar.**
- **By the clock:** the icons programs put there, the volume on the mouse wheel over the bar, and
  "show the desktop" at the far right.

The search, the Downloads pile and the volume wheel are the newest parts: they build and pass the
tests, but have not been tried on screen yet.

**What it costs:** `explorer.exe` keeps running underneath, so the bar is an addition. On one 12-core
PC, idle, it used about 47 MB of memory and under 1% of one core.

## Instead of File Explorer

In **Settings > Integration**, turn on **Open folders in Arke** (folders opened by other programs and
"Show in folder" go to Arke), and if you like, **Win+E** too. Arke has to be running for this, so
turn on starting with Windows as well.

A copy in [portable mode](docs/system-changes.md) (a `data` folder or a `portable` file next to
`arke.exe`) changes nothing in Windows. To let it open folders, create an empty file named
`integrar` in the same folder, restart Arke and turn the settings on.

What still uses File Explorer: the Open and Save dialogs of other programs, programs run as
administrator, places Arke cannot show (Control Panel, Network, phones), and the `explorer.exe`
process that draws the desktop. Files still open in their default apps.

## Building

You need Rust (version in [rust-toolchain.toml](rust-toolchain.toml)) and the Visual Studio Build
Tools.

```powershell
$env:ARKE_RELEASES_REPO = "MorfyLabs/arke-morfy"
cargo build --release --bin arke
```

Tests: `cargo nextest run --workspace`. The original project's development notes are in
[CONTRIBUTING.md](CONTRIBUTING.md).

## Credits and license

Most of the program is [Arke](https://github.com/Koimsurai/Arke), Copyright © 2026 Koimsurai
([NOTICE](NOTICE)). Distributed under the [AGPL-3.0](LICENSE). Third-party notices are in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and
[THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
