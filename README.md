<p align="center"><img src="crates/app/assets/brand/arke.svg" width="96" alt="Arke logo"></p>

<h1 align="center">Arke Morfy</h1>

<p align="center"><b>English</b> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a> · <a href="README.ja.md">日本語</a> · <a href="README.de.md">Deutsch</a> · <a href="README.es.md">Español</a> · <a href="README.pt-BR.md">Português (Brasil)</a> · <a href="README.ru.md">Русский</a> · <a href="README.fr.md">Français</a> · <a href="README.ko.md">한국어</a></p>

<p align="center"><a href="https://github.com/Koimsurai/Arke">Arke</a> laid out like Windows' File Explorer. Fast, written in Rust, a single exe.</p>

> [!NOTE]
> This is a **modified version** of [Arke](https://github.com/Koimsurai/Arke) by Koimsurai, changed in
> December 2026 and maintained by MorfyLabs. It is not the original project and its author does not
> support it. Same license: [AGPL-3.0](LICENSE).

**🇧🇷 [Leia em português](README.pt-BR.md)**

## Download

[**arke.exe** (Windows x64, portable)](https://github.com/MorfyLabs/arke-morfy/releases/latest)

Download it only from [this repository](https://github.com/MorfyLabs/arke-morfy/releases); it has no website. The app updates itself
from the releases published here and installs only files signed with this project's update key.

## What changed from Arke

- The window is laid out like File Explorer: tabs in the title bar, address row, command bar (New,
  cut, copy, paste, rename, share, delete, Sort, View, Details) and status bar.
- File Explorer's navigation pane, with nothing listed twice: Home, Gallery, OneDrive, pinned folders,
  This PC and Network.
- Windows' colors, sizes, icons and folder names.
- Comma as the decimal separator when the app is in Portuguese.
- Updates come from this repository.

With the tabs in the sidebar, Arke's own layout stays.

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

Almost all of the program is [Arke](https://github.com/Koimsurai/Arke), Copyright © 2026 Koimsurai
([NOTICE](NOTICE)). Distributed under the [AGPL-3.0](LICENSE). Third-party notices are in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and
[THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).