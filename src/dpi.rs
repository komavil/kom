// SPDX-License-Identifier: AGPL-3.0-or-later
//! Per-monitor DPI (tested with `cargo test --lib` on any OS). kom declares PerMonitorV2 awareness in its
//! manifest (`src/kom.manifest`): Windows no longer stretches its windows (blurry at 125-200 %), so every size is
//! given at 96 DPI (100 %) and scaled here with the DPI of the window (`GetDpiForWindow`), again on
//! `WM_DPICHANGED` (window moved to another monitor, scale changed in Settings).

/// Reference DPI of the sizes written in the code (100 %).
pub const BASE: u32 = 96;

/// DPI outside 48..=960 (0 = call failed) is read as 96.
pub fn sane(dpi: u32) -> u32 {
    if (48..=960).contains(&dpi) { dpi } else { BASE }
}

/// `v` px at 96 DPI -> px at `dpi`, rounded half away from zero (like MulDiv; negative font heights too).
pub fn scale(v: i32, dpi: u32) -> i32 {
    let n = v as i64 * sane(dpi) as i64;
    let d = BASE as i64;
    (if n >= 0 { (n + d / 2) / d } else { (n - d / 2) / d }) as i32
}

/// New DPI carried by `WM_DPICHANGED` (HIWORD of wParam = Y DPI, equal to X DPI for desktop apps).
pub fn from_wparam(wp: usize) -> u32 {
    sane(((wp >> 16) & 0xffff) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echelles() {
        assert_eq!(scale(360, 96), 360);
        assert_eq!(scale(360, 144), 540, "150 %");
        assert_eq!(scale(360, 192), 720, "200 %");
        assert_eq!(scale(15, 120), 19, "125 % : 18,75 arrondi");
        assert_eq!(scale(-15, 144), -23, "hauteur de police négative : -22,5 arrondi loin de zéro");
        assert_eq!(scale(1, 144), 2);
        assert_eq!(scale(0, 192), 0);
        assert_eq!(scale(100, 0), 100, "DPI illisible = 100 %");
        assert_eq!(sane(5000), 96);
        assert_eq!(from_wparam((144 << 16) | 144), 144);
        assert_eq!(from_wparam(0), 96);
    }
}
