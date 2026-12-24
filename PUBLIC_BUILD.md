# AQUILA public build

AQUILA is a free, open-source digital audio workstation written in Rust. It
brings together ML Studio by Michael Lane and Lemon Studio by ItsAlphaNeon
and contributors. This repository is the AQUILA source tree, not an official
ML Studio or Lemon Studio release. See [README.md](README.md), [LICENSE](LICENSE)
and [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

AQUILA is licensed under GPL-3.0-or-later. The Windows build includes the ASIO
SDK and is therefore under GPL-3.0 only.

## Source and build

The workspace is the corresponding source. [README.md](README.md) has the
prerequisites and the current build and test commands. For the application
binary the workspace command is `cargo build --release --locked -p lemonstudio`.
The macOS bundle is built with `cargo run -p bundle-app`; its `Info.plist`
advertises the `.mls`, `.lmn` and `.flp` project types. The Windows installer
is `packaging/windows/LemonStudio.nsi` (NSIS).

AQUILA's own projects are saved as `.lmn`. It also opens `.lemon`, `.mls`,
supported `.flp` files and zipped projects; see
[docs/lmn-projects.md](docs/lmn-projects.md) for the extension rules checked
against `crates/os-app/src/project_files.rs` and `crates/os-flp`.

## Release and updates

Published builds and checksums are on the
[AQUILA releases page](https://github.com/ajdohaxhia/AQUILA/releases).
AQUILA has no update feed and checks no server automatically; the updates
command opens that page instead (`crates/os-app/src/updates.rs:18-25`).

The change history is in `packaging/changelog.json`; the application and its
tests are in this source tree.
