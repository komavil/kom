# kom: build from source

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

Releases are built by GitHub Actions ([.github/workflows/build.yml](../.github/workflows/build.yml)) on a `vX.Y.Z`
tag: Windows runner, `cargo build --release --locked`, then GitHub release with `kom.exe`,
`kom-win64.zip` and `SHA256SUMS` (checked by the built-in update; notes = message of the annotated tag).

The version is read from `VERSION` (copied into `Cargo.toml`; icons `docs/logo/kom.ico`, `kom-barre-clair.ico`,
`kom-barre-sombre.ico` and version resource from `src/kom.rc.in` by `build.rs`); produces `dist/kom.exe`, `dist/kom-win64.zip` and `dist/SHA256SUMS`, to attach to the GitHub release `vX.Y.Z`.
On Windows: `cargo build --release` (MSVC toolchain).


Icons: `python3 tools/icone_barre.py` (Python 3, no module) regenerates the three ICO files from the drawings of
each size (16, 20, 24, 32 px aligned on the pixel grid; 48 to 256 px = the logo) and checks their contrast on light
and dark taskbars (`docs/logo/kom-contrastes.txt`); `--planche DIR` adds an enlarged control sheet. The tray icon
is loaded at the small icon size of the system scale (`GetSystemMetricsForDpi(SM_CXSMICON)`) in the variant of
the taskbar colour (`SystemUsesLightTheme`), see `src/trayicon.rs`.

Ports page: the flows are described once in `tools/docs/ports_data.py`; `python3 tools/docs/schema-ports.py`
regenerates `docs/ports.md`, `docs/ports.en.md`, `docs/ports.html` and the diagrams `docs/images/ports-*.svg`.
