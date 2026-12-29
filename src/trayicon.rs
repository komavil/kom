// SPDX-License-Identifier: AGPL-3.0-or-later
//! Notification area icon: which image to load (tested with `cargo test --lib` on any OS).
//!
//! The tray icon is a small icon: 16 px at 100 %, 20 px at 125 %, 24 px at 150 %, 32 px at 200 % (Microsoft,
//! "Construct your Windows app's icon"). Each of these sizes is drawn on its own pixel grid in the ICO files
//! (`tools/icone_barre.py`), so kom asks for the exact small icon size of the system DPI
//! (`GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem())`, what `LoadIconMetric(LIM_SMALL)` does) and Windows
//! takes that image as is; for other scales (175 %, 250 %...) it takes the next larger image and scales it down.
//! Two variants follow the colour of the taskbar, not the one of the apps: `SystemUsesLightTheme`
//! (HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize), read at start, again on
//! `WM_SETTINGCHANGE` ("ImmersiveColorSet") and when Explorer restarts (`TaskbarCreated`).

use crate::dpi;

/// Icon resources (src/kom.rc.in): 1 = executable (docs/logo/kom.ico), 2 = tray on a light taskbar
/// (docs/logo/kom-barre-clair.ico, deeper blues), 3 = tray on a dark taskbar (docs/logo/kom-barre-sombre.ico,
/// brighter blues).
pub const RES_APP: u16 = 1;
pub const RES_TRAY_LIGHT: u16 = 2;
pub const RES_TRAY_DARK: u16 = 3;

/// Images of the tray ICO files (16 to 32 drawn by hand at the pixel, 48 and 256 = the logo).
pub const TRAY_SIZES: [i32; 6] = [16, 20, 24, 32, 48, 256];

/// Small icon size (SM_CXSMICON) at `dpi`: 16 px at 96 DPI, scaled like Windows (20 / 24 / 28 / 32 px at
/// 120 / 144 / 168 / 192 DPI). Used when GetSystemMetricsForDpi is not available or returns 0.
pub fn small_icon_px(dpi: u32) -> i32 {
    dpi::scale(16, dpi)
}

/// `system_metric` = GetSystemMetricsForDpi(SM_CXSMICON, dpi) (0 = call failed): kept if plausible (8..=256),
/// otherwise computed from the DPI.
pub fn tray_px(system_metric: i32, dpi: u32) -> i32 {
    if (8..=256).contains(&system_metric) { system_metric } else { small_icon_px(dpi) }
}

/// Image of the ICO that Windows draws for `px`: the exact size, otherwise the next larger one scaled down,
/// otherwise the largest. Tells whether a size is drawn at the pixel or scaled (`TRAY_SIZES` contains `px`).
pub fn ico_image(px: i32, sizes: &[i32]) -> i32 {
    sizes.iter().copied().filter(|s| *s >= px).min().or_else(|| sizes.iter().copied().max()).unwrap_or(px)
}

/// Taskbar light? `SystemUsesLightTheme` DWORD (None = value absent or unreadable: dark, the taskbar colour of
/// Windows 10 before 1903 and the default of Windows 11).
pub fn taskbar_light(system_uses_light_theme: Option<u32>) -> bool {
    matches!(system_uses_light_theme, Some(v) if v != 0)
}

/// Icon resource for the taskbar colour.
pub fn tray_resource(light_taskbar: bool) -> u16 {
    if light_taskbar { RES_TRAY_LIGHT } else { RES_TRAY_DARK }
}

/// `WM_SETTINGCHANGE` worth reloading the icon for: theme / colours ("ImmersiveColorSet"), or a change without
/// a section name (lParam null: system metrics, DPI of the system after sign-in), compared case-insensitively.
pub fn setting_change_reloads(section: Option<&str>) -> bool {
    match section {
        None => true,
        Some(s) => s.eq_ignore_ascii_case("ImmersiveColorSet") || s.eq_ignore_ascii_case("WindowMetrics"),
    }
}

/// (resource, px) of the icon to show: reload only when it differs from the one shown.
pub fn choice(system_uses_light_theme: Option<u32>, system_metric: i32, dpi: u32) -> (u16, i32) {
    (tray_resource(taskbar_light(system_uses_light_theme)), tray_px(system_metric, dpi))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taille_selon_echelle() {
        assert_eq!(small_icon_px(96), 16, "100 %");
        assert_eq!(small_icon_px(120), 20, "125 %");
        assert_eq!(small_icon_px(144), 24, "150 %");
        assert_eq!(small_icon_px(168), 28, "175 %");
        assert_eq!(small_icon_px(192), 32, "200 %");
        assert_eq!(small_icon_px(0), 16, "DPI illisible = 100 %");
        assert_eq!(tray_px(20, 120), 20, "métrique système gardée");
        assert_eq!(tray_px(0, 144), 24, "appel en échec : calculée depuis le DPI");
        assert_eq!(tray_px(4000, 96), 16, "valeur absurde ignorée");
    }

    #[test]
    fn image_de_l_ico() {
        for px in [16, 20, 24, 32] {
            assert_eq!(ico_image(px, &TRAY_SIZES), px, "{px} px dessiné au pixel, pas réduit");
        }
        assert_eq!(ico_image(28, &TRAY_SIZES), 32, "175 % : 32 px réduit");
        assert_eq!(ico_image(40, &TRAY_SIZES), 48, "250 % : 48 px réduit");
        assert_eq!(ico_image(64, &TRAY_SIZES), 256, "400 % : 256 px réduit");
        assert_eq!(ico_image(300, &TRAY_SIZES), 256, "au-delà : la plus grande");
    }

    #[test]
    fn variante_selon_barre() {
        assert_eq!(tray_resource(taskbar_light(Some(1))), RES_TRAY_LIGHT, "barre claire : bleus profonds");
        assert_eq!(tray_resource(taskbar_light(Some(0))), RES_TRAY_DARK, "barre sombre : bleus lumineux");
        assert_eq!(tray_resource(taskbar_light(None)), RES_TRAY_DARK, "valeur absente : barre sombre");
        assert!(taskbar_light(Some(2)), "toute valeur non nulle = clair");
        assert_ne!(RES_TRAY_LIGHT, RES_APP);
        assert_ne!(RES_TRAY_DARK, RES_APP);
    }

    #[test]
    fn changement_de_reglage() {
        assert!(setting_change_reloads(Some("ImmersiveColorSet")));
        assert!(setting_change_reloads(Some("immersivecolorset")));
        assert!(setting_change_reloads(Some("WindowMetrics")));
        assert!(setting_change_reloads(None));
        assert!(!setting_change_reloads(Some("Environment")));
        assert!(!setting_change_reloads(Some("intl")));
    }

    #[test]
    fn choix_complet() {
        assert_eq!(choice(Some(1), 0, 192), (RES_TRAY_LIGHT, 32));
        assert_eq!(choice(Some(0), 16, 96), (RES_TRAY_DARK, 16));
        assert_eq!(choice(None, 24, 144), (RES_TRAY_DARK, 24));
    }
}
