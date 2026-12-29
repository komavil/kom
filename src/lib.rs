// SPDX-License-Identifier: AGPL-3.0-or-later
//! Platform-independent part of kom (tested with `cargo test --lib` on any OS): the `.kbak` v1 backup format
//! common to the applications (magic `KBAK1\n`, one-line JSON header, AES-256-GCM over tar + zstd, scrypt key,
//! header bytes as AAD), the kom settings carried inside it and the logic of the updates (`update`), the per-monitor DPI scaling (`dpi`) and the choice of
//! the notification area icon (`trayicon`).

pub mod dpi;
pub mod kbak;
pub mod settings;
pub mod trayicon;
pub mod update;

#[cfg(test)]
mod kbak_interop;
#[cfg(test)]
mod official_address;
