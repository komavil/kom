// SPDX-License-Identifier: AGPL-3.0-or-later
//! Interoperability of the `.kbak` v1 format with the Python reference implementation of the common standard
//! (`ksocle/ksocle/appbackup.py`): a file written by kom is opened and checked by the reference, a file written by the
//! reference (PAX tar) is opened and checked by kom, same content both ways.
//!
//! Reference: `KBAK_REF` (path of `appbackup.py`), else `../ksocle/ksocle/appbackup.py`, else
//! `../kbmc/kbmc/appbackup.py` (re-exports `ksocle.appbackup`) next to the repository. Needs `python3` with the
//! `cryptography` module and the `zstd` command (or the `zstandard` module). When the reference, `ksocle` or these
//! tools are missing, the test says so on stderr ("test not run" + reason) and checks nothing. Run with
//! `cargo test --lib`.

use crate::kbak;
use std::path::{Path, PathBuf};
use std::process::Command;

const PASS: &str = "interop test passphrase";
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn reference() -> Option<(PathBuf, PathBuf)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let helper = root.join("tools/kbak_interop.py");
    let r = std::env::var_os("KBAK_REF").map(PathBuf::from).unwrap_or_else(|| {
        let ksocle = root.join("../ksocle/ksocle/appbackup.py");
        if ksocle.is_file() { ksocle } else { root.join("../kbmc/kbmc/appbackup.py") }
    });
    if !r.is_file() {
        eprintln!("kbak_interop: reference missing ({}), test not run (KBAK_REF=...)", r.display());
        return None;
    }
    let ok = Command::new("python3").args(["-c", "import cryptography"]).status().map(|s| s.success()).unwrap_or(false);
    if !ok {
        eprintln!("kbak_interop: python3 + cryptography missing, test not run");
        return None;
    }
    // the reference imports ksocle: a missing ksocle is a gap of the test machine, not a kom fault
    let probe = Command::new("python3").arg("-I").arg(&helper).args(["probe", r.to_str()?]).output().ok()?;
    if !probe.status.success() {
        eprintln!("kbak_interop: reference {} cannot be imported ({}), test not run (KBAK_REF=...)", r.display(), String::from_utf8_lossy(&probe.stderr).trim());
        return None;
    }
    Some((helper, r))
}

fn run(helper: &Path, args: &[&str], pass: &str) -> Result<String, String> {
    let out = Command::new("python3").arg("-I").arg(helper).args(args).env("KBAK_PASSPHRASE", pass).output().expect("python3");
    if out.status.success() { Ok(String::from_utf8(out.stdout).unwrap()) } else { Err(String::from_utf8_lossy(&out.stderr).into_owned()) }
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("kom-kbak-interop-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn written_by_kom_read_by_the_reference() {
    let Some((helper, r)) = reference() else { return };
    let t = tmp("a");
    let settings = br#"{"speed":115200,"putty":"C:\\Tools\\putty.exe","autostart":true}"#;
    let (s, n) = kbak::random().unwrap();
    let f = kbak::write("kom", VERSION, "2026-12-26T10:00:00+01:00", "poste01", 1_798_275_600, &[("data/settings.json", settings)], PASS, s, n).unwrap();
    let file = t.join("kom.kbak");
    std::fs::write(&file, &f).unwrap();
    let out = t.join("out");
    let v = run(&helper, &["read", r.to_str().unwrap(), file.to_str().unwrap(), "-", out.to_str().unwrap()], PASS).unwrap();
    assert!(v.contains(r#""app": "kom""#) && v.contains(r#""host": "poste01""#), "{v}");
    assert_eq!(std::fs::read(out.join("settings.json")).unwrap(), settings);
    assert!(run(&helper, &["read", r.to_str().unwrap(), file.to_str().unwrap(), "-", t.join("x").to_str().unwrap()], "another passphrase").is_err());
    let _ = std::fs::remove_dir_all(&t);
}

#[test]
fn written_by_the_reference_read_by_kom() {
    let Some((helper, r)) = reference() else { return };
    let t = tmp("b");
    let src = t.join("src");
    std::fs::create_dir_all(src.join("sub")).unwrap();
    let settings = br#"{"speed":9600}"#;
    std::fs::write(src.join("settings.json"), settings).unwrap();
    std::fs::write(src.join("sub/réglages é.json"), b"{}").unwrap();
    let file = t.join("ref.kbak");
    run(&helper, &["write", r.to_str().unwrap(), file.to_str().unwrap(), "kom", VERSION, "poste02", "-", src.to_str().unwrap()], PASS).unwrap();
    let bytes = std::fs::read(&file).unwrap();
    let (h, items) = kbak::read(&bytes, "kom", VERSION, PASS).unwrap();
    assert_eq!(h.host, "poste02");
    assert_eq!(items, vec![("data/settings.json".to_string(), settings.to_vec()), ("data/sub/réglages é.json".to_string(), b"{}".to_vec())]);
    assert!(kbak::read(&bytes, "kom", VERSION, "another passphrase").is_err());
    let _ = std::fs::remove_dir_all(&t);
}
