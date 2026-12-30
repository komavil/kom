# Changelog

All notable changes to kom. Versions follow [SemVer](https://semver.org/).

## 0.0.2-alpha — 2026-12-29

### Fixed
- **Application backup**: `.kbak` files made by earlier versions of kom, whose version numbers were higher, were refused
  as "newer than the installed version". They can be restored again. Backups now carry a `generation` field, so that
  version numbers are only compared within the same numbering.

## 0.0.1-alpha — 2026-12-29

First public alpha version. Expect rough edges, and keep a copy of your settings.

- **COM port notification**: when a serial or USB-serial cable is plugged in, a notification at the top right of the
  screen gives its COM port, copied to the clipboard, with an *Open PuTTY* button (speed 9600 to 115200); another one
  when it is unplugged. No polling: kom sleeps until Windows reports a device change.
- **Notification area icon**: list of the ports present, PuTTY speed and path, start with Windows, notification theme
  (automatic, light, dark), sharp at every display scale.
- **Application backup**: every setting in an encrypted `.kbak` file, export and restore with checks, scheduled backup
  to a local folder or a network share.
- **Updates**: only with your consent or on click, from the GitHub releases, checked against `SHA256SUMS`; the
  previous executable is put back if the new one does not start.
- **Command line**: `--list`, `--version`, `--update`, `--export-settings`, `--import-settings`, `--backup-now`.
- French and English, following Windows. Single executable, no installation, no administrator rights.

Known limits: the executable is not code-signed yet (SmartScreen or an attack surface reduction rule may block it, see
*Windows blocks kom.exe* in the README).
