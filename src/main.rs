// SPDX-License-Identifier: AGPL-3.0-or-later
//! kom — shows a notification when a COM port appears or disappears (Windows). Rust, Win32 calls
//! through windows-sys.
//!
//! Hidden top-level window: Windows broadcasts WM_DEVICECHANGE to it (plus RegisterDeviceNotification for all
//! interface classes). On each event the port list (Ports class, SetupAPI, PortName value) is read again after
//! 500 ms and compared with the previous one: an added port = notification at the top right of the screen +
//! name copied to the clipboard + "Open PuTTY" button (putty.exe -serial COMx -sercfg <speed>,8,n,1,N);
//! a removed port = notification. No polling.
//! putty.exe: HKCU\Software\kom\PuttyPath, otherwise PATH, otherwise Program Files\PuTTY, otherwise chosen in a
//! file dialog. Speed: HKCU\Software\kom\Speed (default 9600).
//! Tray icon (src/trayicon.rs): drawn at the pixel at 16 / 20 / 24 / 32 px, variant for a light or a dark taskbar
//! (SystemUsesLightTheme, again on WM_SETTINGCHANGE). Click = ports present; right-click menu = Ports present / PuTTY speed / Choose putty.exe /
//! Start with Windows / Check for updates (opens the Updates window) / Check for updates automatically /
//! Notification theme (Auto / Light / Dark, HKCU\Software\kom\Theme) / Network ports / About / Exit. The About,
//! Network ports and Updates windows follow the Windows display language (French or English).
//! Updates window: installed version, latest release, release notes, "Check now", "Download and install"
//! (kom.exe of the latest GitHub release of "owner/repo", SHA-256 checked against the SHA256SUMS file of the same
//! release, executable replaced in place, restart; the old executable is put back if the new one does not start).
//! Logic without Windows calls in src/update.rs. Repository: environment variable KOM_UPDATE_REPO, otherwise
//! HKCU\Software\kom\UpdateRepo, otherwise the value set at build time (build.sh; empty = updates disabled).
//! Network: only the update check (GitHub API + release download). Consent first: until the question of the first
//! start is answered (HKCU\Software\kom\CheckAtStartup absent) kom sends nothing; 1 = at startup then every 24 h,
//! 0 = only on "Check now". Nothing else is sent.
//! Application backup (menu "Application backup", src/appbackup.rs): every setting in an encrypted .kbak file
//! (export / restore, scheduled copy to a folder or a NAS share with retention).
//! Display: per-monitor DPI aware (manifest src/kom.manifest, PerMonitorV2): sizes are written at 96 DPI and scaled
//! with the DPI of each window (src/dpi.rs), again on WM_DPICHANGED. The status line of the Updates window is a
//! UIA live region (oleacc dynamic annotation + EVENT_OBJECT_LIVEREGIONCHANGED): screen readers announce it.
//! Log: %LOCALAPPDATA%\kom\kom.log. Command line: --list, --version, --update, --export-settings <file>,
//! --import-settings <file>, --backup-now.
#![windows_subsystem = "windows"]
#![allow(clippy::missing_safety_doc)]

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::Mutex;

use windows_sys::core::PCWSTR;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::Security::Cryptography::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Com::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Controls::{WM_MOUSELEAVE, BST_CHECKED, BST_UNCHECKED, DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_NOACCEL, ODS_SELECTED, ODT_BUTTON, ODA_FOCUS};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Accessibility::{NotifyWinEvent, CLSID_AccPropServices, LiveSetting_Property_GUID, Polite};

use kom::settings::{repo_ok, SPEEDS};
use kom::trayicon;
use kom::update::{self as upd, T};

mod appbackup;

const APP_NAME: &str = "kom";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const UPDATE_REPO_DEFAULT: &str = match option_env!("KOM_UPDATE_REPO") { Some(r) => r, None => "" };
const AUTHORS: &str = "Gregory Roche and Claude Code";
const AUTHORS_FR: &str = "Gregory Roche et Claude Code";
const LICENSE: &str = "AGPL-3.0-or-later";
const LICENSE_URL: &str = "https://www.gnu.org/licenses/agpl-3.0.html";
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const WM_TRAY: u32 = WM_APP + 1;
const WM_UPD_READY: u32 = WM_APP + 2;
const WM_UPD_STATE: u32 = WM_APP + 3;     // update state changed (worker thread -> UI thread)
const WM_OPEN_UPDATE: u32 = WM_APP + 4;   // open the Updates window (wp = 1: and check now)
const ID_UPD_TIMER: usize = 3;            // hourly: automatic update check due?
const ID_OLD_TIMER: usize = 4;            // after an update: remove kom.exe.old
const ID_TIMER: usize = 1;
const IDM_LIST: usize = 100;
const IDM_AUTO: usize = 101;
const IDM_QUIT: usize = 102;
const IDM_ABOUT: usize = 103;
const IDM_UPDATE: usize = 104;
const IDM_PUTTY_PATH: usize = 105;
const IDM_STARTUP_CHECK: usize = 106;
const IDM_PORTS: usize = 107;
const IDM_SPEED: usize = 110;
const IDM_THEME: usize = 120;   // 120 Auto, 121 Light, 122 Dark

// ---------- small helpers ----------

fn w(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

fn from_w(b: &[u16]) -> String {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..n])
}

fn msgbox(text: &str, title: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(null_mut(), w(text).as_ptr(), w(title).as_ptr(), flags) }
}

/// message box with the kom icon (resource 1) instead of a system icon; `flags` without MB_ICON*
fn msgbox_kom(text: &str, title: &str, flags: u32) -> i32 {
    let (t, c) = (w(text), w(title));
    let p = MSGBOXPARAMSW {
        cbSize: size_of::<MSGBOXPARAMSW>() as u32, hwndOwner: null_mut(), hInstance: unsafe { GetModuleHandleW(null()) },
        lpszText: t.as_ptr(), lpszCaption: c.as_ptr(), dwStyle: flags | MB_USERICON, lpszIcon: 1 as PCWSTR,
        dwContextHelpId: 0, lpfnMsgBoxCallback: None, dwLanguageId: 0,
    };
    unsafe { MessageBoxIndirectW(&p) }
}

/// kom icon (resource 1, docs/logo/kom.ico) at `size` px: Windows picks the matching image of the ICO (the 16 px
/// one is drawn for 16 px, not scaled down); null if the resource is missing. Caller keeps it for the process life.
fn app_icon(size: i32) -> HICON {
    unsafe { LoadImageW(GetModuleHandleW(null()), 1 as PCWSTR, IMAGE_ICON, size, size, LR_DEFAULTCOLOR) as HICON }
}

fn exe_path() -> String {
    let mut b = [0u16; MAX_PATH as usize];
    unsafe { GetModuleFileNameW(null_mut(), b.as_mut_ptr(), MAX_PATH) };
    from_w(&b)
}

use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;

#[derive(Clone)]
struct Port { port: String, name: String }

static PORTS: Mutex<Vec<Port>> = Mutex::new(Vec::new());
static MAIN_WND: AtomicIsize = AtomicIsize::new(0);
static UPD_BUSY: AtomicBool = AtomicBool::new(false);
static MUTEX: AtomicIsize = AtomicIsize::new(0);

// ---------- enumeration ----------

fn port_num(p: &str) -> i64 { p.get(3..).and_then(|s| s.parse().ok()).unwrap_or(0) }

fn enum_ports() -> Vec<Port> {
    let mut out = Vec::new();
    unsafe {
        let h = SetupDiGetClassDevsW(&GUID_DEVCLASS_PORTS, null(), null_mut(), DIGCF_PRESENT);
        if h == INVALID_HANDLE_VALUE as isize { return out; }
        let mut d: SP_DEVINFO_DATA = zeroed();
        d.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
        let mut i = 0;
        while out.len() < 256 && SetupDiEnumDeviceInfo(h, i, &mut d) != 0 {
            i += 1;
            let k = SetupDiOpenDevRegKey(h, &d, DICS_FLAG_GLOBAL, 0, DIREG_DEV, KEY_READ);
            if k == INVALID_HANDLE_VALUE { continue; }
            let (mut st, mut pb) = (0u32, 0u32);   // disabled or failed port = unusable: skipped
            if CM_Get_DevNode_Status(&mut st, &mut pb, d.DevInst, 0) != CR_SUCCESS || st & DN_STARTED == 0 {
                RegCloseKey(k);
                continue;
            }
            let mut pn = [0u16; 32];
            let mut sz = (31 * 2) as u32;
            let mut ty = 0u32;
            let r = RegQueryValueExW(k, w("PortName").as_ptr(), null(), &mut ty, pn.as_mut_ptr() as *mut u8, &mut sz);
            RegCloseKey(k);
            let port = from_w(&pn);
            if r != ERROR_SUCCESS || ty != REG_SZ || !port.to_ascii_uppercase().starts_with("COM") { continue; }
            let mut nm = [0u16; 256];
            if SetupDiGetDeviceRegistryPropertyW(h, &d, SPDRP_FRIENDLYNAME, null_mut(), nm.as_mut_ptr() as *mut u8, 255 * 2, null_mut()) == 0 {
                SetupDiGetDeviceRegistryPropertyW(h, &d, SPDRP_DEVICEDESC, null_mut(), nm.as_mut_ptr() as *mut u8, 255 * 2, null_mut());
            }
            out.push(Port { port, name: from_w(&nm) });
        }
        SetupDiDestroyDeviceInfoList(h);
    }
    out.sort_by_key(|p| port_num(&p.port));
    out
}

fn find<'a>(a: &'a [Port], port: &str) -> Option<&'a Port> { a.iter().find(|p| p.port.eq_ignore_ascii_case(port)) }

fn list_text(ports: &[Port]) -> String {
    if ports.is_empty() { return "No COM port present.".into(); }
    ports.iter().map(|p| format!("{}\t{}\n", p.port, p.name)).collect()
}

// ---------- popup, clipboard, autostart, log ----------

/// non-blocking popup: the message loop keeps receiving events
fn popup(msg: String) {
    std::thread::spawn(move || {
        msgbox(&msg, &format!("{APP_NAME} — serial port"), MB_OK | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND);
    });
}

fn clipboard(hwnd: HWND, text: &str) {
    let t = w(text);
    unsafe {
        let g = GlobalAlloc(GMEM_MOVEABLE, t.len() * 2);
        if g.is_null() { return; }
        std::ptr::copy_nonoverlapping(t.as_ptr(), GlobalLock(g) as *mut u16, t.len());
        GlobalUnlock(g);
        if OpenClipboard(hwnd) != 0 {
            EmptyClipboard();
            if SetClipboardData(CF_UNICODETEXT as u32, g as HANDLE).is_null() { GlobalFree(g); }
            CloseClipboard();
        } else {
            GlobalFree(g);
        }
    }
}

fn reg_open(path: &str, access: u32) -> Option<HKEY> {
    let mut k: HKEY = null_mut();
    (unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, w(path).as_ptr(), 0, access, &mut k) } == ERROR_SUCCESS).then_some(k)
}

fn autostart_get() -> bool {
    match reg_open(RUN_KEY, KEY_READ) {
        Some(k) => unsafe {
            let on = RegQueryValueExW(k, w(APP_NAME).as_ptr(), null(), null_mut(), null_mut(), null_mut()) == ERROR_SUCCESS;
            RegCloseKey(k);
            on
        },
        None => false,
    }
}

fn reg_set_sz(k: HKEY, name: &str, val: &str) {
    let v = w(val);
    unsafe { RegSetValueExW(k, w(name).as_ptr(), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32) };
}

fn autostart_set(on: bool) {
    if let Some(k) = reg_open(RUN_KEY, KEY_SET_VALUE) {
        if on { reg_set_sz(k, APP_NAME, &format!("\"{}\"", exe_path())); }
        else { unsafe { RegDeleteValueW(k, w(APP_NAME).as_ptr()) }; }
        unsafe { RegCloseKey(k) };
    }
}

/// log: %LOCALAPPDATA%\kom\kom.log (UTF-8, one line per event)
fn log_text(text: &str) {
    let mut p = [0u16; MAX_PATH as usize];
    if unsafe { SHGetFolderPathW(null_mut(), (CSIDL_LOCAL_APPDATA | CSIDL_FLAG_CREATE) as i32, null_mut(), 0, p.as_mut_ptr()) } < 0 { return; }
    let dir = format!("{}\\kom", from_w(&p));
    let _ = std::fs::create_dir_all(&dir);
    let mut t = unsafe { zeroed() };
    unsafe { GetLocalTime(&mut t) };
    let line = format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02} {}\r\n", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond,
                       text.replace(['\r', '\n'], " "));
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(format!("{dir}\\kom.log")) {
        let _ = f.write_all(line.as_bytes());
    }
}

// ---------- settings ----------

fn reg_get_dword(name: &str) -> Option<u32> {
    let (mut v, mut sz) = (0u32, 4u32);
    (unsafe { RegGetValueW(HKEY_CURRENT_USER, w("Software\\kom").as_ptr(), w(name).as_ptr(), RRF_RT_REG_DWORD, null_mut(),
                           &mut v as *mut u32 as *mut c_void, &mut sz) } == ERROR_SUCCESS).then_some(v)
}

fn reg_get_sz(name: &str) -> Option<String> {
    let mut b = [0u16; 1024];
    let mut sz = (b.len() * 2) as u32;
    (unsafe { RegGetValueW(HKEY_CURRENT_USER, w("Software\\kom").as_ptr(), w(name).as_ptr(), RRF_RT_REG_SZ, null_mut(),
                           b.as_mut_ptr() as *mut c_void, &mut sz) } == ERROR_SUCCESS).then(|| from_w(&b))
}

fn kom_key() -> Option<HKEY> {
    let mut k: HKEY = null_mut();
    (unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, w("Software\\kom").as_ptr(), 0, null(), 0, KEY_SET_VALUE, null(), &mut k, null_mut()) }
        == ERROR_SUCCESS).then_some(k)
}

fn speed_get() -> u32 { reg_get_dword("Speed").filter(|v| SPEEDS.contains(v)).unwrap_or(9600) }


/// Notification theme (HKCU\Software\kom\Theme, DWORD): 0 = Auto (default, follows the Windows app theme,
/// HKCU\...\Themes\Personalize\AppsUseLightTheme, read again at each paint), 1 = Light, 2 = Dark.
fn theme_get() -> u32 { reg_get_dword("Theme").filter(|v| *v <= 2).unwrap_or(0) }

fn theme_set(v: u32) {
    if let Some(k) = kom_key() {
        unsafe { RegSetValueExW(k, w("Theme").as_ptr(), 0, REG_DWORD, &v as *const u32 as *const u8, 4); RegCloseKey(k); }
    }
}

fn theme_light() -> bool {
    match theme_get() {
        1 => true,
        2 => false,
        _ => {
            let (mut v, mut sz) = (0u32, 4u32);
            let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, w("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(),
                                           w("AppsUseLightTheme").as_ptr(), RRF_RT_REG_DWORD, null_mut(),
                                           &mut v as *mut u32 as *mut c_void, &mut sz) } == ERROR_SUCCESS;
            ok && v != 0
        }
    }
}

fn speed_set(v: u32) {
    if let Some(k) = kom_key() {
        unsafe { RegSetValueExW(k, w("Speed").as_ptr(), 0, REG_DWORD, &v as *const u32 as *const u8, 4); RegCloseKey(k); }
    }
}

// ---------- PuTTY ----------

fn is_file(p: &str) -> bool {
    let a = unsafe { GetFileAttributesW(w(p).as_ptr()) };
    a != INVALID_FILE_ATTRIBUTES && a & FILE_ATTRIBUTE_DIRECTORY == 0
}

/// putty.exe: saved path, PATH, Program Files
fn putty_find() -> Option<String> {
    if let Some(p) = reg_get_sz("PuttyPath").filter(|p| is_file(p)) { return Some(p); }
    let mut b = [0u16; MAX_PATH as usize];
    if unsafe { SearchPathW(null(), w("putty.exe").as_ptr(), null(), MAX_PATH, b.as_mut_ptr(), null_mut()) } != 0 {
        return Some(from_w(&b));
    }
    ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"].iter()
        .filter_map(|v| std::env::var(v).ok())
        .map(|base| format!("{base}\\PuTTY\\putty.exe"))
        .find(|p| is_file(p))
}

/// file dialog owned by a topmost window brought to the foreground (never hidden behind other windows);
/// the choice is saved in HKCU\Software\kom\PuttyPath
fn putty_choose(title: &str) -> Option<String> {
    unsafe {
        let owner = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w("STATIC").as_ptr(), w(APP_NAME).as_ptr(), WS_POPUP,
                                    0, 0, 0, 0, null_mut(), null_mut(), GetModuleHandleW(null()), null());
        if !owner.is_null() { ShowWindow(owner, SW_SHOW); SetForegroundWindow(owner); }
        let mut file = [0u16; MAX_PATH as usize];
        for (i, c) in "putty.exe".encode_utf16().enumerate() { file[i] = c; }
        let filter: Vec<u16> = "PuTTY (putty.exe)\0putty.exe\0Programs (*.exe)\0*.exe\0\0".encode_utf16().collect();
        let t = w(title);
        let mut o: OPENFILENAMEW = zeroed();
        o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = owner;
        o.lpstrFilter = filter.as_ptr();
        o.lpstrFile = file.as_mut_ptr();
        o.nMaxFile = MAX_PATH;
        o.lpstrTitle = t.as_ptr();
        o.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER;
        let ok = GetOpenFileNameW(&mut o) != 0;
        let err = if ok { 0 } else { CommDlgExtendedError() };
        if !owner.is_null() { DestroyWindow(owner); }
        if !ok {
            if err != 0 {   // 0 = cancelled by the user
                msgbox(&format!("Could not open the file dialog (error 0x{err:X})."), APP_NAME,
                       MB_OK | MB_ICONERROR | MB_TOPMOST | MB_SETFOREGROUND);
            }
            return None;
        }
        let path = from_w(&file);
        if let Some(k) = kom_key() { reg_set_sz(k, "PuttyPath", &path); RegCloseKey(k); }
        Some(path)
    }
}

fn port_ok(p: &str) -> bool {
    p.len() >= 4 && p.len() <= 6 && p[..3].eq_ignore_ascii_case("COM") && p[3..].bytes().all(|c| c.is_ascii_digit())
}

fn start_process(exe: &str, cmd: &str) -> Result<(), u32> {
    start_process_handle(exe, cmd).map(|h| unsafe { CloseHandle(h); })
}

/// starts `exe`; process handle returned (to be closed by the caller)
fn start_process_handle(exe: &str, cmd: &str) -> Result<HANDLE, u32> {
    unsafe {
        let mut si: STARTUPINFOW = zeroed();
        si.cb = size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = zeroed();
        let mut c = w(cmd);
        if CreateProcessW(w(exe).as_ptr(), c.as_mut_ptr(), null(), null(), 0, 0, null(), null(), &si, &mut pi) != 0 {
            CloseHandle(pi.hThread);
            Ok(pi.hProcess)
        } else {
            Err(GetLastError())
        }
    }
}

fn putty_open(port: &str) {
    if !port_ok(port) { return; }
    // not found: ask for it directly (file dialog), no extra question
    let Some(mut exe) = putty_find().or_else(|| putty_choose("kom — putty.exe not found: where is it?")) else { return };
    let speed = speed_get();
    for attempt in 0..2 {
        match start_process(&exe, &format!("\"{exe}\" -serial {port} -sercfg {speed},8,n,1,N")) {
            Ok(()) => { log_text(&format!("putty {port} {speed},8,n,1,N {exe}")); return; }
            Err(e) => {
                let msg = format!("PuTTY could not be started (error {e}): {exe}");
                log_text(&msg);
                // the saved/found file does not start: let the user pick putty.exe again
                if attempt == 0 {
                    match putty_choose("kom — PuTTY could not be started: choose putty.exe") { Some(p) => { exe = p; continue; } None => return }
                }
                msgbox(&msg, APP_NAME, MB_OK | MB_ICONERROR | MB_TOPMOST | MB_SETFOREGROUND);
                return;
            }
        }
    }
}

// ---------- notification popup (top right of the screen) ----------

const TOAST_W: i32 = 360;
const TOAST_PAD: i32 = 16;
const TOAST_MARGIN: i32 = 12;
const TOAST_MAX: usize = 8;
const ID_TOAST_TIMER: usize = 1;
const IDC_TOAST_PUTTY: usize = 1;   // WM_COMMAND to a toast = Open PuTTY (keyboard / automation)

struct Toast { plugged: bool, port: String, close_rc: RECT, btn_rc: RECT, hover: bool, dpi: u32 }

// UI-thread only state (windows and fonts are used from the thread that created them)
static TOASTS: [AtomicIsize; TOAST_MAX] = [const { AtomicIsize::new(0) }; TOAST_MAX];
static FONTS: [AtomicIsize; 3] = [const { AtomicIsize::new(0) }; 3];
static FONTS_DPI: AtomicU32 = AtomicU32::new(0);

fn font(i: usize) -> HFONT { FONTS[i].load(Ordering::Relaxed) as HFONT }

/// fonts of the popups at `dpi` (recreated when the DPI changes; only selected while painting)
fn toast_fonts(dpi: u32) {
    if FONTS[0].load(Ordering::Relaxed) != 0 && FONTS_DPI.load(Ordering::Relaxed) == dpi { return; }
    FONTS_DPI.store(dpi, Ordering::Relaxed);
    for (i, (h, wt)) in [(-17, FW_SEMIBOLD), (-14, FW_NORMAL), (-12, FW_NORMAL)].into_iter().enumerate() {
        let old = FONTS[i].swap(mk_font(h, wt, dpi), Ordering::Relaxed);
        if old != 0 { unsafe { DeleteObject(old as HGDIOBJ) }; }
    }
}

/// stack the popups from the top right corner of the work area
fn toast_layout() {
    unsafe {
        let mut wa: RECT = zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut RECT as *mut c_void, 0);
        let mut y = None;
        for t in &TOASTS {
            let h = t.load(Ordering::Relaxed) as HWND;
            if h.is_null() { continue; }
            let dpi = dpi_of(h);
            let yy = *y.get_or_insert(wa.top + sc(TOAST_MARGIN, dpi));
            let mut r: RECT = zeroed();
            GetWindowRect(h, &mut r);
            SetWindowPos(h, HWND_TOPMOST, wa.right - (r.right - r.left) - sc(TOAST_MARGIN, dpi), yy, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
            y = Some(yy + (r.bottom - r.top) + sc(8, dpi));
        }
    }
}

fn toast_putty(h: HWND, t: &Toast) {
    let port = t.port.clone();
    std::thread::spawn(move || unsafe {
        let co = CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);   // file dialog needs an STA
        putty_open(&port);
        if co >= 0 { CoUninitialize(); }
    });
    unsafe { DestroyWindow(h) };
}

fn rgb(r: u8, g: u8, b: u8) -> u32 { r as u32 | (g as u32) << 8 | (b as u32) << 16 }

// ---------- per-monitor DPI (manifest PerMonitorV2: sizes at 96 DPI scaled here, again on WM_DPICHANGED) ----------

fn dpi_of(h: HWND) -> u32 { kom::dpi::sane(unsafe { GetDpiForWindow(h) }) }

fn sc(v: i32, dpi: u32) -> i32 { kom::dpi::scale(v, dpi) }

/// Segoe UI, height given at 96 DPI (negative = character height)
fn mk_font(h96: i32, weight: u32, dpi: u32) -> isize {
    unsafe { CreateFontW(sc(h96, dpi), 0, 0, 0, weight as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, w("Segoe UI").as_ptr()) as isize }
}

/// WM_DPICHANGED: the window takes the rectangle suggested by Windows (lParam)
unsafe fn take_suggested_rect(h: HWND, lp: LPARAM) {
    let r = &*(lp as *const RECT);
    SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
}

// ---------- live region (screen readers announce the changes of a status text) ----------

/// IAccPropServices (oleacc), only the methods used: vtable order of oleacc.h
#[repr(C)]
struct AccPropVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    set_prop_value: usize,
    set_prop_server: usize,
    clear_props: usize,
    set_hwnd_prop: unsafe extern "system" fn(*mut c_void, HWND, u32, u32, windows_sys::core::GUID, Variant) -> i32,
    set_hwnd_prop_str: usize,
    set_hwnd_prop_server: usize,
    clear_hwnd_props: unsafe extern "system" fn(*mut c_void, HWND, u32, u32, *const windows_sys::core::GUID, i32) -> i32,
}

/// VARIANT holding a VT_I4 (24 bytes on x64)
#[repr(C)]
struct Variant { vt: u16, r1: u16, r2: u16, r3: u16, val: i64, pad: i64 }

const IID_IACCPROPSERVICES: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x6e26e776_04f0_495d_80e4_3330352e3169);
const VT_I4: u16 = 3;

/// Makes `ctl` a polite live region (UIA LiveSetting through the dynamic annotation of oleacc): screen readers
/// announce its new text when `live_changed` is called. Returns the IAccPropServices pointer to give back to
/// [`live_clear`] (0 if COM refused: the text stays readable by moving onto it).
unsafe fn live_region(ctl: HWND) -> isize {
    let mut p: *mut c_void = null_mut();
    if CoCreateInstance(&CLSID_AccPropServices, null_mut(), CLSCTX_INPROC_SERVER, &IID_IACCPROPSERVICES, &mut p) < 0 || p.is_null() { return 0; }
    let vt = &**(p as *const *const AccPropVtbl);
    let v = Variant { vt: VT_I4, r1: 0, r2: 0, r3: 0, val: Polite as i64, pad: 0 };
    if (vt.set_hwnd_prop)(p, ctl, OBJID_CLIENT as u32, CHILDID_SELF, LiveSetting_Property_GUID, v) < 0 {
        (vt.release)(p);
        return 0;
    }
    p as isize
}

/// The text of the live region `ctl` has just changed (to call after SetWindowText)
fn live_changed(ctl: HWND) {
    unsafe { NotifyWinEvent(EVENT_OBJECT_LIVEREGIONCHANGED, ctl, OBJID_CLIENT, CHILDID_SELF as i32) };
}

unsafe fn live_clear(acc: isize, ctl: HWND) {
    let p = acc as *mut c_void;
    if p.is_null() { return; }
    let vt = &**(p as *const *const AccPropVtbl);
    let props = [LiveSetting_Property_GUID];
    (vt.clear_hwnd_props)(p, ctl, OBJID_CLIENT as u32, CHILDID_SELF, props.as_ptr(), 1);
    (vt.release)(p);
}

fn text_out(dc: HDC, x: i32, y: i32, s: &str) {
    let v: Vec<u16> = s.encode_utf16().collect();
    unsafe { TextOutW(dc, x, y, v.as_ptr(), v.len() as i32) };
}

fn draw_center(dc: HDC, s: &str, rc: &mut RECT) {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    unsafe { DrawTextW(dc, v.as_mut_ptr(), v.len() as i32, rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE) };
}

unsafe fn toast_paint(h: HWND, t: &mut Toast) {
    let mut ps: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(h, &mut ps);
    let mut rc: RECT = zeroed();
    GetClientRect(h, &mut rc);
    let s = |v: i32| sc(v, t.dpi);
    let pad = s(TOAST_PAD);
    // palette: dark (default) or light, contrast >= 4.5:1 for every text
    let light = theme_light();
    let (c_bg, c_edge, c_title, c_dim, c_close) = if light {
        (rgb(250, 250, 250), rgb(196, 200, 204), rgb(24, 26, 28), rgb(86, 92, 98), rgb(60, 64, 68))
    } else {
        (rgb(32, 36, 40), rgb(70, 76, 82), rgb(255, 255, 255), rgb(160, 166, 172), rgb(200, 204, 208))
    };
    let bg = CreateSolidBrush(c_bg); FillRect(dc, &rc, bg); DeleteObject(bg);
    let edge = CreateSolidBrush(c_edge); FrameRect(dc, &rc, edge); DeleteObject(edge);
    SetBkMode(dc, TRANSPARENT as i32);

    // status dot: green = plugged in, grey = unplugged
    let dot = CreateSolidBrush(match (t.plugged, light) {
        (true, false) => rgb(60, 200, 110), (true, true) => rgb(22, 140, 70),
        (false, false) => rgb(150, 150, 150), (false, true) => rgb(120, 120, 120) });
    let ob = SelectObject(dc, dot);
    let op = SelectObject(dc, GetStockObject(NULL_PEN));
    Ellipse(dc, pad, pad + s(5), pad + s(11), pad + s(16));
    SelectObject(dc, ob); SelectObject(dc, op); DeleteObject(dot);

    let (x, mut y) = (pad + s(20), pad);
    SelectObject(dc, font(0)); SetTextColor(dc, c_title);
    text_out(dc, x, y, &format!("{} {}", t.port, if t.plugged { "plugged in" } else { "unplugged" }));

    SelectObject(dc, font(2)); SetTextColor(dc, c_dim);
    text_out(dc, rc.right - pad - s(46), y + s(3), "kom");
    // kom icon (variant readable on light and dark backgrounds) left of the name, loaded once per size
    static TOAST_ICON: AtomicIsize = AtomicIsize::new(0);
    static TOAST_ICON_SZ: AtomicU32 = AtomicU32::new(0);
    let isz = s(16);
    if TOAST_ICON_SZ.swap(isz as u32, Ordering::Relaxed) != isz as u32 {
        let old = TOAST_ICON.swap(app_icon(isz) as isize, Ordering::Relaxed);
        if old != 0 { DestroyIcon(old as HICON); }
    }
    let ic = TOAST_ICON.load(Ordering::Relaxed) as HICON;
    if !ic.is_null() { DrawIconEx(dc, rc.right - pad - s(66), y + s(2), ic, isz, isz, 0, null_mut(), DI_NORMAL); }
    t.close_rc = RECT { left: rc.right - pad - s(14), top: y, right: rc.right - pad + s(2), bottom: y + s(18) };
    SelectObject(dc, font(1)); SetTextColor(dc, c_close);
    draw_center(dc, "\u{2715}", &mut t.close_rc);

    if t.plugged {
        y += s(30);
        SetTextColor(dc, c_dim);
        text_out(dc, x, y, "Copied to the clipboard");
        y += s(32);
        t.btn_rc = RECT { left: x, top: y, right: rc.right - pad, bottom: y + s(32) };
        let bb = CreateSolidBrush(if t.hover { rgb(30, 140, 230) } else { rgb(0, 120, 212) });
        FillRect(dc, &t.btn_rc, bb); DeleteObject(bb);
        SetTextColor(dc, rgb(255, 255, 255));
        draw_center(dc, &format!("Open PuTTY on {}  ({},8,n,1,N)", t.port, speed_get()), &mut t.btn_rc);
    }
    EndPaint(h, &ps);
}

fn in_rect(r: &RECT, x: i32, y: i32) -> bool { x >= r.left && x < r.right && y >= r.top && y < r.bottom }

unsafe extern "system" fn toast_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let tp = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Toast;
    let t = tp.as_mut();
    let (px, py) = ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
    match m {
        WM_PAINT => if let Some(t) = t { toast_paint(h, t); return 0; },
        WM_TIMER => { if wp == ID_TOAST_TIMER { DestroyWindow(h); } return 0; }
        WM_MOUSEMOVE => {
            // the popup stays while the mouse is over it
            KillTimer(h, ID_TOAST_TIMER);
            let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
            let mut hand = false;
            if let Some(t) = t {
                let hv = t.plugged && in_rect(&t.btn_rc, px, py);
                if hv != t.hover { t.hover = hv; InvalidateRect(h, null(), 0); }
                hand = hv || in_rect(&t.close_rc, px, py);
            }
            SetCursor(LoadCursorW(null_mut(), if hand { IDC_HAND } else { IDC_ARROW }));
            return 0;
        }
        WM_MOUSELEAVE => {
            if let Some(t) = t { t.hover = false; InvalidateRect(h, null(), 0); SetTimer(h, ID_TOAST_TIMER, if t.plugged { 8000 } else { 4000 }, None); }
            return 0;
        }
        WM_LBUTTONUP => {
            if let Some(t) = t {
                if t.plugged && in_rect(&t.btn_rc, px, py) { toast_putty(h, t); }
                else if in_rect(&t.close_rc, px, py) { DestroyWindow(h); }
            }
            return 0;
        }
        WM_RBUTTONUP => { DestroyWindow(h); return 0; }
        WM_COMMAND => { if let Some(t) = t { if t.plugged && (wp & 0xffff) == IDC_TOAST_PUTTY { toast_putty(h, t); } } return 0; }
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_DPICHANGED => {
            if let Some(t) = t { t.dpi = kom::dpi::from_wparam(wp); toast_fonts(t.dpi); }
            take_suggested_rect(h, lp);
            toast_layout();
            InvalidateRect(h, null(), 1);
            return 0;
        }
        WM_DESTROY => {
            for s in &TOASTS { let _ = s.compare_exchange(h as isize, 0, Ordering::Relaxed, Ordering::Relaxed); }
            if !tp.is_null() { drop(Box::from_raw(tp)); SetWindowLongPtrW(h, GWLP_USERDATA, 0); }
            toast_layout();
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(h, m, wp, lp)
}

/// show a notification popup at the top right (does not take the focus)
fn toast(plugged: bool, p: &Port) {
    static REG: AtomicBool = AtomicBool::new(false);
    unsafe {
        let inst = GetModuleHandleW(null());
        let cls = w("kom_toast");
        if !REG.swap(true, Ordering::Relaxed) {
            let mut wc: WNDCLASSW = zeroed();
            wc.style = CS_DROPSHADOW;
            wc.lpfnWndProc = Some(toast_proc);
            wc.hInstance = inst;
            wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            wc.lpszClassName = cls.as_ptr();
            RegisterClassW(&wc);
        }
        let free_slot = || TOASTS.iter().position(|s| s.load(Ordering::Relaxed) == 0);
        let slot = match free_slot() {
            Some(s) => s,
            None => { DestroyWindow(TOASTS[0].load(Ordering::Relaxed) as HWND); free_slot().unwrap_or(0) }
        };
        let hgt = if plugged { 128 } else { 52 };
        let h = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, cls.as_ptr(), w(APP_NAME).as_ptr(), WS_POPUP,
                                0, 0, TOAST_W, hgt, null_mut(), null_mut(), inst, null());
        if h.is_null() { return; }
        // created at 96 DPI on the primary monitor (where the popups are stacked), then sized for its DPI
        let dpi = dpi_of(h);
        toast_fonts(dpi);
        SetWindowPos(h, null_mut(), 0, 0, sc(TOAST_W, dpi), sc(hgt, dpi), SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        let t = Box::new(Toast { plugged, port: p.port.clone(), close_rc: zeroed(), btn_rc: zeroed(), hover: false, dpi });
        SetWindowLongPtrW(h, GWLP_USERDATA, Box::into_raw(t) as isize);
        let corner: u32 = 2;   // DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND (Windows 11; ignored before)
        DwmSetWindowAttribute(h, 33, &corner as *const u32 as *const c_void, 4);
        TOASTS[slot].store(h as isize, Ordering::Relaxed);
        toast_layout();
        ShowWindow(h, SW_SHOWNOACTIVATE);
        SetTimer(h, ID_TOAST_TIMER, if plugged { 20000 } else { 6000 }, None);
    }
}

// ---------- change detection ----------

fn set_tip(nid: &mut NOTIFYICONDATAW, tip: &str) {
    nid.szTip = [0; 128];
    for (i, c) in tip.encode_utf16().take(127).enumerate() { nid.szTip[i] = c; }
}

/// tray icon data (raw handles inside: only used from the UI thread, the Mutex is for safe static access)
struct Nid(NOTIFYICONDATAW);
unsafe impl Send for Nid {}
static NID: Mutex<Option<Nid>> = Mutex::new(None);

fn tray(op: NOTIFY_ICON_MESSAGE, flags: Option<NOTIFY_ICON_DATA_FLAGS>, tip: Option<&str>) {
    let mut g = NID.lock().unwrap();
    if let Some(Nid(nid)) = g.as_mut() {
        if let Some(f) = flags { nid.uFlags = f; }
        if let Some(t) = tip { set_tip(nid, t); }
        unsafe { Shell_NotifyIconW(op, nid) };
    }
}

/// Tray icon shown (HICON) and its (resource, px) choice, packed as resource << 16 | px.
static TRAY_ICON: AtomicIsize = AtomicIsize::new(0);
static TRAY_KEY: AtomicU32 = AtomicU32::new(0);

/// Notification area icon for the taskbar colour (SystemUsesLightTheme) at the small icon size of the system
/// DPI (src/trayicon.rs); null if the resources are missing. Owned by the caller.
fn tray_icon_load(res: u16, px: i32) -> HICON {
    unsafe {
        let h = LoadImageW(GetModuleHandleW(null()), res as usize as PCWSTR, IMAGE_ICON, px, px, LR_DEFAULTCOLOR) as HICON;
        if h.is_null() { app_icon(px) } else { h }
    }
}

fn tray_choice() -> (u16, i32) {
    let (mut v, mut sz) = (0u32, 4u32);
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, w("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(),
                                   w("SystemUsesLightTheme").as_ptr(), RRF_RT_REG_DWORD, null_mut(),
                                   &mut v as *mut u32 as *mut c_void, &mut sz) } == ERROR_SUCCESS;
    let dpi = unsafe { GetDpiForSystem() };
    let metric = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) };
    trayicon::choice(ok.then_some(v), metric, dpi)
}

/// Loads the tray icon if the taskbar colour or the small icon size changed (or `force`), stores it in the icon
/// data; `modify` = also NIM_MODIFY (icon already added). The previous icon is destroyed once replaced.
fn tray_icon_update(force: bool, modify: bool) {
    let (res, px) = tray_choice();
    let key = (res as u32) << 16 | px as u32;
    if !force && TRAY_KEY.load(Ordering::Relaxed) == key && TRAY_ICON.load(Ordering::Relaxed) != 0 { return; }
    let mut h = tray_icon_load(res, px);
    if h.is_null() { h = unsafe { LoadIconW(null_mut(), IDI_INFORMATION) }; }
    {
        let mut g = NID.lock().unwrap();
        if let Some(Nid(nid)) = g.as_mut() { nid.hIcon = h; }
    }
    if modify { tray(NIM_MODIFY, Some(NIF_ICON), None); }
    TRAY_KEY.store(key, Ordering::Relaxed);
    let old = TRAY_ICON.swap(h as isize, Ordering::Relaxed);
    if old != 0 && old != h as isize { unsafe { DestroyIcon(old as HICON) }; }
    log_text(&format!("tray icon: resource {res}, {px} px"));
}

fn refresh(hwnd: HWND) {
    let now = enum_ports();
    let prev = std::mem::replace(&mut *PORTS.lock().unwrap(), now.clone());
    let added: Vec<&Port> = now.iter().filter(|p| find(&prev, &p.port).is_none()).collect();
    let removed: Vec<&Port> = prev.iter().filter(|p| find(&now, &p.port).is_none()).collect();
    for p in &added { log_text(&format!("plugged {} {}", p.port, p.name)); }
    for p in &removed { log_text(&format!("unplugged {} {}", p.port, p.name)); }

    // icon tooltip = ports present
    let mut tip = format!("{APP_NAME} :");
    if now.is_empty() { tip.push_str(" no port"); }
    for p in &now { if tip.len() + 8 < 127 { tip.push(' '); tip.push_str(&p.port); } }
    tray(NIM_MODIFY, Some(NIF_TIP), Some(&tip));

    if let Some(first) = added.first() { clipboard(hwnd, &first.port); }
    for p in &added { toast(true, p); }
    for p in &removed { toast(false, p); }
}

// ---------- migration from the former name "kcom" (versions <= 1.3.0) ----------

fn migrate_from_kcom() {
    unsafe {
        if let Some(o) = reg_open("Software\\kcom", KEY_READ) {
            let mut n: HKEY = null_mut();
            if RegCreateKeyExW(HKEY_CURRENT_USER, w("Software\\kom").as_ptr(), 0, null(), 0, KEY_ALL_ACCESS, null(), &mut n, null_mut()) == ERROR_SUCCESS {
                RegCopyTreeW(o, null(), n);
                RegCloseKey(n);
            }
            RegCloseKey(o);
            RegDeleteTreeW(HKEY_CURRENT_USER, w("Software\\kcom").as_ptr());
        }
        if let Some(r) = reg_open(RUN_KEY, KEY_READ | KEY_SET_VALUE) {
            let mut ty = 0u32;
            if RegQueryValueExW(r, w("kcom").as_ptr(), null(), &mut ty, null_mut(), null_mut()) == ERROR_SUCCESS && ty == REG_SZ {
                reg_set_sz(r, "kom", &format!("\"{}\"", exe_path()));
                RegDeleteValueW(r, w("kcom").as_ptr());
            }
            RegCloseKey(r);
        }
    }
}

// ---------- updates (logic without Windows calls: src/update.rs) ----------

/// GitHub repository "owner/repo"; empty string if none (or invalid)
fn update_repo() -> String {
    let r = std::env::var("KOM_UPDATE_REPO").ok().filter(|s| !s.is_empty())
        .or_else(|| reg_get_sz("UpdateRepo").filter(|s| !s.is_empty()).map(|r| upd::current_repo(&r)))
        .unwrap_or_else(|| UPDATE_REPO_DEFAULT.to_string());
    if repo_ok(&r) { r } else { String::new() }
}

/// GET https -> (HTTP status, body); status 0 on network error or body larger than `limit`.
/// `progress` receives the number of bytes read so far. WinHTTP follows the redirections of GitHub (https only).
fn http_get(url: &str, limit: usize, progress: Option<&dyn Fn(usize)>) -> (u32, Vec<u8>) {
    unsafe {
        let wurl = w(url);
        let mut host = [0u16; 256];
        let mut path = [0u16; 2048];
        let mut u: URL_COMPONENTS = zeroed();
        u.dwStructSize = size_of::<URL_COMPONENTS>() as u32;
        u.lpszHostName = host.as_mut_ptr(); u.dwHostNameLength = 256;
        u.lpszUrlPath = path.as_mut_ptr(); u.dwUrlPathLength = 2048;
        if !url.starts_with("https://") || WinHttpCrackUrl(wurl.as_ptr(), 0, 0, &mut u) == 0 { return (0, Vec::new()); }
        let ua = w(&format!("kom/{VERSION}"));
        let s = WinHttpOpen(ua.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0);
        let c = if s.is_null() { null_mut() } else { WinHttpConnect(s, host.as_ptr(), u.nPort, 0) };
        let r = if c.is_null() { null_mut() } else { WinHttpOpenRequest(c, w("GET").as_ptr(), path.as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE) };
        let mut code = 0u32;
        let mut body = Vec::new();
        if !r.is_null() {
            WinHttpSetTimeouts(r, 5000, 5000, 15000, 60000);
            if WinHttpSendRequest(r, null(), 0, null(), 0, 0, 0) != 0 && WinHttpReceiveResponse(r, null_mut()) != 0 {
                let (mut sc, mut scl) = (0u32, 4u32);
                WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), &mut sc as *mut u32 as *mut c_void, &mut scl, null_mut());
                let mut ok = true;
                loop {
                    let mut got = 0u32;
                    if WinHttpQueryDataAvailable(r, &mut got) == 0 { ok = false; break; }
                    if got == 0 { break; }
                    if body.len() + got as usize > limit { ok = false; break; }
                    let n = body.len();
                    body.resize(n + got as usize, 0);
                    if WinHttpReadData(r, body[n..].as_mut_ptr() as *mut c_void, got, &mut got) == 0 { ok = false; break; }
                    body.truncate(n + got as usize);
                    if let Some(p) = progress { p(body.len()); }
                }
                if ok { code = sc; } else { body.clear(); }
            }
            WinHttpCloseHandle(r);
        }
        if !c.is_null() { WinHttpCloseHandle(c); }
        if !s.is_null() { WinHttpCloseHandle(s); }
        (code, body)
    }
}

/// Latest release of `repo` (GitHub API), checked by `kom::update::parse_release`.
fn fetch_release(repo: &str, fr: bool) -> Result<upd::Release, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let (code, body) = http_get(&url, 4 << 20, None);
    if code != 200 { return Err(format!("{url} : HTTP {code}")); }
    let v: serde_json::Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    upd::parse_release(&v, repo).ok_or_else(|| if fr { "réponse GitHub inattendue".into() } else { "unexpected GitHub reply".into() })
}

/// Downloads SHA256SUMS then kom.exe of `rel`, checks the SHA-256 and writes `<kom.exe>.new`.
fn download_new(rel: &upd::Release, fr: bool, progress: &dyn Fn(usize)) -> Result<(), String> {
    let (exe_a, sums_a) = upd::installable(rel, VERSION).map_err(|r| not_ready_text(r, fr, &rel.version))?;
    let (c1, sums) = http_get(&sums_a.url, 1 << 20, None);
    if c1 != 200 { return Err(format!("{} : HTTP {c1}", sums_a.url)); }
    let (c2, exe) = http_get(&exe_a.url, upd::MAX_EXE, Some(progress));
    if c2 != 200 { return Err(format!("{} : HTTP {c2}", exe_a.url)); }
    upd::verify_exe(&exe, &String::from_utf8_lossy(&sums)).map_err(|e| {
        if let upd::Check::Mismatch { got, want } = &e { log_text(&format!("update {}: SHA-256 {got}, SHA256SUMS {want}", rel.version)); }
        e.text(fr)
    })?;
    let np = format!("{}.new", exe_path());
    if let Err(e) = std::fs::write(&np, &exe) {
        let _ = std::fs::remove_file(&np);
        return Err(if fr { format!("Écriture impossible : {np} ({e} ; dossier protégé ? placez kom.exe dans un dossier de l'utilisateur)") }
                   else { format!("Cannot write: {np} ({e}; protected folder? put kom.exe in a user folder)") });
    }
    log_text(&format!("update {} downloaded, SHA-256 checked against SHA256SUMS", rel.version));
    Ok(())
}

fn not_ready_text(r: upd::NotReady, fr: bool, v: &str) -> String {
    let k = match r { upd::NotReady::UpToDate => T::UpToDate, upd::NotReady::NoExe => T::NoExe, upd::NotReady::NoSums => T::NoSums };
    upd::fill(upd::tr(fr, k), v, VERSION, "", "")
}

/// Consent (HKCU\Software\kom\CheckAtStartup): absent = not asked yet, 1 = automatic, 0 = button only.
fn consent_get() -> upd::Consent { upd::consent(reg_get_dword("CheckAtStartup")) }

fn startup_check_set(on: bool) {
    let v: u32 = on as u32;
    if let Some(k) = kom_key() {
        unsafe { RegSetValueExW(k, w("CheckAtStartup").as_ptr(), 0, REG_DWORD, &v as *const u32 as *const u8, 4); RegCloseKey(k); }
    }
    log_text(&format!("automatic update check {}", if on { "on" } else { "off" }));
}

fn now_unix() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) }

/// last successful check (HKCU\Software\kom\LastCheck, REG_SZ, Unix seconds)
fn last_check_get() -> Option<i64> { reg_get_sz("LastCheck").and_then(|s| s.trim().parse().ok()) }

fn last_check_set(t: i64) {
    if let Some(k) = kom_key() { reg_set_sz(k, "LastCheck", &t.to_string()); unsafe { RegCloseKey(k) }; }
}

/// Unix seconds -> "YYYY-MM-DD HH:MM", local time
fn local_time(unix: i64) -> String {
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let v = (unix.max(0) as u64 + 11_644_473_600) * 10_000_000;
    let ft = FILETIME { dwLowDateTime: v as u32, dwHighDateTime: (v >> 32) as u32 };
    unsafe {
        let (mut st, mut lt): (SYSTEMTIME, SYSTEMTIME) = (zeroed(), zeroed());
        if FileTimeToSystemTime(&ft, &mut st) == 0 { return String::new(); }
        if SystemTimeToTzSpecificLocalTime(null(), &st, &mut lt) == 0 { lt = st; }
        format!("{:04}-{:02}-{:02} {:02}:{:02}", lt.wYear, lt.wMonth, lt.wDay, lt.wHour, lt.wMinute)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Step { Idle, Checking, Downloading, Installing }

struct Upd { release: Option<upd::Release>, step: Step, err: Option<String>, got: usize, total: usize, told: String }

static UPD: Mutex<Upd> = Mutex::new(Upd { release: None, step: Step::Idle, err: None, got: 0, total: 0, told: String::new() });

fn upd_set(f: impl FnOnce(&mut Upd)) { if let Ok(mut s) = UPD.lock() { f(&mut s); } }

/// tells the UI thread that the update state changed (the Updates window refreshes itself)
fn upd_notify() { unsafe { PostMessageW(MAIN_WND.load(Ordering::Relaxed) as HWND, WM_UPD_STATE, 0, 0) }; }

/// Looks for the latest version. `explicit` = asked by the user (button, menu); otherwise automatic check (allowed
/// by the consent): a newer version is then offered once in a message box.
fn update_check(explicit: bool) {
    let repo = update_repo();
    if repo.is_empty() {
        upd_set(|s| s.err = Some(upd::tr(lang_fr(), T::NoSource).into()));
        upd_notify();
        return;
    }
    if UPD_BUSY.swap(true, Ordering::SeqCst) { return; }
    upd_set(|s| { s.step = Step::Checking; s.err = None; });
    upd_notify();
    std::thread::spawn(move || {
        let fr = lang_fr();
        let r = fetch_release(&repo, fr);
        let mut offer = None;
        upd_set(|s| {
            s.step = Step::Idle;
            match r {
                Ok(rel) => {
                    last_check_set(now_unix());
                    log_text(&format!("update check: latest {} (installed {VERSION})", rel.version));
                    if upd::newer(&rel.version, VERSION) && s.told != rel.version {
                        s.told = rel.version.clone();
                        offer = Some(rel.version.clone());
                    }
                    s.release = Some(rel);
                }
                Err(e) => {
                    log_text(&format!("update check failed: {e}"));
                    s.err = Some(upd::fill(upd::tr(fr, T::CheckFailed), "", VERSION, "", &e));
                }
            }
        });
        UPD_BUSY.store(false, Ordering::SeqCst);
        upd_notify();
        if let Some(v) = offer.filter(|_| !explicit && UPD_WND.load(Ordering::Relaxed) == 0) {
            let msg = upd::fill(upd::tr(fr, T::FoundText), &v, VERSION, "", "");
            if msgbox_kom(&msg, upd::tr(fr, T::ConsentTitle), MB_YESNO | MB_TOPMOST | MB_SETFOREGROUND) == IDYES {
                unsafe { PostMessageW(MAIN_WND.load(Ordering::Relaxed) as HWND, WM_OPEN_UPDATE, 0, 0) };
            }
        }
    });
}

/// "Download and install": SHA256SUMS + kom.exe, SHA-256 checked, then WM_UPD_READY (replacement + restart).
fn update_install() {
    let Some(rel) = UPD.lock().ok().and_then(|s| s.release.clone()) else { return };
    if upd::installable(&rel, VERSION).is_err() || UPD_BUSY.swap(true, Ordering::SeqCst) { return; }
    let total = rel.asset(upd::EXE_ASSET).map(|a| a.size as usize).unwrap_or(0);
    upd_set(|s| { s.step = Step::Downloading; s.err = None; s.got = 0; s.total = total; });
    upd_notify();
    std::thread::spawn(move || {
        let fr = lang_fr();
        let last = std::sync::atomic::AtomicUsize::new(0);
        let progress = |n: usize| {
            upd_set(|s| s.got = n);
            if n - last.load(Ordering::Relaxed) >= 128 << 10 { last.store(n, Ordering::Relaxed); upd_notify(); }
        };
        match download_new(&rel, fr, &progress) {
            Ok(()) => {
                upd_set(|s| s.step = Step::Installing);
                upd_notify();
                unsafe { PostMessageW(MAIN_WND.load(Ordering::Relaxed) as HWND, WM_UPD_READY, 0, 0) };   // UPD_BUSY stays set
            }
            Err(e) => {
                log_text(&format!("update {} refused: {e}", rel.version));
                upd_set(|s| { s.step = Step::Idle; s.err = Some(e); });
                UPD_BUSY.store(false, Ordering::SeqCst);
                upd_notify();
            }
        }
    });
}

/// First start without an answer: ask before any request (no network access until the user answers).
fn ask_consent() {
    std::thread::spawn(|| {
        let fr = lang_fr();
        let yes = msgbox_kom(upd::tr(fr, T::ConsentText), upd::tr(fr, T::ConsentTitle), MB_YESNO | MB_TOPMOST | MB_SETFOREGROUND) == IDYES;
        startup_check_set(yes);
        upd_notify();
        if yes { update_check(false); }
    });
}

/// automatic check if allowed and due (at startup, then every hour: due after 24 h)
fn auto_check() {
    if !UPD_BUSY.load(Ordering::SeqCst) && upd::auto_due(consent_get(), last_check_get(), now_unix()) { update_check(false); }
}

fn mv(from: &str, to: &str, replace: bool) -> bool {
    unsafe { MoveFileExW(w(from).as_ptr(), w(to).as_ptr(), if replace { MOVEFILE_REPLACE_EXISTING } else { 0 }) != 0 }
}

/// a few tries: a file just released by a terminated process can stay locked for a moment
fn mv_retry(from: &str, to: &str, replace: bool) -> bool {
    (0..15).any(|i| { if i > 0 { unsafe { Sleep(200) }; } mv(from, to, replace) })
}

/// Event signalled by the new instance once its window and icon are up (restart after an update).
const UPDATE_OK_EVENT: &str = "Local\\kom-update-ok";

/// swap: kom.exe -> kom.exe.old, kom.exe.new -> kom.exe, start the new one with --updated and wait (10 s) until it
/// says it is up; otherwise it is stopped, the files are put back and the single-instance mutex is taken again.
fn update_swap() -> Result<(), String> {
    let cur = exe_path();
    let (old, nw) = (format!("{cur}.old"), format!("{cur}.new"));
    let _ = std::fs::remove_file(&old);
    if !mv(&cur, &old, true) { let _ = std::fs::remove_file(&nw); return Err("kom.exe -> kom.exe.old".into()); }
    if !mv(&nw, &cur, true) { mv(&old, &cur, false); let _ = std::fs::remove_file(&nw); return Err("kom.exe.new -> kom.exe".into()); }
    let put_back = || {
        if mv_retry(&cur, &nw, true) { let _ = std::fs::remove_file(&nw); }
        mv_retry(&old, &cur, true);
    };
    unsafe {
        let ev = CreateEventW(null(), 1, 0, w(UPDATE_OK_EVENT).as_ptr());
        if ev.is_null() { put_back(); return Err(format!("CreateEvent {}", GetLastError())); }
        ResetEvent(ev);
        let mtx = MUTEX.load(Ordering::Relaxed) as HANDLE;
        ReleaseMutex(mtx);
        let res = match start_process_handle(&cur, &format!("\"{cur}\" --updated")) {
            Err(e) => Err(format!("CreateProcess {e}")),
            Ok(ph) => {
                let hs = [ev, ph];
                let r = WaitForMultipleObjects(2, hs.as_ptr(), 0, 10_000);
                let res = if r == WAIT_OBJECT_0 {
                    Ok(())
                } else {
                    if r != WAIT_OBJECT_0 + 1 { TerminateProcess(ph, 1); }
                    WaitForSingleObject(ph, 5000);
                    let mut code = 0u32;
                    GetExitCodeProcess(ph, &mut code);
                    Err(if r == WAIT_OBJECT_0 + 1 { format!("exit code {code}") } else { "no answer within 10 s".to_string() })
                };
                CloseHandle(ph);
                res
            }
        };
        CloseHandle(ev);
        if res.is_err() {
            put_back();
            WaitForSingleObject(mtx, 3000);   // abandoned by the stopped instance, or free
        }
        res
    }
}

/// new instance after an update: tell the old one that it is up
fn signal_update_ok() {
    unsafe {
        let ev = OpenEventW(EVENT_MODIFY_STATE, 0, w(UPDATE_OK_EVENT).as_ptr());
        if !ev.is_null() { SetEvent(ev); CloseHandle(ev); }
    }
}

// ---------- Updates window ----------

const IDC_INFO_L: i32 = 220;   // 220..222 labels, 223..225 values
const IDC_AUTO: i32 = 203;
const IDC_PRIV: i32 = 204;
const IDC_NOTES_L: i32 = 205;
const IDC_NOTES: i32 = 206;
const IDC_STATUS: i32 = 207;
const IDC_CHECK: i32 = 210;
const IDC_INSTALL: i32 = 211;
const IDC_PAGE: i32 = 212;
const IDC_CLOSE: i32 = IDCANCEL;   // Esc = Close
const SS_NOPREFIX: u32 = 0x80;   // static: "&" shown as is
const UW_CW: i32 = 600;
const UW_CH: i32 = 560;

static UPD_WND: AtomicIsize = AtomicIsize::new(0);
static UW_LIGHT: AtomicBool = AtomicBool::new(false);
static UW_ERR: AtomicBool = AtomicBool::new(false);
static UW_FOCUS: AtomicIsize = AtomicIsize::new(0);
/// button that started the running action: gets the focus back when it is enabled again
static UW_LAST: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
static UW_BOLD: AtomicBool = AtomicBool::new(false);
static UW_BRUSH: [AtomicIsize; 2] = [const { AtomicIsize::new(0) }; 2];   // window, notes
static UW_FONTS: [AtomicIsize; 4] = [const { AtomicIsize::new(0) }; 4];   // title, body, bold, small
static UW_DPI: AtomicU32 = AtomicU32::new(0);
/// IAccPropServices of the status line (live region), released when the window closes
static UW_ACC: AtomicIsize = AtomicIsize::new(0);
/// last text announced by the status line (see upd::live_key)
static UW_LIVE: Mutex<String> = Mutex::new(String::new());

/// layout of the Updates window at 96 DPI: control id, x, y, width, height, font (0 title, 1 body, 2 bold, 3 small)
const UW_LAYOUT: [(i32, i32, i32, i32, i32, usize); 16] = [
    (200, 20, 14, 560, 30, 0),
    (IDC_INFO_L, 20, 54, 180, 22, 2), (IDC_INFO_L + 3, 204, 54, 376, 22, 1),
    (IDC_INFO_L + 1, 20, 78, 180, 22, 2), (IDC_INFO_L + 4, 204, 78, 376, 22, 1),
    (IDC_INFO_L + 2, 20, 102, 180, 22, 2), (IDC_INFO_L + 5, 204, 102, 376, 22, 1),
    (IDC_AUTO, 20, 134, 560, 24, 1),
    (IDC_PRIV, 42, 160, 538, 56, 3),
    (IDC_NOTES_L, 20, 222, 560, 22, 2),
    (IDC_NOTES, 20, 246, 560, 168, 1),
    (IDC_STATUS, 20, 422, 560, 84, 1),
    (IDC_CHECK, 20, 514, 158, 34, 1),
    (IDC_INSTALL, 186, 514, 196, 34, 2),
    (IDC_PAGE, 390, 514, 110, 34, 1),
    (IDC_CLOSE, 508, 514, 72, 34, 1),
];
static UW_NOTES: Mutex<String> = Mutex::new(String::new());

/// colors of the Updates window, contrast >= 4.5:1 for every text on its background
struct Pal { bg: u32, notes: u32, text: u32, dim: u32, edge: u32, btn: u32, btn_dn: u32, btn_off: u32, accent: u32, accent_dn: u32, err: u32 }

fn pal() -> Pal {
    if UW_LIGHT.load(Ordering::Relaxed) {
        Pal { bg: rgb(250, 250, 250), notes: rgb(255, 255, 255), text: rgb(24, 26, 28), dim: rgb(80, 86, 92), edge: rgb(140, 146, 152),
              btn: rgb(232, 234, 236), btn_dn: rgb(140, 146, 152), btn_off: rgb(110, 116, 122), accent: rgb(0, 95, 184), accent_dn: rgb(0, 72, 140), err: rgb(176, 0, 32) }
    } else {
        Pal { bg: rgb(32, 36, 40), notes: rgb(22, 25, 28), text: rgb(240, 242, 244), dim: rgb(176, 182, 188), edge: rgb(110, 116, 122),
              btn: rgb(52, 58, 64), btn_dn: rgb(90, 96, 102), btn_off: rgb(150, 156, 162), accent: rgb(0, 120, 212), accent_dn: rgb(0, 95, 184), err: rgb(255, 128, 128) }
    }
}

fn uw_font(i: usize) -> HFONT { UW_FONTS[i].load(Ordering::Relaxed) as HFONT }

fn uw_theme(h: HWND) {
    unsafe {
        use windows_sys::Win32::UI::Controls::SetWindowTheme;
        let light = theme_light();
        UW_LIGHT.store(light, Ordering::Relaxed);
        let p = pal();
        for (i, c) in [p.bg, p.notes].into_iter().enumerate() {
            let old = UW_BRUSH[i].swap(CreateSolidBrush(c) as isize, Ordering::Relaxed);
            if old != 0 { DeleteObject(old as HGDIOBJ); }
        }
        let dark: u32 = (!light) as u32;   // DWMWA_USE_IMMERSIVE_DARK_MODE (Windows 10 20H1+; ignored before)
        DwmSetWindowAttribute(h, 20, &dark as *const u32 as *const c_void, 4);
        // dark: classic check box (its text then follows WM_CTLCOLORSTATIC), dark scroll bar of the notes
        let cb = GetDlgItem(h, IDC_AUTO);
        let ed = GetDlgItem(h, IDC_NOTES);
        if light { SetWindowTheme(cb, null(), null()); SetWindowTheme(ed, null(), null()); }
        else { SetWindowTheme(cb, w("").as_ptr(), w("").as_ptr()); SetWindowTheme(ed, w("DarkMode_Explorer").as_ptr(), null()); }
        InvalidateRect(h, null(), 1);
        RedrawWindow(h, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME);
    }
}

fn set_text(h: HWND, id: i32, s: &str) {
    unsafe {
        let c = GetDlgItem(h, id);
        let mut b = [0u16; 2048];
        let n = GetWindowTextW(c, b.as_mut_ptr(), b.len() as i32) as usize;
        if String::from_utf16_lossy(&b[..n]) != s { SetWindowTextW(c, w(s).as_ptr()); }   // no flicker, no needless screen reader event
    }
}

fn enable(h: HWND, id: i32, on: bool) {
    unsafe {
        let c = GetDlgItem(h, id);
        if (IsWindowEnabled(c) != 0) != on {
            if !on && GetFocus() == c {   // keep the focus inside the window, on the next control
                let n = GetNextDlgTabItem(h, c, 0);
                SetFocus(if n.is_null() || n == c { GetDlgItem(h, IDC_CLOSE) } else { n });
            }
            EnableWindow(c, on as i32);
        }
    }
}

/// fills the window from the shared state
fn uw_refresh(h: HWND) {
    let fr = lang_fr();
    let repo = update_repo();
    let (rel, step, err, got, total) = match UPD.lock() {
        Ok(s) => (s.release.clone(), s.step, s.err.clone(), s.got, s.total),
        Err(_) => return,
    };
    let busy = UPD_BUSY.load(Ordering::SeqCst);
    set_text(h, IDC_INFO_L + 3, VERSION);
    set_text(h, IDC_INFO_L + 4, &match &rel {
        Some(r) if r.published.is_empty() => r.version.clone(),
        Some(r) => upd::fill(upd::tr(fr, T::Released), &r.version, VERSION, &r.published, ""),
        None => upd::tr(fr, T::Unknown).to_string(),
    });
    set_text(h, IDC_INFO_L + 5, &last_check_get().map(local_time).unwrap_or_else(|| upd::tr(fr, T::Never).into()));
    let auto = consent_get() == upd::Consent::Auto;
    unsafe { SendMessageW(GetDlgItem(h, IDC_AUTO), BM_SETCHECK, if auto { BST_CHECKED } else { BST_UNCHECKED } as usize, 0) };
    let notes = match &rel {
        Some(r) => { let n = upd::notes_text(&r.notes); if n.is_empty() { upd::tr(fr, T::NoNotes).into() } else { n } }
        None => String::new(),
    };
    if let Ok(mut last) = UW_NOTES.lock() {
        if *last != notes { set_text(h, IDC_NOTES, &notes); *last = notes; }
    }
    let ready = rel.as_ref().map(|r| upd::installable(r, VERSION));
    let mut is_err = false;
    let status = match step {
        Step::Checking => upd::tr(fr, T::Checking).to_string(),
        Step::Installing => upd::tr(fr, T::Installing).to_string(),
        Step::Downloading => {
            let mb = |n: usize| { let s = format!("{:.1}", n as f64 / 1e6); if fr { s.replace('.', ",") } else { s } };
            let d = if total > 0 { format!("{} / {} {}", mb(got), mb(total), if fr { "Mo" } else { "MB" }) } else { format!("{} {}", mb(got), if fr { "Mo" } else { "MB" }) };
            upd::fill(upd::tr(fr, T::Downloading), "", VERSION, &d, "")
        }
        Step::Idle => match (&err, &rel, &ready) {
            (Some(e), _, _) => { is_err = true; e.clone() }
            (None, _, _) if repo.is_empty() => upd::tr(fr, T::NoSource).to_string(),
            (None, Some(r), Some(Ok(_))) => upd::fill(upd::tr(fr, T::Available), &r.version, VERSION, "", ""),
            (None, Some(r), Some(Err(n))) => { is_err = *n != upd::NotReady::UpToDate; not_ready_text(*n, fr, &r.version) }
            _ => String::new(),
        },
    };
    UW_ERR.store(is_err, Ordering::Relaxed);
    // warning in bold (error or version available), normal text otherwise
    let bold = is_err || (step == Step::Idle && err.is_none() && matches!(ready, Some(Ok(_))));
    if UW_BOLD.swap(bold, Ordering::Relaxed) != bold {
        unsafe { SendMessageW(GetDlgItem(h, IDC_STATUS), WM_SETFONT, uw_font(if bold { 2 } else { 1 }) as usize, 1) };
    }
    set_text(h, IDC_STATUS, &status);
    unsafe { InvalidateRect(GetDlgItem(h, IDC_STATUS), null(), 1) };
    // screen readers: new status announced (live region), the progress only once
    let key = upd::live_key(step == Step::Downloading, &status);
    if let Ok(mut last) = UW_LIVE.lock() {
        if *last != key {
            *last = key;
            if !status.is_empty() { live_changed(unsafe { GetDlgItem(h, IDC_STATUS) }); }
        }
    }
    let idle = step == Step::Idle && !busy;
    enable(h, IDC_CHECK, idle && !repo.is_empty());
    enable(h, IDC_INSTALL, idle && matches!(ready, Some(Ok(_))));
    enable(h, IDC_PAGE, rel.is_some());
    enable(h, IDC_AUTO, !repo.is_empty());
    let last = UW_LAST.load(Ordering::Relaxed);
    if idle && last != 0 {
        unsafe {
            let b = GetDlgItem(h, last);
            let inside = GetFocus().is_null() || IsChild(h, GetFocus()) != 0;
            if IsWindowEnabled(b) != 0 && inside && GetActiveWindow() == h { SetFocus(b); }
        }
        UW_LAST.store(0, Ordering::Relaxed);
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn uw_child(h: HWND, class: &str, text: &str, style: u32, ex: u32, id: i32, x: i32, y: i32, cw: i32, ch: i32, font: usize) -> HWND {
    let c = CreateWindowExW(ex, w(class).as_ptr(), w(text).as_ptr(), WS_CHILD | WS_VISIBLE | style, x, y, cw, ch, h, id as isize as HMENU,
                            GetModuleHandleW(null()), null());
    SendMessageW(c, WM_SETFONT, uw_font(font) as usize, 1);
    c
}

/// fonts of the Updates window at `dpi`; returns the previous ones (to delete once no control uses them)
fn uw_fonts(dpi: u32) -> [isize; 4] {
    let mut old = [0isize; 4];
    if UW_FONTS[0].load(Ordering::Relaxed) != 0 && UW_DPI.load(Ordering::Relaxed) == dpi { return old; }
    UW_DPI.store(dpi, Ordering::Relaxed);
    for (i, (h, wt)) in [(-22, FW_SEMIBOLD), (-15, FW_NORMAL), (-15, FW_SEMIBOLD), (-13, FW_NORMAL)].into_iter().enumerate() {
        old[i] = UW_FONTS[i].swap(mk_font(h, wt, dpi), Ordering::Relaxed);
    }
    old
}

/// places and sizes every control for `dpi` (window creation, WM_DPICHANGED)
unsafe fn uw_apply_dpi(h: HWND, dpi: u32) {
    let old = uw_fonts(dpi);
    for (id, x, y, cw, ch, f) in UW_LAYOUT {
        let c = GetDlgItem(h, id);
        if c.is_null() { continue; }
        let f = if id == IDC_STATUS && UW_BOLD.load(Ordering::Relaxed) { 2 } else { f };
        MoveWindow(c, sc(x, dpi), sc(y, dpi), sc(cw, dpi), sc(ch, dpi), 1);
        SendMessageW(c, WM_SETFONT, uw_font(f) as usize, 1);
    }
    for o in old { if o != 0 { DeleteObject(o as HGDIOBJ); } }
}

unsafe fn uw_create_children(h: HWND, fr: bool) {
    let tr = |k| upd::tr(fr, k);
    let st = SS_NOPREFIX;
    uw_child(h, "STATIC", tr(T::Title), st, 0, 200, 20, 14, 560, 30, 0);
    let labels = [tr(T::Installed), tr(T::Latest), tr(T::LastCheck)];
    for (i, l) in labels.iter().enumerate() {
        let y = 54 + i as i32 * 24;
        uw_child(h, "STATIC", l, st, 0, IDC_INFO_L + i as i32, 20, y, 180, 22, 2);
        uw_child(h, "STATIC", "", st, 0, IDC_INFO_L + 3 + i as i32, 204, y, 376, 22, 1);
    }
    uw_child(h, "BUTTON", tr(T::Auto), (BS_AUTOCHECKBOX | BS_NOTIFY) as u32 | WS_TABSTOP, 0, IDC_AUTO, 20, 134, 560, 24, 1);
    uw_child(h, "STATIC", &upd::fill(tr(T::Privacy), "", VERSION, "", ""), st, 0, IDC_PRIV, 42, 160, 538, 56, 3);
    uw_child(h, "STATIC", tr(T::Notes), 0, 0, IDC_NOTES_L, 20, 222, 560, 22, 2);
    uw_child(h, "EDIT", "", (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32 | WS_VSCROLL | WS_TABSTOP, WS_EX_CLIENTEDGE, IDC_NOTES, 20, 246, 560, 168, 1);
    uw_child(h, "STATIC", "", st, 0, IDC_STATUS, 20, 422, 560, 84, 1);
    let bs = (BS_OWNERDRAW as u32) | WS_TABSTOP;
    uw_child(h, "BUTTON", tr(T::CheckNow), bs, 0, IDC_CHECK, 20, 514, 158, 34, 1);
    uw_child(h, "BUTTON", tr(T::Install), bs, 0, IDC_INSTALL, 186, 514, 196, 34, 2);
    uw_child(h, "BUTTON", tr(T::Page), bs, 0, IDC_PAGE, 390, 514, 110, 34, 1);
    uw_child(h, "BUTTON", tr(T::Close), bs, 0, IDC_CLOSE, 508, 514, 72, 34, 1);
}

/// button triggered by Enter when the focus is not on a button (None = a button has the focus)
unsafe fn uw_enter_target(h: HWND) -> Option<i32> {
    let fid = GetDlgCtrlID(GetFocus());
    if [IDC_CHECK, IDC_INSTALL, IDC_PAGE, IDC_CLOSE].contains(&fid) { return None; }
    [IDC_INSTALL, IDC_CHECK].into_iter().find(|&id| IsWindowEnabled(GetDlgItem(h, id)) != 0)
}

/// owner-drawn push button: primary (Download and install) filled with the accent color, others outlined;
/// visible 2 px focus ring; mnemonics underlined only when Windows shows the keyboard cues
unsafe fn uw_draw_button(d: &DRAWITEMSTRUCT) {
    let p = pal();
    let dpi = UW_DPI.load(Ordering::Relaxed);
    let dc = d.hDC;
    let mut rc = d.rcItem;
    let disabled = d.itemState & ODS_DISABLED != 0;
    let pressed = d.itemState & ODS_SELECTED != 0;
    let focus = d.itemState & ODS_FOCUS != 0;
    let primary = d.CtlID as i32 == IDC_INSTALL;
    let (fill, text) = match (primary, disabled) {
        (_, true) => (p.bg, p.btn_off),
        (true, false) => (if pressed { p.accent_dn } else { p.accent }, rgb(255, 255, 255)),
        (false, false) => (if pressed { p.btn_dn } else { p.btn }, p.text),
    };
    let wbg = CreateSolidBrush(p.bg); FillRect(dc, &rc, wbg); DeleteObject(wbg);
    let b = CreateSolidBrush(fill); FillRect(dc, &rc, b); DeleteObject(b);
    let e = CreateSolidBrush(if primary && !disabled { p.accent_dn } else { p.edge }); FrameRect(dc, &rc, e); DeleteObject(e);
    if d.itemAction & ODA_FOCUS != 0 {
        // the "Enter" outline of the other buttons depends on where the focus is
        let w = GetParent(d.hwndItem);
        for id in [IDC_CHECK, IDC_INSTALL] { if id != d.CtlID as i32 { InvalidateRect(GetDlgItem(w, id), null(), 0); } }
    }
    if !focus && !disabled && uw_enter_target(GetParent(d.hwndItem)) == Some(d.CtlID as i32) {
        // no button has the focus: 2 px outline on the button that Enter triggers
        let o = CreateSolidBrush(p.text);
        for inset in 0..sc(2, dpi) {
            let r = RECT { left: rc.left + inset, top: rc.top + inset, right: rc.right - inset, bottom: rc.bottom - inset };
            FrameRect(dc, &r, o);
        }
        DeleteObject(o);
    }
    if focus {
        let f = CreateSolidBrush(if primary && !disabled { rgb(255, 255, 255) } else { p.text });
        for inset in sc(3, dpi)..sc(3, dpi) + sc(2, dpi) {
            let r = RECT { left: rc.left + inset, top: rc.top + inset, right: rc.right - inset, bottom: rc.bottom - inset };
            FrameRect(dc, &r, f);
        }
        DeleteObject(f);
    }
    let mut buf = [0u16; 128];
    let n = GetWindowTextW(d.hwndItem, buf.as_mut_ptr(), buf.len() as i32);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, text);
    let flags = DT_CENTER | DT_VCENTER | DT_SINGLELINE | if d.itemState & ODS_NOACCEL != 0 { DT_HIDEPREFIX } else { 0 };
    DrawTextW(dc, buf.as_mut_ptr(), n, &mut rc, flags);
}

unsafe extern "system" fn uw_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_CREATE => {
            let dpi = dpi_of(h);
            let _ = uw_fonts(dpi);
            uw_create_children(h, lang_fr());
            uw_apply_dpi(h, dpi);
            UW_ACC.store(live_region(GetDlgItem(h, IDC_STATUS)), Ordering::Relaxed);
            uw_theme(h);
            uw_refresh(h);
            return 0;
        }
        WM_DPICHANGED => {
            take_suggested_rect(h, lp);
            uw_apply_dpi(h, kom::dpi::from_wparam(wp));
            InvalidateRect(h, null(), 1);
            return 0;
        }
        WM_ERASEBKGND => {
            let mut rc: RECT = zeroed();
            GetClientRect(h, &mut rc);
            FillRect(wp as HDC, &rc, UW_BRUSH[0].load(Ordering::Relaxed) as HBRUSH);
            return 1;
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
            let p = pal();
            let dc = wp as HDC;
            let id = GetDlgCtrlID(lp as HWND);
            let notes = id == IDC_NOTES;
            let fg = match id {
                IDC_PRIV => p.dim,
                IDC_STATUS if UW_ERR.load(Ordering::Relaxed) => p.err,
                x if (IDC_INFO_L..IDC_INFO_L + 3).contains(&x) => p.dim,
                _ => p.text,
            };
            SetTextColor(dc, fg);
            SetBkColor(dc, if notes { p.notes } else { p.bg });
            return UW_BRUSH[notes as usize].load(Ordering::Relaxed);
        }
        WM_DRAWITEM => {
            let d = &*(lp as *const DRAWITEMSTRUCT);
            if d.CtlType == ODT_BUTTON { uw_draw_button(d); return 1; }
        }
        WM_COMMAND => {
            let (id, code) = ((wp & 0xffff) as i32, ((wp >> 16) & 0xffff) as u32);
            match id {
                IDC_CLOSE => { DestroyWindow(h); }
                IDC_CHECK => { UW_LAST.store(IDC_CHECK, Ordering::Relaxed); update_check(true); }
                IDC_INSTALL => { UW_LAST.store(IDC_INSTALL, Ordering::Relaxed); update_install(); }
                IDOK => {
                    // Enter (IsDialogMessage sends IDOK: owner-drawn buttons are not push buttons for it):
                    // the focused button if any, otherwise the main action of the moment
                    let f = GetFocus();
                    let fid = GetDlgCtrlID(f);
                    if [IDC_CHECK, IDC_INSTALL, IDC_PAGE, IDC_CLOSE].contains(&fid) {
                        if IsWindowEnabled(f) != 0 { SendMessageW(h, WM_COMMAND, fid as usize, f as isize); }
                        return 0;
                    }
                    if let Some(id) = uw_enter_target(h) { SendMessageW(h, WM_COMMAND, id as usize, GetDlgItem(h, id) as isize); }
                }
                _ if code == EN_SETFOCUS || code == EN_KILLFOCUS || code == BN_SETFOCUS || code == BN_KILLFOCUS => {
                    for id in [IDC_CHECK, IDC_INSTALL] { InvalidateRect(GetDlgItem(h, id), null(), 0); }
                }
                IDC_PAGE => {
                    if let Some(p) = UPD.lock().ok().and_then(|s| s.release.as_ref().map(|r| r.page.clone())) {
                        ShellExecuteW(null_mut(), w("open").as_ptr(), w(&p).as_ptr(), null(), null(), SW_SHOWNORMAL);
                    }
                }
                IDC_AUTO if code == BN_CLICKED => {
                    let on = SendMessageW(GetDlgItem(h, IDC_AUTO), BM_GETCHECK, 0, 0) == BST_CHECKED as isize;
                    startup_check_set(on);
                    if on { auto_check(); }
                    uw_refresh(h);
                }
                _ => {}
            }
            return 0;
        }
        WM_ACTIVATE => {
            // a plain window does not keep the focus of its controls like a dialog: saved and restored
            if (wp & 0xffff) as u32 == WA_INACTIVE { UW_FOCUS.store(GetFocus() as isize, Ordering::Relaxed); }
            else {
                let f = UW_FOCUS.load(Ordering::Relaxed) as HWND;
                let f = if !f.is_null() && IsChild(h, f) != 0 && IsWindowEnabled(f) != 0 { f } else { GetNextDlgTabItem(h, null_mut(), 0) };
                if !f.is_null() { SetFocus(f); }
            }
            return 0;
        }
        WM_SETTINGCHANGE => { uw_theme(h); }
        WM_CLOSE => { DestroyWindow(h); return 0; }   // also sent by the notes box on Esc
        WM_DESTROY => {
            live_clear(UW_ACC.swap(0, Ordering::Relaxed), GetDlgItem(h, IDC_STATUS));
            if let Ok(mut l) = UW_LIVE.lock() { l.clear(); }
            UPD_WND.store(0, Ordering::Relaxed);
            UW_FOCUS.store(0, Ordering::Relaxed);
            if let Ok(mut n) = UW_NOTES.lock() { n.clear(); }
            UW_BOLD.store(false, Ordering::Relaxed);
            UW_LAST.store(0, Ordering::Relaxed);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(h, m, wp, lp)
}

/// opens (or brings back) the Updates window; `check` = also look for the latest version (explicit demand)
fn open_update_window(check: bool) {
    unsafe {
        let mut h = UPD_WND.load(Ordering::Relaxed) as HWND;
        if h.is_null() {
            static REG: AtomicBool = AtomicBool::new(false);
            let inst = GetModuleHandleW(null());
            let cls = w("kom_update");
            if !REG.swap(true, Ordering::Relaxed) {
                let mut wc: WNDCLASSW = zeroed();
                wc.lpfnWndProc = Some(uw_proc);
                wc.hInstance = inst;
                wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
                wc.hIcon = app_icon(32);
                wc.lpszClassName = cls.as_ptr();
                RegisterClassW(&wc);
            }
            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let ex = WS_EX_APPWINDOW | WS_EX_CONTROLPARENT;
            let mut r = RECT { left: 0, top: 0, right: UW_CW, bottom: UW_CH };
            AdjustWindowRectEx(&mut r, style, 0, ex);
            let (ww, wh) = (r.right - r.left, r.bottom - r.top);
            let mut wa: RECT = zeroed();
            SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut RECT as *mut c_void, 0);
            let (x, y) = (wa.left + ((wa.right - wa.left) - ww).max(0) / 2, wa.top + ((wa.bottom - wa.top) - wh).max(0) / 2);
            // owned by the hidden main window: closed with kom
            h = CreateWindowExW(ex, cls.as_ptr(), w(upd::tr(lang_fr(), T::Title)).as_ptr(), style, x, y, ww, wh,
                                MAIN_WND.load(Ordering::Relaxed) as HWND, null_mut(), inst, null());
            if h.is_null() { return; }
            // created at 96 DPI, then sized and centred for the DPI of its monitor
            let dpi = dpi_of(h);
            let mut r = RECT { left: 0, top: 0, right: sc(UW_CW, dpi), bottom: sc(UW_CH, dpi) };
            AdjustWindowRectExForDpi(&mut r, style, 0, ex, dpi);
            let (ww, wh) = (r.right - r.left, r.bottom - r.top);
            SetWindowPos(h, null_mut(), wa.left + ((wa.right - wa.left) - ww).max(0) / 2, wa.top + ((wa.bottom - wa.top) - wh).max(0) / 2, ww, wh, SWP_NOZORDER | SWP_NOACTIVATE);
            SendMessageW(h, WM_SETICON, ICON_SMALL as usize, app_icon(sc(16, dpi)) as isize);
            SendMessageW(h, WM_SETICON, ICON_BIG as usize, app_icon(sc(32, dpi)) as isize);
            UPD_WND.store(h as isize, Ordering::Relaxed);
            ShowWindow(h, SW_SHOWNORMAL);
            let first = if IsWindowEnabled(GetDlgItem(h, IDC_INSTALL)) != 0 { IDC_INSTALL } else { IDC_CHECK };
            let f = GetDlgItem(h, first);
            SetFocus(if IsWindowEnabled(f) != 0 { f } else { GetDlgItem(h, IDC_CLOSE) });
        } else {
            if IsIconic(h) != 0 { ShowWindow(h, SW_RESTORE); }
        }
        SetForegroundWindow(h);
        if check { update_check(true); }
    }
}

/// French Windows display language? (About and Network ports boxes in French, otherwise English)
fn lang_fr() -> bool { (unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3ff) == 0x0c }

/// Product page of the public site
const SITE_FR: &str = "https://komavil.eu/fr/kom/";
const SITE_EN: &str = "https://komavil.eu/en/kom/";

fn about_text(fr: bool, repo: &str) -> String {
    let src = if repo.is_empty() { String::new() } else { format!("https://github.com/{repo}") };
    if fr {
        format!("kom — version {VERSION}\n\n\
                 Affiche le port COM d'un câble série / USB-série branché\n\
                 et le copie dans le presse-papiers (PuTTY > Serial line).\n\n\
                 Auteurs : {AUTHORS_FR}\n\
                 Licence : {LICENSE} — {LICENSE_URL}\n\
                 Site web : {SITE_FR}\n\
                 {}\n\
                 « L'intelligence artificielle est formidable, ne lui faites pas confiance. »\n\
                 kom a été écrit avec l'aide d'une IA : malgré tous ses talents, elle se trompe parfois,\n\
                 exactement comme les humains. Vérifiez vos sauvegardes \u{1F60A}\n\n\
                 Rechercher une mise à jour ?",
                if src.is_empty() { String::new() } else { format!("Code source : {src}\n") })
    } else {
        format!("kom — version {VERSION}\n\n\
                 Shows the COM port of a plugged-in serial / USB-serial cable\n\
                 and copies it to the clipboard (PuTTY > Serial line).\n\n\
                 Authors: {AUTHORS}\n\
                 License: {LICENSE} — {LICENSE_URL}\n\
                 Website: {SITE_EN}\n\
                 {}\n\
                 \u{201C}Artificial intelligence is amazing — don't trust it.\u{201D}\n\
                 kom was written with the help of an AI: for all its talents, it sometimes gets things wrong,\n\
                 exactly like humans do. Check your backups \u{1F60A}\n\n\
                 Check for updates?",
                if src.is_empty() { String::new() } else { format!("Source code: {src}\n") })
    }
}

fn show_about() {
    std::thread::spawn(|| {
        let fr = lang_fr();
        let msg = about_text(fr, &update_repo());
        let title = if fr { "À propos de kom" } else { "About kom" };
        if msgbox_kom(&msg, title, MB_YESNO | MB_TOPMOST | MB_SETFOREGROUND) == IDYES {
            unsafe { PostMessageW(MAIN_WND.load(Ordering::Relaxed) as HWND, WM_OPEN_UPDATE, 1, 0) };
        }
    });
}

/// Network ports used by kom (same table as docs/ports.md, generated from tools/docs/ports_data.py)
fn ports_text(fr: bool, repo: &str) -> String {
    // Même contenu que le tableau 3 colonnes de docs/ports.md (tools/docs/ports_data.py, vérifié par test_ports_ui.py).
    let page = if repo.is_empty() { String::new() } else { format!("https://github.com/{repo}/blob/main/docs/{}", if fr { "ports.md" } else { "ports.en.md" }) };
    if fr {
        format!("Ports réseau de kom {VERSION}\n\n\
                 Entrant : aucun. kom n'écoute sur aucun port (ni TCP ni UDP).\n\n\
                 Source → Destination | Port | Protocole\n\
                 \u{2022} kom.exe → api.github.com | 443 | TCP (optionnel)\n\
                 \u{2022} kom.exe → github.com | 443 | TCP (optionnel)\n\
                 \u{2022} kom.exe → release-assets.githubusercontent.com | 443 | TCP (optionnel)\n\
                 \u{2022} kom.exe → partage de sauvegarde (NAS, serveur Windows) | 445 | TCP (optionnel, SMB)\n\n\
                 PuTTY et le port COM restent sur le poste (pas de réseau).\n\n{}",
                if page.is_empty() { String::new() } else { format!("Ouvrir la page avec les schémas ?\n{page}") })
    } else {
        format!("kom {VERSION} network ports\n\n\
                 Inbound: none. kom listens on no port (neither TCP nor UDP).\n\n\
                 Source → Destination | Port | Protocol\n\
                 \u{2022} kom.exe → api.github.com | 443 | TCP (optional)\n\
                 \u{2022} kom.exe → github.com | 443 | TCP (optional)\n\
                 \u{2022} kom.exe → release-assets.githubusercontent.com | 443 | TCP (optional)\n\
                 \u{2022} kom.exe → backup share (NAS, Windows server) | 445 | TCP (optional, SMB)\n\n\
                 PuTTY and the COM port stay on the computer (no network).\n\n{}",
                if page.is_empty() { String::new() } else { format!("Open the page with the diagrams?\n{page}") })
    }
}

fn show_ports() {
    std::thread::spawn(|| {
        let fr = lang_fr();
        let repo = update_repo();
        let msg = ports_text(fr, &repo);
        let title = if fr { "kom — ports réseau" } else { "kom — network ports" };
        if repo.is_empty() {
            msgbox(&msg, title, MB_OK | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND);
        } else if msgbox(&msg, title, MB_YESNO | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND) == IDYES {
            let url = format!("https://github.com/{repo}/blob/main/docs/{}", if fr { "ports.md" } else { "ports.en.md" });
            unsafe { ShellExecuteW(null_mut(), w("open").as_ptr(), w(&url).as_ptr(), null(), null(), SW_SHOWNORMAL) };
        }
    });
}

// ---------- window / icon ----------

fn show_menu(hwnd: HWND) {
    unsafe {
        let m = CreatePopupMenu();
        let add = |menu: HMENU, flags: u32, id: usize, text: &str| { AppendMenuW(menu, flags, id, w(text).as_ptr()); };
        add(m, MF_STRING, IDM_LIST, "Ports present");
        let sp = CreatePopupMenu();
        let cur = speed_get();
        for (i, s) in SPEEDS.iter().enumerate() {
            add(sp, MF_STRING | if *s == cur { MF_CHECKED } else { 0 }, IDM_SPEED + i, &format!("{s},8,n,1,N"));
        }
        add(m, MF_POPUP, sp as usize, "PuTTY speed");
        add(m, MF_STRING, IDM_PUTTY_PATH, "Choose putty.exe...");
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        add(m, MF_STRING | if autostart_get() { MF_CHECKED } else { 0 }, IDM_AUTO, "Start with Windows");
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        let fr = lang_fr();
        add(m, MF_STRING, IDM_UPDATE, if fr { "Rechercher une mise à jour..." } else { "Check for updates..." });
        add(m, MF_STRING | if consent_get() == upd::Consent::Auto { MF_CHECKED } else { 0 }, IDM_STARTUP_CHECK,
            if fr { "Rechercher automatiquement les mises à jour" } else { "Check for updates automatically" });
        let th = CreatePopupMenu();
        let names = if fr { ["Auto (Windows)", "Clair", "Sombre"] } else { ["Auto (Windows)", "Light", "Dark"] };
        let cur_t = theme_get();
        for (i, n) in names.iter().enumerate() {
            add(th, MF_STRING | if cur_t == i as u32 { MF_CHECKED } else { 0 }, IDM_THEME + i, n);
        }
        add(m, MF_POPUP, th as usize, if fr { "Thème de la notification" } else { "Notification theme" });
        appbackup::menu(m);
        add(m, MF_STRING, IDM_PORTS, if lang_fr() { "Ports réseau" } else { "Network ports" });
        add(m, MF_STRING, IDM_ABOUT, if lang_fr() { "À propos de kom" } else { "About kom" });
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        add(m, MF_STRING, IDM_QUIT, "Exit");
        let mut pt: POINT = zeroed();
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        TrackPopupMenu(m, TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(m);
    }
}

fn show_list() { popup(list_text(&PORTS.lock().unwrap())); }

static TASKBAR_CREATED: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => { TASKBAR_CREATED.store(RegisterWindowMessageW(w("TaskbarCreated").as_ptr()) as isize, Ordering::Relaxed); return 0; }
        WM_DEVICECHANGE => {
            // enumeration may run before the driver has started: read again after 500 ms
            if matches!(wp as u32, DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE | DBT_DEVNODES_CHANGED) { SetTimer(hwnd, ID_TIMER, 500, None); }
            return 1;
        }
        WM_TIMER => {
            match wp {
                appbackup::ID_BACKUP_TIMER => appbackup::scheduled_check(false),
                ID_UPD_TIMER => auto_check(),
                ID_OLD_TIMER => {
                    // the old instance has exited by now; retried at the next start if still locked
                    if std::fs::remove_file(format!("{}.old", exe_path())).is_ok() || !std::path::Path::new(&format!("{}.old", exe_path())).exists() {
                        KillTimer(hwnd, ID_OLD_TIMER);
                    }
                }
                _ => { KillTimer(hwnd, ID_TIMER); refresh(hwnd); }
            }
            return 0;
        }
        WM_TRAY => {
            let ev = (lp & 0xffff) as u32;
            if ev == WM_LBUTTONUP { show_list(); } else if ev == WM_RBUTTONUP || ev == WM_CONTEXTMENU { show_menu(hwnd); }
            return 0;
        }
        WM_COMMAND => {
            match wp & 0xffff {
                IDM_LIST => show_list(),
                IDM_AUTO => autostart_set(!autostart_get()),
                IDM_STARTUP_CHECK => {
                    let on = consent_get() != upd::Consent::Auto;
                    startup_check_set(on);
                    if on { auto_check(); }
                    upd_notify();
                }
                id if (IDM_THEME..IDM_THEME + 3).contains(&id) => theme_set((id - IDM_THEME) as u32),
                IDM_UPDATE => open_update_window(true),
                IDM_ABOUT => show_about(),
                IDM_PORTS => show_ports(),
                IDM_QUIT => { DestroyWindow(hwnd); }
                IDM_PUTTY_PATH => { putty_choose("kom — where is putty.exe?"); }
                id if (IDM_SPEED..IDM_SPEED + SPEEDS.len()).contains(&id) => speed_set(SPEEDS[id - IDM_SPEED]),
                id => { appbackup::command(id); }
            }
            return 0;
        }
        WM_UPD_READY => {
            tray(NIM_DELETE, None, None);
            match update_swap() {
                Ok(()) => { log_text("update: new version started"); DestroyWindow(hwnd); return 0; }
                Err(e) => {
                    tray(NIM_ADD, Some(NIF_MESSAGE | NIF_ICON | NIF_TIP), None);
                    UPD_BUSY.store(false, Ordering::SeqCst);
                    let msg = upd::fill(upd::tr(lang_fr(), T::ReplaceFailed), "", VERSION, "", &e);
                    log_text(&msg);
                    upd_set(|s| { s.step = Step::Idle; s.err = Some(msg.clone()); });
                    if UPD_WND.load(Ordering::Relaxed) == 0 { popup(msg); }
                    upd_notify();
                }
            }
            return 0;
        }
        WM_UPD_STATE => {
            let u = UPD_WND.load(Ordering::Relaxed) as HWND;
            if !u.is_null() { uw_refresh(u); }
            return 0;
        }
        WM_OPEN_UPDATE => { open_update_window(wp == 1); return 0; }
        WM_SETTINGCHANGE => {
            // taskbar colour (ImmersiveColorSet) or metrics changed: other variant / size of the tray icon
            let section = if lp == 0 { None } else {
                let p = lp as *const u16;
                let mut n = 0;
                while n < 256 && *p.add(n) != 0 { n += 1; }
                Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)))
            };
            if trayicon::setting_change_reloads(section.as_deref()) { tray_icon_update(false, true); }
            return 0;
        }
        WM_DISPLAYCHANGE => { tray_icon_update(false, true); return 0; }
        WM_DESTROY => { tray(NIM_DELETE, None, None); PostQuitMessage(0); return 0; }
        _ => {}
    }
    let tc = TASKBAR_CREATED.load(Ordering::Relaxed) as u32;
    if tc != 0 && msg == tc {   // explorer restarted (also after a change of the scale): icon chosen again
        tray_icon_update(true, false);
        tray(NIM_ADD, Some(NIF_MESSAGE | NIF_ICON | NIF_TIP), None);
        return 0;
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

fn out(s: &str) {
    use std::io::Write;
    let _ = std::io::stdout().write_all(s.as_bytes());
}

/// `kom.exe --update` (scripts): latest release, SHA256SUMS checked, executable replaced, no restart.
/// Exit code 0 = updated or already up to date, 1 = check or download refused, 2 = replacement failed.
fn cli_update() -> i32 {
    let fr = lang_fr();
    let repo = update_repo();
    if repo.is_empty() { out(&format!("{}\n", upd::tr(fr, T::NoSource))); return 1; }
    let rel = match fetch_release(&repo, fr) {
        Ok(r) => r,
        Err(e) => { out(&format!("{}\n", upd::fill(upd::tr(fr, T::CheckFailed), "", VERSION, "", &e))); return 1; }
    };
    if let Err(r) = upd::installable(&rel, VERSION) {
        out(&format!("{}\n", not_ready_text(r, fr, &rel.version)));
        return if r == upd::NotReady::UpToDate { 0 } else { 1 };
    }
    if let Err(e) = download_new(&rel, fr, &|_| {}) { out(&format!("{e}\n")); return 1; }
    let cur = exe_path();
    let (old, nw) = (format!("{cur}.old"), format!("{cur}.new"));
    let _ = std::fs::remove_file(&old);
    if !mv(&cur, &old, true) { out("Replacement failed (renaming the executable).\n"); return 2; }
    if !mv(&nw, &cur, true) { mv(&old, &cur, false); out("Replacement failed (new executable).\n"); return 2; }
    out(&format!("kom {} installed (the old executable will be removed at next start).\n", rel.version));
    0
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if let Some(i) = argv.iter().position(|a| matches!(a.as_str(), "--export-settings" | "--import-settings" | "--backup-now")) {
        std::process::exit(appbackup::cli(&argv[i], argv.get(i + 1)));
    }
    let args: String = argv.join(" ");
    if args.contains("--list") { out(&list_text(&enum_ports())); return; }
    if args.contains("--version") { out(&format!("kom {VERSION}\n")); return; }
    if args.contains("--update") && !args.contains("--updated") { std::process::exit(cli_update()); }
    let updated = args.contains("--updated");

    unsafe {
        // restart after an update: the old instance releases the mutex right after
        let mtx = CreateMutexW(null(), 0, w("Local\\kom-single-instance").as_ptr());
        MUTEX.store(mtx as isize, Ordering::Relaxed);
        let wres = if mtx.is_null() { WAIT_FAILED } else { WaitForSingleObject(mtx, if updated { 15000 } else { 0 }) };
        if wres != WAIT_OBJECT_0 && wres != WAIT_ABANDONED {
            msgbox("kom is already running (icon in the notification area).", APP_NAME, MB_OK | MB_ICONINFORMATION);
            return;
        }

        migrate_from_kcom();
        CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);   // UI thread: STA (file dialog)
        let inst = GetModuleHandleW(null());
        let cls = w("kom_wnd");
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = inst;
        wc.lpszClassName = cls.as_ptr();
        RegisterClassW(&wc);
        // top-level window never shown (not HWND_MESSAGE: it would not receive broadcasts)
        let hwnd = CreateWindowExW(0, cls.as_ptr(), w(APP_NAME).as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0, null_mut(), null_mut(), inst, null());
        if hwnd.is_null() { std::process::exit(1); }
        MAIN_WND.store(hwnd as isize, Ordering::Relaxed);
        if !updated { let _ = std::fs::remove_file(format!("{}.old", exe_path())); }   // old executable left by an update

        // besides DBT_DEVTYP_PORT broadcasts: notifications for all device interface classes
        let mut f: DEV_BROADCAST_DEVICEINTERFACE_W = zeroed();
        f.dbcc_size = size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32;
        f.dbcc_devicetype = DBT_DEVTYP_DEVICEINTERFACE;
        let hn = RegisterDeviceNotificationW(hwnd as HANDLE, &f as *const _ as *const c_void,
                                             DEVICE_NOTIFY_WINDOW_HANDLE | DEVICE_NOTIFY_ALL_INTERFACE_CLASSES);

        let mut nid: NOTIFYICONDATAW = zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        set_tip(&mut nid, APP_NAME);
        *NID.lock().unwrap() = Some(Nid(nid));
        // variant of the taskbar colour, image of the small icon size drawn at the pixel (src/trayicon.rs)
        tray_icon_update(true, false);
        tray(NIM_ADD, None, None);

        *PORTS.lock().unwrap() = enum_ports();   // initial state: no popup
        refresh(hwnd);
        if updated {
            // window and icon up: the old instance may exit; kom.exe.old removed once it has
            signal_update_ok();
            SetTimer(hwnd, ID_OLD_TIMER, 3000, None);
            log_text(&format!("updated to {VERSION}"));
            popup(upd::fill(upd::tr(lang_fr(), T::Updated), "", VERSION, "", ""));
        }
        // updates: nothing is sent before the user has answered the consent question
        match consent_get() {
            upd::Consent::Ask if !updated && !update_repo().is_empty() => ask_consent(),
            upd::Consent::Auto => auto_check(),
            _ => {}
        }
        SetTimer(hwnd, ID_UPD_TIMER, 3_600_000, None);   // automatic check: due time (24 h) checked every hour
        appbackup::scheduled_check(true);
        SetTimer(hwnd, appbackup::ID_BACKUP_TIMER, 3_600_000, None);   // daily backup: due time checked every hour

        let mut m: MSG = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            // Updates window: Tab / Shift+Tab, Enter, Esc, Alt+mnemonics
            let u = UPD_WND.load(Ordering::Relaxed) as HWND;
            if !u.is_null() && IsDialogMessageW(u, &m) != 0 { continue; }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if !hn.is_null() { UnregisterDeviceNotification(hn); }
        ReleaseMutex(mtx);
    }
}
