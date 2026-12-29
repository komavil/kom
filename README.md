<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo/kom-logo-sombre.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/logo/kom-logo-clair.svg">
    <img alt="kom" src="docs/logo/kom-logo-clair.svg" height="64">
  </picture>
</h1>

**COM port notification for Windows.** Version 0.0.1-alpha (first public alpha: expect rough edges).

When you plug in a serial or USB-serial cable, kom tells you which COM port to enter in PuTTY
(*Connection type: Serial > Serial line*) and copies it to the clipboard.

> **Artificial intelligence is amazing — don't trust it.**
> kom was written with the help of an AI: for all its talents, it sometimes gets things wrong,
> exactly like humans do. Check your backups 😊

Authors: Gregory Roche and Claude Code. License: [AGPL-3.0-or-later](LICENSE)
([full text](https://www.gnu.org/licenses/agpl-3.0.html)). Source code: <https://github.com/komavil/kom>.

## Screenshots

Notification at the top right of the screen when a cable is plugged in / unplugged:

![COM1 plugged in: notification with "Open PuTTY" button](docs/screenshots/toast-plugged.png)

![COM1 unplugged: notification](docs/screenshots/toast-unplugged.png)

Ports present (left click on the notification area icon):

![List of the COM ports present](docs/screenshots/list.png)

*Taken on a French Windows Server: hence the French device name.*

Ports and network flows page ([docs/ports.html](docs/ports.html)), light theme in English and dark theme in French:

| Ports page — English, light theme | Ports page — French, dark theme |
|---|---|
| ![kom ports and network flows page, English, light theme](docs/screenshots/ports-en-light.png) | ![kom ports and network flows page, French, dark theme](docs/screenshots/ports-fr-dark.png) |

## Download

*[Code signing policy](CODE_SIGNING_POLICY.md)*

- **[kom.exe](https://github.com/komavil/kom/releases/latest/download/kom.exe)** — latest version, single executable
- **[kom-win64.zip](https://github.com/komavil/kom/releases/latest/download/kom-win64.zip)** — same, zipped with README and license
- All versions: [Releases](https://github.com/komavil/kom/releases)

## Usage

- Run `kom.exe` (no installation, no admin rights, single executable of less than 1 MB).
- Tray icon (next to the clock):
  - **left click**: list of the COM ports present;
  - **right click**: *Ports present* / *PuTTY speed* (9600 to 115200) / *Choose putty.exe...* /
    *Start with Windows* (checkbox, key `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\kom`) /
    *Check for updates...* (opens the **Updates** window, see below) / *Check for updates automatically*
    (checkbox, value `CheckAtStartup`) /
    *Notification theme* (Auto / Light / Dark, value `Theme`) / *Application backup* (see below) /
    *Network ports* / *About kom* / *Exit*;
  - tooltip = ports present (e.g. `kom : COM3 COM5`).
- Plug in: a **notification appears at the top right of the screen** ("COM5 plugged in",
  "Copied to the clipboard"), **`COM5` is copied to the clipboard**, and the notification has an
  **Open PuTTY on COM5 (9600,8,n,1,N)** button, which starts
  `putty.exe -serial COM5 -sercfg 9600,8,n,1,N` (speed from the *PuTTY speed* menu, saved in
  `HKCU\Software\kom\Speed`; 8 data bits, no parity, 1 stop bit, no flow control).
- Unplug: notification "COM5 unplugged".
- Notifications do not take the focus, close by themselves (20 s plugged, 6 s unplugged), stay
  while the mouse is over them, close with ✕ or a right click, and stack when several ports change.
- Notification theme: **Auto** (default) follows the Windows app theme (*Settings › Personalization › Colors*),
  read again each time a notification is drawn; *Light* or *Dark* forces it (`HKCU\Software\kom\Theme`).
- `putty.exe` is looked up in `HKCU\Software\kom\PuttyPath`, then the `PATH`, then
  `Program Files\PuTTY` (64- and 32-bit); if not found, or if the saved file does not start, kom opens
  a file dialog in front of the other windows to choose `putty.exe`, and remembers it. Only a COM port appearing or disappearing triggers a notification: other USB devices do nothing.
- Log: `%LOCALAPPDATA%\kom\kom.log` (date, plugged/unplugged, port, name; update checks).
- **About**: name and version, authors, license (AGPL-3.0-or-later, link to its text), source code address,
  slogan, and an offer to check for updates (opens the **Updates** window). In French when Windows is displayed in French, otherwise in English.
- **Network ports**: the ports kom uses (none inbound; outbound HTTPS 443/TCP for updates, SMB 445/TCP to a
  network backup folder), as a 3-column list
  Source → Destination | Port | Protocol, and a link to [docs/ports.en.md](docs/ports.en.md) (diagrams).
- Command line:
  - `kom.exe --list`: prints the COM ports to standard output and exits;
  - `kom.exe --version`: prints the version;
  - `kom.exe --update`: updates the executable from GitHub without any window (scripts), no restart; same checks
    as the window (SHA256SUMS); exit code 0 = updated or already up to date, 1 = check or download refused,
    2 = replacement failed;
  - `kom.exe --export-settings <file.kbak>` / `kom.exe --import-settings <file.kbak>`: application backup / restore
    without any window (passphrase in the `KOM_PASSPHRASE` environment variable, otherwise on the first line of the
    standard input; the restore saves the current state first, like the menu);
  - `kom.exe --backup-now`: one scheduled-style backup to the destination folder (e.g. from the Task Scheduler).
- Single instance (mutex `Local\kom-single-instance`).

## Application backup

The **backup file is not a configuration file**: it is an encrypted `.kbak` file that holds **every kom setting**
(PuTTY speed and `putty.exe` path, update check at startup, notification theme, update repository,
*Start with Windows*, and the backup settings themselves), to put kom back exactly as it was, on this computer or
another one. Tray menu *Application backup* (French: *Sauvegarde de l'application*):

- **Export settings (.kbak)...**: passphrase typed twice (at least 8 characters; without it the file cannot be read),
  then the file name, by default `kom-<computer>-<YYYYMMDD-HHMMSS>-v<version>.kbak`.
- **Restore a backup...**: choose the file; kom refuses a backup of another application or of a newer kom version
  (update kom first), asks for the passphrase, decrypts and checks it (a wrong passphrase or an altered file is
  refused, then the SHA-256 checksums of the archive and of its content), shows the settings it holds, and on
  confirmation **saves the current state first** in `%LOCALAPPDATA%\kom\before-restore` (same passphrase, 10 kept)
  before writing the settings.
- **Scheduled backup**: *Off* (default) / *At each kom start* / *Daily* (at start when the last backup is more than
  24 h old, then every 24 h while kom runs, checked every hour). Turning it on asks for what is missing, then offers a
  first backup:
  - **Destination folder**: local folder, network drive or `\\server\share` path of a NAS or a Windows server
    (SMB 2/3 through the Windows client, with the credentials of the Windows session); tested when chosen
    (a file written then deleted);
  - **Passphrase of the scheduled backups**: kept in `HKCU\Software\kom\BackupPassphrase`, encrypted for the
    Windows account (DPAPI), never exported;
  - **Copies kept**: 14 by default (7 / 30 / 90); older files of this computer are deleted, other files of the folder
    are never touched;
  - **Back up now**, **Open the destination folder**, and the date of the last backup (or the last error).
  Each written file is read back and checked. A failed scheduled backup is shown once, then again only after a success;
  every backup, restore and failure goes to the log.
- Passphrase window in the light or dark theme (like the notification), menus and messages in French or English.

Format `.kbak` v1 (shared by our applications): `KBAK1\n`, then a one-line clear JSON header (application, version,
date, computer, SHA-256 of the archive, scrypt parameters N=2^15 r=8 p=1 and salt, AES-256-GCM nonce), then the
tar + zstd archive encrypted with AES-256-GCM (key = scrypt of the passphrase; the header line is authenticated
data, so it cannot be changed). Inside: `manifest.json` (SHA-256 and size of each item), then `data/settings.json`.
`tools/kbak_check.py` reads a `.kbak` file with other tools (Python `cryptography`, `zstd`, `tarfile`), to check it
independently.

## Troubleshooting

- *"Windows cannot access the specified device, path, or file"* when starting `kom.exe`, with
  *Protection history* showing "Block executable files from running unless they meet a prevalence, age,
  or trusted list criterion": a Microsoft Defender attack surface reduction (ASR) rule blocks this new,
  unsigned executable. Put `kom.exe` in a fixed folder and exclude it from ASR (PowerShell as administrator):

  ```powershell
  New-Item -ItemType Directory -Force C:\Tools\kom | Out-Null
  Move-Item $env:USERPROFILE\Downloads\kom.exe C:\Tools\kom\kom.exe
  Add-MpPreference -AttackSurfaceReductionOnlyExclusions 'C:\Tools\kom\kom.exe'
  ```

  Updates replace the file in place, so the exclusion keeps working. On a PC managed by Intune / GPO,
  the exclusion has to be added in that policy.

## Network ports

kom **listens on no port** (neither TCP nor UDP). Its network traffic is optional and outbound: the update check
(HTTPS through WinHTTP, system proxy used when set) and the scheduled backup when its folder is on a network share:

| Source → Destination | Port | Protocol |
|---|---|---|
| kom.exe → api.github.com _(optional)_ | 443 | TCP |
| kom.exe → github.com _(optional)_ | 443 | TCP |
| kom.exe → release-assets.githubusercontent.com _(optional)_ | 443 | TCP |
| kom.exe → backup share (NAS, Windows server) _(optional)_ — SMB, when the backup folder is a `\\server\share` path or a network drive | 445 | TCP |

PuTTY is started locally on the COM port (serial link, no network). With an empty update repository
(`KOM_UPDATE_REPO` / `HKCU\Software\kom\UpdateRepo`) kom makes no network call at all.
Full page with the deployment diagrams: [docs/ports.en.md](docs/ports.en.md)
(French: [docs/ports.md](docs/ports.md), standalone page: [docs/ports.html](docs/ports.html)).

![Windows computer with Internet access](docs/images/ports-poste-en.svg)

## How it works

- **No polling.** kom sleeps until Windows notifies it of a device change: a hidden top-level
  window receives the `WM_DEVICECHANGE` broadcasts (`DBT_DEVTYP_PORT`), plus
  `RegisterDeviceNotification` on all device interface classes. Idle CPU usage is zero.
- On each event (after 500 ms, so the driver can start), kom reads the *Ports* class once
  (SetupAPI, `PortName` value of the device key, started devices only — `DN_STARTED`) and compares
  it with the previous list; a notification is shown only if a port appeared or disappeared.
- The notification is a top-most borderless window (`WS_EX_NOACTIVATE`, Windows 11 rounded corners via DWM)
  owned by the main thread; "Open PuTTY" runs in a separate thread, so following events are still handled.
- **Sharp at every display scale.** kom is per-monitor DPI aware (manifest `PerMonitorV2`): the notification, the
  Updates window and the passphrase window are laid out for the scale of their monitor (100 %, 125 %, 150 %, 200 %…)
  and again when they move to a monitor with another scale or when the scale changes (`WM_DPICHANGED`).

## Updates

- Source: the GitHub releases of **https://github.com/komavil/kom** (tag `vX.Y.Z`,
  attached files `kom.exe`, `kom-win64.zip` and `SHA256SUMS`). Anonymous access, no token in
  the executable.
- **Updates window** (tray menu *Check for updates...*, or *Yes* in *About*), in French or English like Windows,
  light or dark like the notification theme, fully usable with the keyboard (Tab / Shift+Tab, Enter = main action,
  Esc = close, Alt + underlined letter): installed version, latest version and its date, last check, the
  *Check automatically at startup and every 24 hours* box, release notes, the **Check now**, **Download and
  install**, **Release page** and **Close** buttons, and a status line (progress, errors) that screen readers
  (Narrator, NVDA) announce as it changes.
- **Consent first**: on the first start kom asks whether it may check GitHub at startup and every 24 hours.
  Until you answer, nothing is sent. *No* = kom only contacts GitHub when you click **Check now**. The choice can
  be changed in the window or in the tray menu (`HKCU\Software\kom\CheckAtStartup`: absent = not asked yet,
  1 = automatic, 0 = button only; last successful check in `LastCheck`). An automatic check that finds a newer
  version offers it once (message box → Updates window); nothing is downloaded without your click.
- Check: `GET https://api.github.com/repos/<repo>/releases/latest` (header `User-Agent: kom/<version>`, nothing
  else sent); the version is compared with SemVer rules (`0.0.1-alpha` is older than `0.0.2-alpha` and than `0.0.1`); the release page
  and the file addresses must belong to the releases of the repository, otherwise the reply is ignored.
- **Download and install**: `SHA256SUMS` then `kom.exe` of the same release; the SHA-256 of `kom.exe` must be the
  one listed in `SHA256SUMS` (missing file, missing line or different checksum = update refused, nothing
  replaced). This guards against a corrupted or truncated download; it relies on the GitHub release itself (kom.exe
  is not code-signed yet).
- **Replacement of the running executable**: `kom.exe.new` written next to `kom.exe`, then `kom.exe` →
  `kom.exe.old` (Windows allows renaming a running executable), `kom.exe.new` → `kom.exe`, and the new version is
  started (`--updated`). The old instance waits up to 10 s for the new one to report that its icon is up
  (event `Local\kom-update-ok`); if it exits or does not answer, it is stopped, **the old `kom.exe` is put back**,
  the old instance keeps running and shows the error. On success the old instance exits, the new one shows
  "kom updated" and removes `kom.exe.old` a few seconds later.
- The executable must be in a folder the user can write to (not `Program Files`).
- Other repository (`owner/repo`): environment variable `KOM_UPDATE_REPO`, otherwise the
  `UpdateRepo` value (REG_SZ) under `HKCU\Software\kom`, otherwise the one set at build time.

## Build

kom is written in **Rust** (Win32 API through [`windows-sys`](https://crates.io/crates/windows-sys), no other
runtime dependency). From Linux, with [`cargo-xwin`](https://github.com/rust-cross/cargo-xwin) and `llvm-rc`
(version resource):

```sh
cargo install cargo-xwin
./build.sh                                  # update repository: komavil/kom
KOM_UPDATE_REPO=me/kom ./build.sh         # other repository; KOM_UPDATE_REPO= disables updates
RC=/usr/lib/llvm-19/bin/llvm-rc ./build.sh  # if llvm-rc is not in the PATH
```

Releases are built by GitHub Actions ([.github/workflows/build.yml](.github/workflows/build.yml)) on a `vX.Y.Z`
tag: Windows runner, `cargo build --release --locked`, then GitHub release with `kom.exe`,
`kom-win64.zip` and `SHA256SUMS` (checked by the built-in update; notes = message of the annotated tag).

The version is read from `VERSION` (copied into `Cargo.toml`; icons `docs/logo/kom.ico`, `kom-barre-clair.ico`,
`kom-barre-sombre.ico` and version resource from `src/kom.rc.in` by `build.rs`); produces `dist/kom.exe`, `dist/kom-win64.zip` and `dist/SHA256SUMS`, to attach to the GitHub release `vX.Y.Z`.
On Windows: `cargo build --release` (MSVC toolchain).

Tests of the backup format and of the settings (platform independent, any OS): `cargo test --lib` (round trip,
wrong passphrase, altered content, forged header, weakened key derivation, newer version and other application
refused, retention, schedule, interoperability with the Python reference implementation of the format: set
`KBAK_REF=/path/to/appbackup.py`) and of the update logic (`src/update.rs`: SemVer comparison with pre-releases,
reading of the GitHub reply, SHA256SUMS check, consent, release notes, French / English texts). Independent check of a file: `KBAK_PASSPHRASE=... python3 tools/kbak_check.py file.kbak`.

Icons: `python3 tools/icone_barre.py` (Python 3, no module) regenerates the three ICO files from the drawings of
each size (16, 20, 24, 32 px aligned on the pixel grid; 48 to 256 px = the logo) and checks their contrast on light
and dark taskbars (`docs/logo/kom-contrastes.txt`); `--planche DIR` adds an enlarged control sheet. The tray icon
is loaded at the small icon size of the system scale (`GetSystemMetricsForDpi(SM_CXSMICON)`) in the variant of
the taskbar colour (`SystemUsesLightTheme`), see `src/trayicon.rs`.

Ports page: the flows are described once in `tools/docs/ports_data.py`; `python3 tools/docs/schema-ports.py`
regenerates `docs/ports.md`, `docs/ports.en.md`, `docs/ports.html` and the diagrams `docs/images/ports-*.svg`;
`python3 -m pytest tools/docs` checks them (links attached to their boxes, texts inside their boxes, fonts >= 12 px,
3-column table, no firewall commands; the text measurement needs Playwright + Chromium, otherwise that test is
skipped). The generator, `ports-view.js` and the common test are the shared *Ports* component used by all our
applications (same diagrams in the style of a network topology view, same table everywhere).

## Code signing policy

See [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md). Free code signing provided by
[SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org)
(application submitted; until it is accepted, release executables are not signed).
Release executables are built by [GitHub Actions](.github/workflows/build.yml) from this repository.

## License

Copyright (C) 2026 Gregory Roche and Claude Code.

This program is free software: you can redistribute it and/or modify it under the terms of the
GNU Affero General Public License as published by the Free Software Foundation, either version 3
of the License, or (at your option) any later version. It is distributed WITHOUT ANY WARRANTY.
See [LICENSE](LICENSE) (SPDX: `AGPL-3.0-or-later`).
