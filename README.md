<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo/kom-logo-sombre.svg">
    <img alt="kom" src="docs/logo/kom-logo-clair.svg" height="64">
  </picture>
</h1>

**by [Komavil](https://komavil.eu)** · [GitHub](https://github.com/komavil) · [YouTube](https://www.youtube.com/@komavil)

**Plug in a serial cable, kom tells you which COM port to use** and copies it to the clipboard. For Windows. Alpha
version.

![COM1 plugged in: notification with "Open PuTTY" button](docs/screenshots/toast-plugged.png)

## Download

[kom.exe](https://github.com/komavil/kom/releases/latest/download/kom.exe) — nothing to install, no administrator rights.

## Features

- **Notification** when a cable is plugged in or unplugged
- **Open PuTTY** on the right port in one click, 9600 to 115200
- **List of the COM ports** from the icon next to the clock
- **Backup** of the settings, encrypted
- **Updates** in one click, only if you agree
- **Theme**: light or dark
- **Languages**: English, French

## Command line

```text
kom --list                        list the COM ports
kom --update                      update kom
kom --backup-now                  run the scheduled backup now
kom --export-settings <file>      save the settings
kom --import-settings <file>      restore the settings
```

For the last two, the passphrase is read from `KOM_PASSPHRASE`.

## Windows blocks kom.exe

The program is not signed yet. If Microsoft Defender blocks it, put it in a fixed folder and allow it (PowerShell as
administrator):

```powershell
Add-MpPreference -AttackSurfaceReductionOnlyExclusions 'C:\Tools\kom\kom.exe'
```

## Documentation

[Network ports](docs/ports.en.md) · [Build](docs/building.md) · [Code signing policy](CODE_SIGNING_POLICY.md) · [Changelog](CHANGELOG.md)

## License

[AGPL-3.0-or-later](LICENSE) — Gregory Roche and Claude Code.

> **Artificial intelligence is amazing — don't trust it.** Written with the help of an AI: check your backups 😊
