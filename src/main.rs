#![cfg_attr(windows, windows_subsystem = "windows")]

use std::env;
use std::process::ExitCode;

use ruststart::core::model::{
    classify_entry_kind, deduplicate_entries, is_junk_shortcut, AppEntry, EntryKind, EntrySource,
    LaunchTarget,
};
use ruststart::core::search::{rank_entries, score_match, SortOrder, ViewTab};
use ruststart::core::state::{load_app_cache, LauncherState};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn run_self_test() -> Result<String, String> {
    if !is_junk_shortcut("Uninstall App") || is_junk_shortcut("RustDictate") {
        return Err("junk shortcut filter failed".to_string());
    }
    let sample = vec![
        AppEntry {
            id: "a:1".into(),
            name: "Windows Terminal".into(),
            subtitle: "System".into(),
            launch: LaunchTarget::Shortcut("wt.exe".into()),
            source: EntrySource::StartMenuUser,
            kind: EntryKind::App,
            icon_path: None,
            keywords: String::new(),
        },
        AppEntry {
            id: "a:2".into(),
            name: "windows terminal".into(),
            subtitle: "Apps".into(),
            launch: LaunchTarget::AppModelId("wt".into()),
            source: EntrySource::AppsFolder,
            kind: EntryKind::App,
            icon_path: None,
            keywords: String::new(),
        },
        AppEntry {
            id: "a:3".into(),
            name: "RustDictate".into(),
            subtitle: "Rust Tools".into(),
            launch: LaunchTarget::Shortcut("rustdictate.exe".into()),
            source: EntrySource::RustTools,
            kind: EntryKind::App,
            icon_path: None,
            keywords: String::new(),
        },
    ];
    let dedup = deduplicate_entries(sample);
    if dedup.len() != 2 {
        return Err(format!("expected 2 deduped entries, got {}", dedup.len()));
    }
    if classify_entry_kind("Component Services", "Administrative Tools", None)
        != EntryKind::SystemTool
    {
        return Err("system tool classification failed".to_string());
    }
    let s_acronym = score_match("wt", "Windows Terminal", "System").unwrap_or(0);
    let s_prefix = score_match("rust", "RustDictate", "Rust Tools").unwrap_or(0);
    if s_acronym <= 0 || s_prefix <= s_acronym {
        return Err("search score ordering failed".to_string());
    }
    if score_match("tools", "RustDictate", "Rust Tools").is_some() {
        return Err("subtitle noise leaked into app-only reduction search".to_string());
    }
    let mut st = LauncherState::default();
    st.toggle_pin("a:3");
    st.record_launch("a:1", 100);
    let ranked = rank_entries(&dedup, "", &st, ViewTab::Apps, SortOrder::MostUsed);
    if ranked.first().map(|r| dedup[r.index].id.as_str()) != Some("a:3") {
        return Err("pinned entry did not sort first".to_string());
    }
    Ok(format!(
        "self-test ok version={VERSION} dedup={} prefix_score={s_prefix} acronym_score={s_acronym}",
        dedup.len()
    ))
}

fn run_cli_search(query: &str) -> ExitCode {
    let state = LauncherState::load_from_path(&LauncherState::default_state_path());
    let entries = deduplicate_entries(load_app_cache(&LauncherState::default_cache_path()));
    let ranked = rank_entries(&entries, query, &state, ViewTab::Apps, SortOrder::MostUsed);
    for r in ranked.iter().take(10) {
        let e = &entries[r.index];
        println!("{} | {} | score={}", e.name, e.subtitle, r.score);
    }
    ExitCode::SUCCESS
}

fn handle_cli_flags(args: &[String]) -> Option<ExitCode> {
    let first = args.first().map(String::as_str)?;
    match first {
        "--version" | "-V" => {
            println!("ruststart {VERSION}");
            Some(ExitCode::SUCCESS)
        }
        "--help" | "-h" => {
            println!(
                "ruststart {VERSION}\n\n\
                 Ultra-low-footprint Windows Start menu and instant app launcher.\n\n\
                 Flags:\n\
                   --version\n\
                   --help\n\
                   --doctor\n\
                   --self-test\n\
                   --search <query>"
            );
            Some(ExitCode::SUCCESS)
        }
        "--doctor" => {
            let platform = if cfg!(windows) {
                "windows"
            } else {
                "non-windows"
            };
            println!(
                "ok version={VERSION} platform={platform} win_key_capture=true explorer_injection=false"
            );
            Some(ExitCode::SUCCESS)
        }
        "--self-test" => match run_self_test() {
            Ok(msg) => {
                println!("{msg}");
                Some(ExitCode::SUCCESS)
            }
            Err(err) => {
                eprintln!("ruststart self-test failed: {err}");
                Some(ExitCode::from(1))
            }
        },
        "--search" => {
            let query = args.get(1).map(String::as_str).unwrap_or("");
            Some(run_cli_search(query))
        }
        _ => None,
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Some(code) = handle_cli_flags(&args) {
        return code;
    }
    eprintln!("ruststart GUI runs on Windows. Use --self-test, --doctor, or --search on Linux.");
    ExitCode::from(1)
}

#[cfg(windows)]
fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Some(code) = handle_cli_flags(&args) {
        return code;
    }
    win_app::run();
    ExitCode::SUCCESS
}

#[cfg(windows)]
mod win_app {
    use std::cell::RefCell;
    use std::collections::{HashMap, HashSet};
    use std::env;
    use std::ffi::c_void;
    use std::fs;
    use std::mem::size_of;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{SystemTime, UNIX_EPOCH};

    use crate::VERSION;
    use ruststart::core::model::{
        classify_entry_kind, deduplicate_entries, is_junk_shortcut, windows_settings_entries,
        AppEntry, EntrySource, LaunchTarget, SystemAction,
    };
    use ruststart::core::search::{rank_entries, RankedEntry, SortOrder, ViewTab};
    use ruststart::core::state::{load_app_cache, save_app_cache, LauncherState};

    use windows_sys::core::GUID;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND,
        INVALID_HANDLE_VALUE, LPARAM, LRESULT, MAX_PATH, POINT, RECT, SIZE, WAIT_OBJECT_0,
        WAIT_TIMEOUT, WPARAM,
    };
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        BeginPaint, BitBlt, CreateBitmap, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW,
        CreatePen, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, Ellipse, EndPaint,
        FillRect, GetObjectW, InvalidateRect, LineTo, MoveToEx, RoundRect, SelectObject,
        SetBkColor, SetBkMode, SetTextColor, UpdateWindow, BITMAP, CLEARTYPE_QUALITY,
        CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
        DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, FW_MEDIUM, FW_NORMAL,
        FW_SEMIBOLD, HBITMAP, HBRUSH, HDC, HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID,
        SRCCOPY, TRANSPARENT,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
        FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
    };
    use windows_sys::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
    };
    use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
    use windows_sys::Win32::System::Power::SetSuspendState;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_DWORD,
    };
    use windows_sys::Win32::System::Shutdown::LockWorkStation;
    use windows_sys::Win32::System::Threading::{
        AttachThreadInput, CreateMutexW, GetCurrentProcess, GetCurrentThreadId,
        WaitForMultipleObjects, CREATE_NO_WINDOW, INFINITE,
    };
    use windows_sys::Win32::UI::Controls::EM_SETMARGINS;
    use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, SendInput, SetFocus, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
        KEYEVENTF_KEYUP, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_F5, VK_LEFT, VK_LWIN, VK_NEXT,
        VK_PRIOR, VK_RETURN, VK_RIGHT, VK_RWIN, VK_TAB, VK_UP,
    };
    use windows_sys::Win32::UI::Shell::{
        ExtractIconExW, SHGetFileInfoW, ShellExecuteW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, BringWindowToTop, CallNextHookEx, CallWindowProcW, CreateIconIndirect,
        CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
        DispatchMessageW, DrawIconEx, FindWindowExW, FindWindowW, GetClientRect, GetCursorPos,
        GetForegroundWindow, GetMessageW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
        LoadCursorW, LoadIconW, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassExW,
        SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, SetWindowTextW,
        SetWindowsHookExW, ShowWindow, SystemParametersInfoW, TrackPopupMenu, TranslateMessage,
        UnhookWindowsHookEx, CS_HREDRAW, CS_VREDRAW, DI_NORMAL, EN_CHANGE, ES_AUTOHSCROLL,
        GWLP_WNDPROC, HHOOK, HICON, HWND_TOPMOST, ICONINFO, IDC_ARROW, IDYES, KBDLLHOOKSTRUCT,
        MB_ICONWARNING, MB_YESNO, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSLLHOOKSTRUCT,
        MSG, SPI_GETWORKAREA, SW_HIDE, SW_SHOW, SW_SHOWNORMAL, TPM_BOTTOMALIGN, TPM_RIGHTBUTTON,
        WA_INACTIVE, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_ACTIVATE, WM_APP, WM_COMMAND, WM_CTLCOLOREDIT,
        WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP,
        WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP,
        WM_SETFONT, WM_SETTINGCHANGE, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_THEMECHANGED, WNDCLASSEXW,
        WNDPROC, WS_CHILD, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
    };

    const EC_LEFTMARGIN: u32 = 1;
    const EC_RIGHTMARGIN: u32 = 2;
    const EM_SETCUEBANNER: u32 = 0x1501;
    const DWMWCP_ROUND: u32 = 2;

    const WM_TOGGLE_SHOW: u32 = WM_APP + 2;
    const WM_APPS_READY: u32 = WM_APP + 3;
    const WM_HIDE_LAUNCHER: u32 = WM_APP + 4;

    const IDM_POS_LEFT: usize = 1002;
    const IDM_POS_CENTER: usize = 1003;
    const IDM_REFRESH: usize = 1004;
    const IDM_AUTOSTART: usize = 1005;
    const IDM_OPEN_DIR: usize = 1006;
    const IDM_EXIT: usize = 1007;
    const IDM_CAPTURE_WIN: usize = 1008;
    const IDM_THEME_AUTO: usize = 1009;
    const IDM_THEME_LIGHT: usize = 1010;
    const IDM_THEME_DARK: usize = 1011;

    const RUSTSTART_MASK_EXTRA: usize = 0x5253_5452;

    static HOOK_HWND: AtomicUsize = AtomicUsize::new(0);
    static CAPTURE_WIN_KEY: AtomicBool = AtomicBool::new(true);
    static LAUNCHER_VISIBLE: AtomicBool = AtomicBool::new(false);
    static SUPPRESS_BLUR: AtomicBool = AtomicBool::new(false);
    static INDEX_REFRESHING: AtomicBool = AtomicBool::new(false);
    static LAST_INDEX_UNIX: AtomicU64 = AtomicU64::new(0);
    static WIN_DOWN: AtomicBool = AtomicBool::new(false);
    static WIN_COMBO: AtomicBool = AtomicBool::new(false);
    static SWALLOW_START_UP: AtomicBool = AtomicBool::new(false);

    fn set_suppress_blur(suppress: bool) {
        SUPPRESS_BLUR.store(suppress, Ordering::SeqCst);
        with_app(|a| a.suppress_blur = suppress);
    }

    unsafe fn start_button_rect() -> Option<RECT> {
        let tray_cls = to_wide("Shell_TrayWnd");
        let start_cls = to_wide("Start");
        let tray = FindWindowW(tray_cls.as_ptr(), null());
        if !tray.is_null() {
            let start = FindWindowExW(tray, null_mut(), start_cls.as_ptr(), null());
            if !start.is_null() {
                let mut rc: RECT = std::mem::zeroed();
                if GetWindowRect(start, &mut rc) != 0 && rc.right > rc.left && rc.bottom > rc.top {
                    return Some(rc);
                }
            }
        }
        None
    }

    unsafe fn point_hits_any_start_button(pt: POINT) -> bool {
        if let Some(rc) = start_button_rect() {
            if in_rect(pt, rc) {
                return true;
            }
        }
        let sec_cls = to_wide("Shell_SecondaryTrayWnd");
        let start_cls = to_wide("Start");
        let mut tray = FindWindowExW(null_mut(), null_mut(), sec_cls.as_ptr(), null());
        while !tray.is_null() {
            let start = FindWindowExW(tray, null_mut(), start_cls.as_ptr(), null());
            if !start.is_null() {
                let mut rc: RECT = std::mem::zeroed();
                if GetWindowRect(start, &mut rc) != 0 && in_rect(pt, rc) {
                    return true;
                }
            }
            tray = FindWindowExW(null_mut(), tray, sec_cls.as_ptr(), null());
        }
        false
    }

    unsafe fn send_start_mask_key() {
        let inputs = [
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: 0xFF,
                        wScan: 0,
                        dwFlags: 0,
                        time: 0,
                        dwExtraInfo: RUSTSTART_MASK_EXTRA,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: 0xFF,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: RUSTSTART_MASK_EXTRA,
                    },
                },
            },
        ];
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        );
    }

    unsafe extern "system" fn ll_keyboard_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code >= 0 && CAPTURE_WIN_KEY.load(Ordering::Relaxed) && lp != 0 {
            let kb = &*(lp as *const KBDLLHOOKSTRUCT);
            if kb.dwExtraInfo != RUSTSTART_MASK_EXTRA {
                let vk = kb.vkCode as u16;
                let msg = wp as u32;
                let is_win = vk == VK_LWIN || vk == VK_RWIN;
                if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
                    if vk == VK_ESCAPE
                        && LAUNCHER_VISIBLE.load(Ordering::Relaxed)
                        && !SUPPRESS_BLUR.load(Ordering::Relaxed)
                    {
                        let h = HOOK_HWND.load(Ordering::Relaxed);
                        if h != 0 {
                            PostMessageW(h as HWND, WM_HIDE_LAUNCHER, 0, 0);
                            return 1;
                        }
                    }
                    if is_win {
                        if !WIN_DOWN.swap(true, Ordering::SeqCst) {
                            WIN_COMBO.store(false, Ordering::SeqCst);
                        }
                    } else if WIN_DOWN.load(Ordering::Relaxed) {
                        WIN_COMBO.store(true, Ordering::SeqCst);
                    }
                } else if (msg == WM_KEYUP || msg == WM_SYSKEYUP) && is_win {
                    let was_down = WIN_DOWN.swap(false, Ordering::SeqCst);
                    let was_combo = WIN_COMBO.swap(false, Ordering::SeqCst);
                    if was_down && !was_combo {
                        // Mask solo Win release so native Start Menu never opens, then toggle RustStart.
                        send_start_mask_key();
                        let h = HOOK_HWND.load(Ordering::Relaxed);
                        if h != 0 {
                            PostMessageW(h as HWND, WM_TOGGLE_SHOW, 0, 0);
                        }
                    }
                }
            }
        }
        CallNextHookEx(null_mut(), code, wp, lp)
    }

    unsafe extern "system" fn ll_mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if code >= 0 && lp != 0 {
            let msg = wp as u32;
            let ms = &*(lp as *const MSLLHOOKSTRUCT);
            if CAPTURE_WIN_KEY.load(Ordering::Relaxed) {
                if msg == WM_LBUTTONDOWN && point_hits_any_start_button(ms.pt) {
                    SWALLOW_START_UP.store(true, Ordering::SeqCst);
                    let h = HOOK_HWND.load(Ordering::Relaxed);
                    if h != 0 {
                        PostMessageW(h as HWND, WM_TOGGLE_SHOW, 0, 0);
                    }
                    return 1;
                }
                if msg == WM_LBUTTONUP && SWALLOW_START_UP.swap(false, Ordering::SeqCst) {
                    return 1;
                }
            }
            if (msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN || msg == WM_MBUTTONDOWN)
                && LAUNCHER_VISIBLE.load(Ordering::Relaxed)
                && !SUPPRESS_BLUR.load(Ordering::Relaxed)
            {
                let h = HOOK_HWND.load(Ordering::Relaxed);
                if h != 0 {
                    let mut rc: RECT = std::mem::zeroed();
                    if GetWindowRect(h as HWND, &mut rc) != 0
                        && !in_rect(ms.pt, rc)
                        && !point_hits_any_start_button(ms.pt)
                    {
                        PostMessageW(h as HWND, WM_HIDE_LAUNCHER, 0, 0);
                    }
                }
            }
        }
        CallNextHookEx(null_mut(), code, wp, lp)
    }

    const IDM_ROW_LAUNCH: usize = 2001;
    const IDM_ROW_PIN: usize = 2002;
    const IDM_ROW_LOCATION: usize = 2003;
    const IDM_ROW_UNINSTALL: usize = 2004;

    const IDM_PWR_LOCK: usize = 3001;
    const IDM_PWR_SLEEP: usize = 3002;
    const IDM_PWR_HIBERNATE: usize = 3003;
    const IDM_PWR_RESTART: usize = 3004;
    const IDM_PWR_SHUTDOWN: usize = 3005;

    const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const RUN_VALUE: &str = "RustStart";

    const WIN_W_96: i32 = 620;
    const WIN_H_96: i32 = 548;
    const PAD_96: i32 = 24;
    const SEARCH_H_96: i32 = 38;
    const HDR_H_96: i32 = 30;
    const FOOTER_H_96: i32 = 54;
    const GRID_COLS: usize = 6;
    const TILE_H_96: i32 = 88;

    fn px(dpi: i32, v: i32) -> i32 {
        (v * dpi + 48) / 96
    }

    fn to_wide(s: &str) -> Vec<u16> {
        let mut out: Vec<u16> = s.encode_utf16().collect();
        out.push(0);
        out
    }

    fn make_rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    fn in_rect(pt: POINT, rc: RECT) -> bool {
        pt.x >= rc.left && pt.x < rc.right && pt.y >= rc.top && pt.y < rc.bottom
    }

    fn point_from_lparam(lp: LPARAM) -> POINT {
        let u = lp as usize;
        POINT {
            x: (u & 0xFFFF) as u16 as i16 as i32,
            y: ((u >> 16) & 0xFFFF) as u16 as i16 as i32,
        }
    }

    fn now_unix() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    fn is_light_theme() -> bool {
        unsafe {
            let subkey =
                to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
            let value = to_wide("AppsUseLightTheme");
            let mut data: u32 = 0;
            let mut size = size_of::<u32>() as u32;
            let rc = RegGetValueW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_DWORD,
                null_mut(),
                (&mut data as *mut u32).cast(),
                &mut size,
            );
            rc == 0 && data != 0
        }
    }

    unsafe fn is_autostart_enabled() -> bool {
        let sub = to_wide(RUN_KEY);
        let val = to_wide(RUN_VALUE);
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return false;
        }
        let mut ty: u32 = 0;
        let mut sz: u32 = 0;
        let ok = RegQueryValueExW(hkey, val.as_ptr(), null(), &mut ty, null_mut(), &mut sz) == 0;
        RegCloseKey(hkey);
        ok
    }

    unsafe fn set_autostart(enable: bool) {
        let sub = to_wide(RUN_KEY);
        let val = to_wide(RUN_VALUE);
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_SET_VALUE, &mut hkey) != 0 {
            return;
        }
        if enable {
            let mut buf = [0u16; MAX_PATH as usize];
            let len = GetModuleFileNameW(null_mut(), buf.as_mut_ptr(), buf.len() as u32) as usize;
            if len > 0 {
                let exe = String::from_utf16_lossy(&buf[..len]);
                let quoted = to_wide(&format!("\"{exe}\""));
                RegSetValueExW(
                    hkey,
                    val.as_ptr(),
                    0,
                    REG_SZ,
                    quoted.as_ptr().cast::<u8>(),
                    (quoted.len() * 2) as u32,
                );
            }
        } else {
            RegDeleteValueW(hkey, val.as_ptr());
        }
        RegCloseKey(hkey);
    }

    #[derive(Clone, Copy)]
    struct Palette {
        bg: u32,
        footer_bg: u32,
        pill_bg: u32,
        search_bg: u32,
        border: u32,
        tile_hover: u32,
        tile_sel: u32,
        text: u32,
        muted: u32,
        accent: u32,
    }

    // Matches Windows 11 / Start11 neutral dark charcoal palette (BGR format)
    const DARK_PAL: Palette = Palette {
        bg: 0x001F_1F1F,
        footer_bg: 0x0017_1717,
        pill_bg: 0x002B_2B2B,
        search_bg: 0x000D_0D0D,
        border: 0x0033_3333,
        tile_hover: 0x002C_2C2C,
        tile_sel: 0x0038_3838,
        text: 0x00F3_F3F3,
        muted: 0x009E_9E9E,
        accent: 0x00F8_BD38,
    };

    const LIGHT_PAL: Palette = Palette {
        bg: 0x00F3_F3F3,
        footer_bg: 0x00EA_EAEA,
        pill_bg: 0x00E4_E4E4,
        search_bg: 0x00FF_FFFF,
        border: 0x00D6_D6D6,
        tile_hover: 0x00E6_E6E6,
        tile_sel: 0x00DC_E8F8,
        text: 0x001A_1A1A,
        muted: 0x0066_6666,
        accent: 0x00C6_680A,
    };

    #[derive(Clone, Copy)]
    enum FooterKind {
        Files,
        Downloads,
        Settings,
        Power,
    }

    struct FooterBtn {
        label: &'static str,
        kind: FooterKind,
        rc: RECT,
    }

    struct PendingIndex {
        entries: Vec<AppEntry>,
        icons: Vec<(String, usize)>,
        usage_counts: Vec<(String, u32)>,
    }

    struct AppRuntime {
        hwnd: HWND,
        edit_hwnd: HWND,
        old_edit_proc: WNDPROC,
        dpi: i32,
        light: bool,
        br_input: HBRUSH,
        font_search: HFONT,
        font_hdr: HFONT,
        font_tile: HFONT,
        font_small: HFONT,
        user_display: String,
        visible: bool,
        suppress_blur: bool,
        tab: ViewTab,
        sort_order: SortOrder,
        query: String,
        entries: Vec<AppEntry>,
        ranked: Vec<RankedEntry>,
        selected: usize,
        scroll_row: usize,
        hover_tile: Option<usize>,
        hover_tab: Option<ViewTab>,
        hover_sort_btn: bool,
        hover_footer: Option<usize>,
        state: LauncherState,
        state_path: PathBuf,
        cache_path: PathBuf,
        icon_cache: HashMap<String, HICON>,
        pending: Arc<Mutex<Option<PendingIndex>>>,
    }

    thread_local! {
        static APP: RefCell<Option<AppRuntime>> = const { RefCell::new(None) };
    }

    fn with_app<R>(f: impl FnOnce(&mut AppRuntime) -> R) -> Option<R> {
        APP.with(|cell| {
            let mut b = cell.try_borrow_mut().ok()?;
            b.as_mut().map(f)
        })
    }

    fn scan_shortcuts_dir(
        dir: &Path,
        root_label: &str,
        source: EntrySource,
        out: &mut Vec<AppEntry>,
    ) {
        let Ok(rd) = fs::read_dir(dir) else {
            return;
        };
        for item in rd.flatten() {
            let path = item.path();
            if path.is_dir() {
                let folder = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(root_label);
                scan_shortcuts_dir(&path, folder, source, out);
                continue;
            }
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if ext != "lnk" && ext != "url" {
                continue;
            }
            if ext == "url" && !root_label.eq_ignore_ascii_case("Steam") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if is_junk_shortcut(stem) {
                continue;
            }
            let full = path.to_string_lossy().to_string();
            let mut url_icon = None;
            if ext == "url" {
                if let Ok(txt) = fs::read_to_string(&path) {
                    for line in txt.lines() {
                        if let Some(rest) = line.strip_prefix("IconFile=").or_else(|| line.strip_prefix("iconfile=")) {
                            let f = rest.trim();
                            if !f.is_empty() && Path::new(f).exists() {
                                url_icon = Some(f.to_string());
                                break;
                            }
                        }
                    }
                }
            }
            let kind = classify_entry_kind(stem, root_label, None);
            out.push(AppEntry {
                id: format!("lnk:{}", full.to_ascii_lowercase()),
                name: stem.trim().to_string(),
                subtitle: root_label.to_string(),
                launch: LaunchTarget::Shortcut(full),
                source,
                kind,
                icon_path: url_icon,
                keywords: String::new(),
            });
        }
    }

    struct LnkMeta {
        target: String,
        args: String,
        icon: String,
        exists: bool,
    }

    fn scan_start_apps_lnk_and_usage_powershell(
        lnk_paths: &[String],
    ) -> (Vec<AppEntry>, HashMap<String, LnkMeta>, HashMap<String, u32>) {
        // Write a clean UTF-8 .ps1 script and JSON output file to avoid CLI quoting/encoding issues.
        let tmp_dir = env::temp_dir();
        let tmp_list = tmp_dir.join("ruststart_lnks.txt");
        let tmp_ps1 = tmp_dir.join("ruststart_idx.ps1");
        let tmp_out = tmp_dir.join("ruststart_idx.json");

        let _ = fs::write(&tmp_list, lnk_paths.join("\n"));
        let ps1_code = r#"param([string]$LnkList, [string]$OutJson)
function Rot13([string]$s) {
  $c = $s.ToCharArray()
  for ($i = 0; $i -lt $c.Length; $i++) {
    $v = [int]$c[$i]
    if ($v -ge 65 -and $v -le 90) { $c[$i] = [char]((($v - 65 + 13) % 26) + 65) }
    elseif ($v -ge 97 -and $v -le 122) { $c[$i] = [char]((($v - 97 + 13) % 26) + 97) }
  }
  return (-join $c)
}
$apps = @(Get-StartApps | Where-Object {
  $id = [string]$_.AppID
  if ($id -match '^[A-Za-z]:\\') { Test-Path -LiteralPath $id } else { $true }
} | Select-Object Name, AppID)
$lnks = @{}
if ($LnkList -and (Test-Path -LiteralPath $LnkList)) {
  $ws = New-Object -ComObject WScript.Shell
  foreach ($p in (Get-Content -LiteralPath $LnkList -Encoding UTF8)) {
    if (-not $p) { continue }
    try {
      $sc = $ws.CreateShortcut($p)
      $t = [System.Environment]::ExpandEnvironmentVariables([string]$sc.TargetPath)
      $ar = ([string]$sc.Arguments).Trim()
      $ic = [System.Environment]::ExpandEnvironmentVariables([string]$sc.IconLocation)
      $ex = $true
      if ($t -and -not $t.Contains("%")) { $ex = Test-Path -LiteralPath $t }
      $lnks[$p.ToLowerInvariant()] = @{ t = $t; a = $ar; i = $ic; e = $ex }
    } catch {}
  }
}
$ua = @{}
Get-ChildItem "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist" -ErrorAction SilentlyContinue | ForEach-Object {
  $ck = Join-Path $_.PSPath "Count"
  if (Test-Path -LiteralPath $ck) {
    (Get-ItemProperty -LiteralPath $ck).PSObject.Properties | Where-Object { $_.Name -notlike "PS*" -and $_.Value -is [byte[]] -and $_.Value.Length -ge 68 } | ForEach-Object {
      $n = Rot13 $_.Name
      $cnt = [BitConverter]::ToUInt32($_.Value, 4)
      if ($cnt -gt 0) { $ua[$n] = $cnt }
    }
  }
}
$s11 = Get-ItemProperty "HKCU:\Software\Stardock\Start8\Start8.ini\PopularData" -ErrorAction SilentlyContinue
if ($s11) {
  $s11c = @{}
  foreach ($prop in $s11.PSObject.Properties) {
    if ($prop.Name -like "PS*") { continue }
    $parts = ([string]$prop.Value) -split "\|"
    if ($parts.Length -ge 5 -and $parts[4]) {
      $nm = $parts[4].Trim().ToLowerInvariant()
      if ($nm) { $s11c[$nm] = [int]$s11c[$nm] + 1 }
    }
  }
  foreach ($k in $s11c.Keys) {
    $prev = if ($ua.ContainsKey($k)) { [int]$ua[$k] } else { 0 }
    if ($s11c[$k] -gt $prev) { $ua[$k] = $s11c[$k] }
  }
}
$json = @{ apps = $apps; lnks = $lnks; ua = $ua } | ConvertTo-Json -Depth 4 -Compress
[System.IO.File]::WriteAllText($OutJson, $json, [System.Text.UTF8Encoding]::new($false))
"#;
        if fs::write(&tmp_ps1, ps1_code).is_err() {
            let _ = fs::remove_file(&tmp_list);
            return (Vec::new(), HashMap::new(), HashMap::new());
        }

        let status = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&tmp_ps1)
            .arg("-LnkList")
            .arg(&tmp_list)
            .arg("-OutJson")
            .arg(&tmp_out)
            .creation_flags(CREATE_NO_WINDOW)
            .status();

        let raw = if matches!(status, Ok(s) if s.success()) {
            fs::read_to_string(&tmp_out).unwrap_or_default()
        } else {
            String::new()
        };
        let _ = fs::remove_file(&tmp_list);
        let _ = fs::remove_file(&tmp_ps1);
        let _ = fs::remove_file(&tmp_out);

        let Ok(val) = serde_json::from_str::<serde_json::Value>(raw.trim()) else {
            return (Vec::new(), HashMap::new(), HashMap::new());
        };

        let mut entries = Vec::new();
        if let Some(arr) = val.get("apps").and_then(serde_json::Value::as_array) {
            entries.reserve(arr.len());
            for item in arr {
                let name = item
                    .get("Name")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .trim();
                let app_id = item
                    .get("AppID")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .trim();
                let app_low = app_id.to_ascii_lowercase();
                if name.is_empty()
                    || app_id.is_empty()
                    || is_junk_shortcut(name)
                    || app_low.starts_with("http://")
                    || app_low.starts_with("https://")
                {
                    continue;
                }
                let kind = classify_entry_kind(name, "App", Some(app_id));
                entries.push(AppEntry {
                    id: format!("aumid:{}", app_id.to_ascii_lowercase()),
                    name: name.to_string(),
                    subtitle: "App".to_string(),
                    launch: LaunchTarget::AppModelId(app_id.to_string()),
                    source: EntrySource::AppsFolder,
                    kind,
                    icon_path: None,
                    keywords: String::new(),
                });
            }
        }

        let mut lnk_meta: HashMap<String, LnkMeta> = HashMap::new();
        if let Some(obj) = val.get("lnks").and_then(serde_json::Value::as_object) {
            for (k, v) in obj {
                let target = v
                    .get("t")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let args = v
                    .get("a")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let icon = v
                    .get("i")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let exists = v.get("e").and_then(serde_json::Value::as_bool).unwrap_or(true);
                lnk_meta.insert(k.clone(), LnkMeta { target, args, icon, exists });
            }
        }

        let mut ua_counts: HashMap<String, u32> = HashMap::new();
        if let Some(obj) = val.get("ua").and_then(serde_json::Value::as_object) {
            for (k, v) in obj {
                let Some(c) = v.as_u64().map(|n| n.min(u64::from(u32::MAX)) as u32) else {
                    continue;
                };
                if c == 0 {
                    continue;
                }
                let cleaned = k.trim_start_matches("|!").to_ascii_lowercase();
                let entry_key = if cleaned.contains('!')
                    || (!cleaned.contains('\\')
                        && !cleaned.contains('/')
                        && !cleaned.ends_with(".exe")
                        && !cleaned.ends_with(".lnk"))
                {
                    cleaned
                } else {
                    Path::new(&cleaned)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_string()
                };
                if !entry_key.is_empty() {
                    let slot = ua_counts.entry(entry_key).or_insert(0);
                    *slot = (*slot).max(c);
                }
            }
        }

        (entries, lnk_meta, ua_counts)
    }

    fn scan_desktop_shortcuts(dir: &Path, out: &mut Vec<AppEntry>) {
        let Ok(rd) = fs::read_dir(dir) else {
            return;
        };
        for item in rd.flatten() {
            let path = item.path();
            if !path.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if ext != "lnk" {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if is_junk_shortcut(stem) {
                continue;
            }
            let full = path.to_string_lossy().to_string();
            let kind = classify_entry_kind(stem, "Desktop", None);
            out.push(AppEntry {
                id: format!("lnk:{}", full.to_ascii_lowercase()),
                name: stem.trim().to_string(),
                subtitle: "Desktop".to_string(),
                launch: LaunchTarget::Shortcut(full),
                source: EntrySource::Desktop,
                kind,
                icon_path: None,
                keywords: String::new(),
            });
        }
    }

    fn scan_fast_local_entries() -> Vec<AppEntry> {
        let mut entries = Vec::new();
        if let Ok(appdata) = env::var("APPDATA") {
            let user_sm = PathBuf::from(&appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs");
            scan_shortcuts_dir(&user_sm, "Start Menu", EntrySource::StartMenuUser, &mut entries);
        }
        if let Ok(progdata) = env::var("PROGRAMDATA") {
            let common_sm = PathBuf::from(&progdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs");
            scan_shortcuts_dir(
                &common_sm,
                "All Programs",
                EntrySource::StartMenuCommon,
                &mut entries,
            );
        }
        if let Ok(public_dir) = env::var("PUBLIC") {
            let pub_desk = PathBuf::from(&public_dir).join("Desktop");
            scan_desktop_shortcuts(&pub_desk, &mut entries);
        }
        if let Ok(profile) = env::var("USERPROFILE") {
            let user_desk = PathBuf::from(&profile).join("Desktop");
            scan_desktop_shortcuts(&user_desk, &mut entries);
        }
        entries.extend(windows_settings_entries());
        deduplicate_entries(entries)
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn SetProcessWorkingSetSize(
            h_process: *mut c_void,
            dw_minimum_working_set_size: usize,
            dw_maximum_working_set_size: usize,
        ) -> i32;
    }

    fn trim_working_set() {
        unsafe {
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }

    #[repr(C)]
    #[allow(dead_code)]
    struct ShellItemImageFactoryVtbl {
        query_interface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_image: unsafe extern "system" fn(*mut c_void, SIZE, i32, *mut HBITMAP) -> i32,
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHCreateItemFromParsingName(
            psz_path: *const u16,
            pbc: *mut c_void,
            riid: *const GUID,
            ppv: *mut *mut c_void,
        ) -> i32;
    }

    const IID_ISHELL_ITEM_IMAGE_FACTORY: GUID = GUID {
        data1: 0xbcc1_8b79,
        data2: 0xba16,
        data3: 0x442f,
        data4: [0x80, 0xc4, 0x8a, 0x59, 0xc3, 0x0c, 0x46, 0x3b],
    };

    const SETTINGS_AUMID: &str =
        "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";

    fn extract_appsfolder_icon(aumid: &str) -> usize {
        let parsing = format!("shell:AppsFolder\\{aumid}");
        let wide = to_wide(&parsing);
        unsafe {
            let mut factory: *mut c_void = null_mut();
            let hr = SHCreateItemFromParsingName(
                wide.as_ptr(),
                null_mut(),
                &IID_ISHELL_ITEM_IMAGE_FACTORY,
                &mut factory,
            );
            if hr < 0 || factory.is_null() {
                return 0;
            }
            let vtbl = *(factory as *const *const ShellItemImageFactoryVtbl);
            let mut hbmp: HBITMAP = null_mut();
            // SIIGBF_ICONONLY (0x04) gives clean transparent UWP/Store/PWA icons with no shortcut arrows
            let mut img_hr =
                ((*vtbl).get_image)(factory, SIZE { cx: 64, cy: 64 }, 0x04, &mut hbmp);
            if img_hr < 0 || hbmp.is_null() {
                img_hr = ((*vtbl).get_image)(factory, SIZE { cx: 64, cy: 64 }, 0x00, &mut hbmp);
            }
            ((*vtbl).release)(factory);
            if img_hr < 0 || hbmp.is_null() {
                return 0;
            }
            let mut bm: BITMAP = std::mem::zeroed();
            let got = GetObjectW(
                hbmp,
                size_of::<BITMAP>() as i32,
                (&mut bm as *mut BITMAP).cast(),
            );
            let (w, h) = if got != 0 && bm.bmWidth > 0 && bm.bmHeight > 0 {
                (bm.bmWidth, bm.bmHeight)
            } else {
                (64, 64)
            };
            let mask = CreateBitmap(w, h, 1, 1, null());
            let ii = ICONINFO {
                fIcon: 1,
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: mask,
                hbmColor: hbmp,
            };
            let hicon = CreateIconIndirect(&ii);
            if !mask.is_null() {
                DeleteObject(mask);
            }
            DeleteObject(hbmp);
            if hicon.is_null() {
                0
            } else {
                hicon as usize
            }
        }
    }

    fn load_icon_from_spec(spec: &str) -> usize {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return 0;
        }
        // Handle "C:\path\file.ico,0" or "C:\Windows\System32\shell32.dll,-15"
        if let Some((file_part, idx_part)) = trimmed.rsplit_once(',') {
            let f = file_part.trim().trim_matches('"');
            if !f.is_empty() && Path::new(f).exists() {
                if let Ok(idx) = idx_part.trim().parse::<i32>() {
                    let wide = to_wide(f);
                    let mut large: HICON = null_mut();
                    let n = unsafe { ExtractIconExW(wide.as_ptr(), idx, &mut large, null_mut(), 1) };
                    if n > 0 && !large.is_null() {
                        return large as usize;
                    }
                }
            }
        }
        let clean = trimmed.trim_matches('"');
        if clean.is_empty() || !Path::new(clean).exists() {
            return 0;
        }
        let wide = to_wide(clean);
        // Try direct ExtractIconExW first (crisp icon without Windows shortcut arrow overlay)
        let mut large: HICON = null_mut();
        let n = unsafe { ExtractIconExW(wide.as_ptr(), 0, &mut large, null_mut(), 1) };
        if n > 0 && !large.is_null() {
            return large as usize;
        }
        // Never ask SHGetFileInfoW directly on a .lnk file (that draws a Windows shortcut arrow overlay).
        if clean.to_ascii_lowercase().ends_with(".lnk") {
            return 0;
        }
        unsafe {
            let mut sfi: SHFILEINFOW = std::mem::zeroed();
            let ok = SHGetFileInfoW(
                wide.as_ptr(),
                0,
                &mut sfi,
                size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            );
            if ok != 0 && !sfi.hIcon.is_null() {
                sfi.hIcon as usize
            } else {
                0
            }
        }
    }

    fn extract_icon_for_entry(entry: &AppEntry) -> usize {
        if let Some(ref ip) = entry.icon_path {
            let h = load_icon_from_spec(ip);
            if h != 0 {
                return h;
            }
        }
        match &entry.launch {
            LaunchTarget::Shortcut(path) => load_icon_from_spec(path),
            LaunchTarget::AppModelId(aumid) => extract_appsfolder_icon(aumid),
            LaunchTarget::Uri(_) => extract_appsfolder_icon(SETTINGS_AUMID),
            LaunchTarget::SystemAction(_) => 0,
        }
    }

    fn spawn_full_index_refresh(
        hwnd: HWND,
        pending: Arc<Mutex<Option<PendingIndex>>>,
        cache_path: PathBuf,
    ) {
        if INDEX_REFRESHING.swap(true, Ordering::SeqCst) {
            return;
        }
        let hwnd_addr = hwnd as usize;
        thread::spawn(move || {
            let local_entries = scan_fast_local_entries();
            let lnk_paths: Vec<String> = local_entries
                .iter()
                .filter_map(|e| match &e.launch {
                    LaunchTarget::Shortcut(p) if p.to_ascii_lowercase().ends_with(".lnk") => {
                        Some(p.clone())
                    }
                    _ => None,
                })
                .collect();

            let (ps_apps, lnk_meta, ua_counts) =
                scan_start_apps_lnk_and_usage_powershell(&lnk_paths);

            let mut entries: Vec<AppEntry> = Vec::with_capacity(local_entries.len() + ps_apps.len());
            // Deduplicate identical zero-arg .lnk shortcuts pointing to the exact same .exe
            // (e.g. "TPFanControl" and "Fan Control (TPFanControl)" -> keep cleaner shorter name).
            let mut seen_zero_arg_exe: HashMap<String, usize> = HashMap::new();
            let mut dropped_dup_names: HashSet<String> = HashSet::new();
            for mut e in local_entries {
                let mut zero_arg_target: Option<String> = None;
                if let LaunchTarget::Shortcut(ref p) = e.launch {
                    if let Some(meta) = lnk_meta.get(&p.to_ascii_lowercase()) {
                        // Drop dead shortcuts whose target .exe was deleted (e.g. old C Battery.lnk)
                        if !meta.exists {
                            continue;
                        }
                        let target_opt = (!meta.target.is_empty()).then_some(meta.target.as_str());
                        e.kind = classify_entry_kind(&e.name, &e.subtitle, target_opt);

                        if meta.args.is_empty() && !meta.target.is_empty() {
                            let tl = meta.target.to_ascii_lowercase();
                            let fname = tl.rsplit(['\\', '/']).next().unwrap_or("");
                            let shared_hosts = [
                                "chrome.exe",
                                "chrome_proxy.exe",
                                "msedge.exe",
                                "msedge_proxy.exe",
                                "cmd.exe",
                                "powershell.exe",
                                "pwsh.exe",
                                "wt.exe",
                                "explorer.exe",
                                "mmc.exe",
                                "rundll32.exe",
                                "control.exe",
                            ];
                            if tl.ends_with(".exe") && !shared_hosts.contains(&fname) {
                                zero_arg_target = Some(tl);
                            }
                        }

                        // Prefer explicit custom IconLocation if valid, otherwise the target .exe directly
                        let custom_icon = if !meta.icon.is_empty() && !meta.icon.starts_with(',') {
                            let f = meta
                                .icon
                                .rsplit_once(',')
                                .map(|(fp, _)| fp.trim())
                                .unwrap_or(meta.icon.trim());
                            if !f.is_empty() && Path::new(f).exists() {
                                Some(meta.icon.clone())
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        e.icon_path = custom_icon.or_else(|| {
                            (!meta.target.is_empty()).then(|| meta.target.clone())
                        });
                    }
                }
                if let Some(tkey) = zero_arg_target {
                    if let Some(&prev_idx) = seen_zero_arg_exe.get(&tkey) {
                        if e.name.len() < entries[prev_idx].name.len() {
                            dropped_dup_names.insert(entries[prev_idx].normalized_name());
                            entries[prev_idx] = e;
                        } else {
                            dropped_dup_names.insert(e.normalized_name());
                        }
                        continue;
                    }
                    seen_zero_arg_exe.insert(tkey, entries.len());
                }
                entries.push(e);
            }
            entries.extend(
                ps_apps
                    .into_iter()
                    .filter(|e| !dropped_dup_names.contains(&e.normalized_name())),
            );
            let dedup = deduplicate_entries(entries);
            let _ = save_app_cache(&cache_path, &dedup);

            let mut usage_counts = Vec::new();
            for e in &dedup {
                let mut best = 0u32;
                if let LaunchTarget::AppModelId(ref aumid) = e.launch {
                    if let Some(&c) = ua_counts.get(&aumid.to_ascii_lowercase()) {
                        best = best.max(c);
                    }
                }
                if let Some(&c) = ua_counts.get(&e.normalized_name()) {
                    best = best.max(c);
                }
                if let Some(ref ip) = e.icon_path {
                    let f = ip.rsplit_once(',').map(|(fp, _)| fp.trim()).unwrap_or(ip.trim());
                    if let Some(stem) = Path::new(f).file_stem().and_then(|s| s.to_str()) {
                        if let Some(&c) = ua_counts.get(&stem.to_ascii_lowercase()) {
                            best = best.max(c);
                        }
                    }
                }
                if best > 0 {
                    usage_counts.push((e.id.clone(), best));
                }
            }

            // Extract all 32x32 app icons off the UI thread with COM STA initialized.
            let com_ok = unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0 };
            let mut icons = Vec::with_capacity(dedup.len());
            for e in &dedup {
                let h = extract_icon_for_entry(e);
                if h != 0 {
                    icons.push((e.id.clone(), h));
                }
            }
            if com_ok {
                unsafe {
                    CoUninitialize();
                }
            }

            if let Ok(mut guard) = pending.lock() {
                if let Some(old) = guard.replace(PendingIndex {
                    entries: dedup,
                    icons,
                    usage_counts,
                }) {
                    for (_, h) in old.icons {
                        if h != 0 {
                            unsafe {
                                DestroyIcon(h as HICON);
                            }
                        }
                    }
                }
            }
            LAST_INDEX_UNIX.store(now_unix(), Ordering::SeqCst);
            INDEX_REFRESHING.store(false, Ordering::SeqCst);
            unsafe {
                PostMessageW(hwnd_addr as HWND, WM_APPS_READY, 0, 0);
            }
        });
    }

    /// Event-driven kernel directory watcher on Start Menu Programs folders (0 ms idle CPU).
    /// Automatically refreshes the app index ~1.5s after any installer creates or removes shortcuts.
    fn spawn_start_menu_watcher(
        hwnd: HWND,
        pending: Arc<Mutex<Option<PendingIndex>>>,
        cache_path: PathBuf,
    ) {
        let hwnd_addr = hwnd as usize;
        thread::spawn(move || unsafe {
            let mut watch_dirs: Vec<(PathBuf, i32)> = Vec::new();
            if let Ok(appdata) = env::var("APPDATA") {
                let p = PathBuf::from(appdata)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs");
                if p.exists() {
                    watch_dirs.push((p, 1));
                }
            }
            if let Ok(progdata) = env::var("PROGRAMDATA") {
                let p = PathBuf::from(progdata)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs");
                if p.exists() {
                    watch_dirs.push((p, 1));
                }
            }
            if let Ok(public_dir) = env::var("PUBLIC") {
                let p = PathBuf::from(public_dir).join("Desktop");
                if p.exists() {
                    watch_dirs.push((p, 0));
                }
            }
            if let Ok(profile) = env::var("USERPROFILE") {
                let p = PathBuf::from(profile).join("Desktop");
                if p.exists() {
                    watch_dirs.push((p, 0));
                }
            }
            let flags = FILE_NOTIFY_CHANGE_FILE_NAME
                | FILE_NOTIFY_CHANGE_DIR_NAME
                | FILE_NOTIFY_CHANGE_LAST_WRITE;
            let mut handles: Vec<HANDLE> = Vec::new();
            for (d, subtree) in &watch_dirs {
                let w = to_wide(&d.to_string_lossy());
                let h = FindFirstChangeNotificationW(w.as_ptr(), *subtree, flags);
                if !h.is_null() && h != INVALID_HANDLE_VALUE {
                    handles.push(h);
                }
            }
            if handles.is_empty() {
                return;
            }
            loop {
                let res = WaitForMultipleObjects(
                    handles.len() as u32,
                    handles.as_ptr(),
                    0,
                    INFINITE,
                );
                if HOOK_HWND.load(Ordering::Relaxed) == 0 {
                    break;
                }
                let idx = res.wrapping_sub(WAIT_OBJECT_0) as usize;
                if idx >= handles.len() {
                    break;
                }
                let _ = FindNextChangeNotification(handles[idx]);
                // Coalesce burst writes from installers (1.5s quiet window) before refreshing once.
                loop {
                    let burst = WaitForMultipleObjects(
                        handles.len() as u32,
                        handles.as_ptr(),
                        0,
                        1500,
                    );
                    if burst == WAIT_TIMEOUT {
                        break;
                    }
                    let bidx = burst.wrapping_sub(WAIT_OBJECT_0) as usize;
                    if bidx < handles.len() {
                        let _ = FindNextChangeNotification(handles[bidx]);
                    } else {
                        break;
                    }
                }
                if HOOK_HWND.load(Ordering::Relaxed) == 0 {
                    break;
                }
                spawn_full_index_refresh(
                    hwnd_addr as HWND,
                    Arc::clone(&pending),
                    cache_path.clone(),
                );
            }
            for h in handles {
                let _ = FindCloseChangeNotification(h);
            }
        });
    }

    fn mk_font(dpi: i32, pt: i32, weight: i32) -> HFONT {
        let face = to_wide("Segoe UI");
        unsafe {
            CreateFontW(
                -px(dpi, pt),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                CLEARTYPE_QUALITY as u32,
                DEFAULT_PITCH as u32,
                face.as_ptr(),
            )
        }
    }

    fn monogram_color(name: &str) -> u32 {
        let palette: [u32; 6] = [
            0x00E6_9A38, // sky blue (BGR)
            0x00D8_8263, // indigo
            0x00A6_B82D, // teal
            0x0052_8AE8, // amber
            0x007A_67D9, // coral
            0x00A8_74B8, // plum
        ];
        let hash = name
            .bytes()
            .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
        palette[hash % palette.len()]
    }

    impl AppRuntime {
        fn pal(&self) -> Palette {
            if self.light {
                LIGHT_PAL
            } else {
                DARK_PAL
            }
        }

        fn resolve_light(&self) -> bool {
            match self.state.theme.as_str() {
                "light" => true,
                "dark" => false,
                _ => is_light_theme(),
            }
        }

        fn update_theme_resources(&mut self) {
            self.light = self.resolve_light();
            unsafe {
                if !self.br_input.is_null() {
                    DeleteObject(self.br_input);
                }
                self.br_input = CreateSolidBrush(self.pal().search_bg);
                let dark_val: i32 = if self.light { 0 } else { 1 };
                DwmSetWindowAttribute(
                    self.hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                    (&dark_val as *const i32).cast(),
                    size_of::<i32>() as u32,
                );
                let corner: u32 = DWMWCP_ROUND;
                DwmSetWindowAttribute(
                    self.hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    (&corner as *const u32).cast(),
                    size_of::<u32>() as u32,
                );
            }
        }

        fn win_w(&self) -> i32 {
            px(self.dpi, WIN_W_96)
        }

        fn win_h(&self) -> i32 {
            px(self.dpi, WIN_H_96)
        }

        fn pad(&self) -> i32 {
            px(self.dpi, PAD_96)
        }

        fn header_top(&self) -> i32 {
            px(self.dpi, PAD_96 + SEARCH_H_96 + 18)
        }

        fn grid_top(&self) -> i32 {
            self.header_top() + px(self.dpi, HDR_H_96 + 8)
        }

        fn grid_bottom(&self) -> i32 {
            self.win_h() - px(self.dpi, FOOTER_H_96 + 10)
        }

        fn tile_h(&self) -> i32 {
            px(self.dpi, TILE_H_96)
        }

        fn tile_w(&self) -> i32 {
            (self.win_w() - self.pad() * 2) / GRID_COLS as i32
        }

        fn visible_rows(&self) -> usize {
            ((self.grid_bottom() - self.grid_top()) / self.tile_h().max(1)).max(1) as usize
        }

        fn total_rows(&self) -> usize {
            self.ranked.len().div_ceil(GRID_COLS)
        }

        fn tab_rects(&self) -> (RECT, RECT, RECT, RECT) {
            let top = self.header_top() + 2;
            let h = px(self.dpi, 26);
            let pad = self.pad();
            let w1 = px(self.dpi, 56);
            let w2 = px(self.dpi, 64);
            let w3 = px(self.dpi, 56);
            let w4 = px(self.dpi, 78);
            let gap = px(self.dpi, 6);
            let x1 = pad;
            let x2 = x1 + w1 + gap;
            let x3 = x2 + w2 + gap;
            let x4 = x3 + w3 + gap;
            (
                make_rect(x1, top, x1 + w1, top + h),
                make_rect(x2, top, x2 + w2, top + h),
                make_rect(x3, top, x3 + w3, top + h),
                make_rect(x4, top, x4 + w4, top + h),
            )
        }

        fn sort_btn_rect(&self) -> RECT {
            let top = self.header_top() + 2;
            let h = px(self.dpi, 26);
            let w = px(self.dpi, 92);
            let right = self.win_w() - self.pad();
            make_rect(right - w, top, right, top + h)
        }

        fn footer_buttons(&self) -> Vec<FooterBtn> {
            let items: [(&'static str, FooterKind, i32); 4] = [
                ("Files", FooterKind::Files, 54),
                ("Downloads", FooterKind::Downloads, 82),
                ("Settings", FooterKind::Settings, 68),
                ("Power", FooterKind::Power, 58),
            ];
            let gap = px(self.dpi, 6);
            let ftop = self.win_h() - px(self.dpi, FOOTER_H_96);
            let top = ftop + px(self.dpi, 12);
            let bot = ftop + px(self.dpi, 42);
            let mut cursor_x = self.win_w() - self.pad();
            let mut out = Vec::with_capacity(items.len());
            for (label, kind, w96) in items.into_iter().rev() {
                let w = px(self.dpi, w96);
                out.push(FooterBtn {
                    label,
                    kind,
                    rc: make_rect(cursor_x - w, top, cursor_x, bot),
                });
                cursor_x -= w + gap;
            }
            out.reverse();
            out
        }

        fn tile_rect(&self, visual_row: usize, col: usize) -> RECT {
            let tw = self.tile_w();
            let th = self.tile_h();
            let x = self.pad() + (col as i32) * tw;
            let y = self.grid_top() + (visual_row as i32) * th;
            make_rect(x + 3, y + 3, x + tw - 3, y + th - 3)
        }

        fn hit_tile(&self, pt: POINT) -> Option<usize> {
            let pad = self.pad();
            if pt.x < pad || pt.x >= self.win_w() - pad {
                return None;
            }
            let top = self.grid_top();
            if pt.y < top || pt.y >= self.grid_bottom() {
                return None;
            }
            let col = ((pt.x - pad) / self.tile_w().max(1)) as usize;
            if col >= GRID_COLS {
                return None;
            }
            let vrow = ((pt.y - top) / self.tile_h().max(1)) as usize;
            let idx = (self.scroll_row + vrow) * GRID_COLS + col;
            if idx < self.ranked.len() {
                Some(idx)
            } else {
                None
            }
        }

        fn rebuild_ranked(&mut self) {
            self.ranked = rank_entries(
                &self.entries,
                &self.query,
                &self.state,
                self.tab,
                self.sort_order,
            );
            if self.ranked.is_empty() {
                self.selected = 0;
                self.scroll_row = 0;
            } else {
                self.selected = self.selected.min(self.ranked.len() - 1);
                self.ensure_selected_visible();
            }
        }

        fn ensure_selected_visible(&mut self) {
            let sel_row = self.selected / GRID_COLS;
            let vis = self.visible_rows();
            if sel_row < self.scroll_row {
                self.scroll_row = sel_row;
            } else if sel_row >= self.scroll_row + vis {
                self.scroll_row = sel_row + 1 - vis;
            }
            let max_scroll = self.total_rows().saturating_sub(vis);
            self.scroll_row = self.scroll_row.min(max_scroll);
        }

        fn calc_window_rect(&self) -> (i32, i32, i32, i32) {
            unsafe {
                let mut work: RECT = std::mem::zeroed();
                SystemParametersInfoW(
                    SPI_GETWORKAREA,
                    0,
                    (&mut work as *mut RECT).cast(),
                    0,
                );
                let w = self.win_w();
                let h = self.win_h();
                let margin = px(self.dpi, 12);
                let (x, y) = if self.state.position == "center" {
                    (
                        work.left + (work.right - work.left - w) / 2,
                        work.top + (work.bottom - work.top - h) / 2,
                    )
                } else if let Some(src) = start_button_rect() {
                    let desired_x = src.left.clamp(
                        work.left + margin,
                        (work.right - w - margin).max(work.left + margin),
                    );
                    let anchor_bottom = src.top.min(work.bottom);
                    (desired_x, (anchor_bottom - h - margin).max(work.top + margin))
                } else {
                    (work.left + margin, (work.bottom - h - margin).max(work.top + margin))
                };
                (x, y, w, h)
            }
        }

        fn prepare_show(&mut self) -> (HWND, HWND, i32, i32, i32, i32) {
            if self.resolve_light() != self.light {
                self.update_theme_resources();
            }
            self.query.clear();
            self.selected = 0;
            self.scroll_row = 0;
            self.hover_tile = None;
            self.hover_tab = None;
            self.hover_sort_btn = false;
            self.hover_footer = None;
            self.rebuild_ranked();
            self.visible = true;
            let (x, y, w, h) = self.calc_window_rect();
            (self.hwnd, self.edit_hwnd, x, y, w, h)
        }

        fn prepare_hide(&mut self) -> Option<HWND> {
            if !self.visible {
                return None;
            }
            self.visible = false;
            Some(self.hwnd)
        }

        fn take_launch_selected(&mut self) -> Option<(HWND, LaunchTarget)> {
            let ranked = self.ranked.get(self.selected)?;
            let entry = self.entries[ranked.index].clone();
            self.state.record_launch(&entry.id, now_unix());
            let _ = self.state.save_atomic(&self.state_path);
            self.visible = false;
            Some((self.hwnd, entry.launch))
        }

        fn toggle_pin_at(&mut self, ranked_idx: usize) -> Option<HWND> {
            let r = self.ranked.get(ranked_idx)?;
            let id = self.entries[r.index].id.clone();
            self.state.toggle_pin(&id);
            let _ = self.state.save_atomic(&self.state_path);
            self.rebuild_ranked();
            Some(self.hwnd)
        }
    }

    fn execute_system_action(hwnd: HWND, action: SystemAction) {
        unsafe {
            match action {
                SystemAction::Settings => {
                    let verb = to_wide("open");
                    let uri = to_wide("ms-settings:");
                    ShellExecuteW(null_mut(), verb.as_ptr(), uri.as_ptr(), null(), null(), SW_SHOWNORMAL);
                }
                SystemAction::Explorer => {
                    let verb = to_wide("open");
                    let exe = to_wide("explorer.exe");
                    ShellExecuteW(null_mut(), verb.as_ptr(), exe.as_ptr(), null(), null(), SW_SHOWNORMAL);
                }
                SystemAction::TaskManager => {
                    let verb = to_wide("open");
                    let exe = to_wide("taskmgr.exe");
                    ShellExecuteW(null_mut(), verb.as_ptr(), exe.as_ptr(), null(), null(), SW_SHOWNORMAL);
                }
                SystemAction::Terminal => {
                    let verb = to_wide("open");
                    let exe = to_wide("wt.exe");
                    ShellExecuteW(null_mut(), verb.as_ptr(), exe.as_ptr(), null(), null(), SW_SHOWNORMAL);
                }
                SystemAction::Lock => {
                    LockWorkStation();
                }
                SystemAction::Sleep => {
                    SetSuspendState(0, 0, 0);
                }
                SystemAction::Hibernate => {
                    if SetSuspendState(1, 0, 0) == 0 {
                        let verb = to_wide("open");
                        let exe = to_wide("shutdown.exe");
                        let args = to_wide("/h");
                        ShellExecuteW(
                            null_mut(),
                            verb.as_ptr(),
                            exe.as_ptr(),
                            args.as_ptr(),
                            null(),
                            SW_HIDE,
                        );
                    }
                }
                SystemAction::Restart => {
                    let msg = to_wide("Restart Windows now?");
                    let cap = to_wide("RustStart");
                    if MessageBoxW(hwnd, msg.as_ptr(), cap.as_ptr(), MB_YESNO | MB_ICONWARNING) == IDYES {
                        let verb = to_wide("open");
                        let exe = to_wide("shutdown.exe");
                        let args = to_wide("/r /t 0");
                        ShellExecuteW(null_mut(), verb.as_ptr(), exe.as_ptr(), args.as_ptr(), null(), SW_HIDE);
                    }
                }
                SystemAction::Shutdown => {
                    let msg = to_wide("Shut down Windows now?");
                    let cap = to_wide("RustStart");
                    if MessageBoxW(hwnd, msg.as_ptr(), cap.as_ptr(), MB_YESNO | MB_ICONWARNING) == IDYES {
                        let verb = to_wide("open");
                        let exe = to_wide("shutdown.exe");
                        let args = to_wide("/s /t 0");
                        ShellExecuteW(null_mut(), verb.as_ptr(), exe.as_ptr(), args.as_ptr(), null(), SW_HIDE);
                    }
                }
            }
        }
    }

    fn execute_launch_target(hwnd: HWND, target: &LaunchTarget) {
        unsafe {
            match target {
                LaunchTarget::Shortcut(path) => {
                    let verb = to_wide("open");
                    let file = to_wide(path);
                    ShellExecuteW(
                        null_mut(),
                        verb.as_ptr(),
                        file.as_ptr(),
                        null(),
                        null(),
                        SW_SHOWNORMAL,
                    );
                }
                LaunchTarget::AppModelId(aumid) => {
                    let verb = to_wide("open");
                    let exe = to_wide("explorer.exe");
                    let args = to_wide(&format!("shell:AppsFolder\\{aumid}"));
                    ShellExecuteW(
                        null_mut(),
                        verb.as_ptr(),
                        exe.as_ptr(),
                        args.as_ptr(),
                        null(),
                        SW_SHOWNORMAL,
                    );
                }
                LaunchTarget::Uri(uri) => {
                    let verb = to_wide("open");
                    let target = to_wide(uri);
                    ShellExecuteW(
                        null_mut(),
                        verb.as_ptr(),
                        target.as_ptr(),
                        null(),
                        null(),
                        SW_SHOWNORMAL,
                    );
                }
                LaunchTarget::SystemAction(act) => execute_system_action(hwnd, *act),
            }
        }
    }

    unsafe fn repaint_hwnd_now(hwnd: HWND) {
        if !hwnd.is_null() {
            InvalidateRect(hwnd, null(), 0);
            UpdateWindow(hwnd);
        }
    }

    unsafe fn show_launcher_outer() {
        let Some((hwnd, edit_hwnd, x, y, w, h)) = with_app(|a| a.prepare_show()) else {
            return;
        };
        LAUNCHER_VISIBLE.store(true, Ordering::SeqCst);
        let empty = to_wide("");
        SetWindowTextW(edit_hwnd, empty.as_ptr());
        SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, 0);
        ShowWindow(hwnd, SW_SHOW);
        // Reliably take foreground focus even when triggered from WH_KEYBOARD_LL / WH_MOUSE_LL.
        let fg = GetForegroundWindow();
        let cur_tid = GetCurrentThreadId();
        let fg_tid = if !fg.is_null() {
            GetWindowThreadProcessId(fg, null_mut())
        } else {
            0
        };
        let attached = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
        SetFocus(edit_hwnd);
        if attached {
            AttachThreadInput(cur_tid, fg_tid, 0);
        }
        repaint_hwnd_now(hwnd);
        // Quietly catch Microsoft Store / MSIX installs on open if >5 min since last index refresh.
        let last = LAST_INDEX_UNIX.load(Ordering::Relaxed);
        if last > 0 && now_unix().saturating_sub(last) >= 300 {
            if let Some((pending, cache_path)) =
                with_app(|a| (Arc::clone(&a.pending), a.cache_path.clone()))
            {
                spawn_full_index_refresh(hwnd, pending, cache_path);
            }
        }
    }

    unsafe fn hide_launcher_outer() {
        LAUNCHER_VISIBLE.store(false, Ordering::SeqCst);
        if let Some(hwnd) = with_app(|a| a.prepare_hide()).flatten() {
            ShowWindow(hwnd, SW_HIDE);
            trim_working_set();
        }
    }

    unsafe fn toggle_launcher_outer() {
        let is_vis = with_app(|a| a.visible).unwrap_or(false);
        if is_vis {
            hide_launcher_outer();
        } else {
            show_launcher_outer();
        }
    }

    unsafe fn launch_selected_outer() {
        if let Some((hwnd, target)) = with_app(|a| a.take_launch_selected()).flatten() {
            LAUNCHER_VISIBLE.store(false, Ordering::SeqCst);
            ShowWindow(hwnd, SW_HIDE);
            execute_launch_target(hwnd, &target);
            trim_working_set();
        }
    }

    unsafe fn sync_query_from_edit_outer() {
        let Some((hwnd, edit_hwnd)) = with_app(|a| (a.hwnd, a.edit_hwnd)) else {
            return;
        };
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(edit_hwnd, buf.as_mut_ptr(), buf.len() as i32) as usize;
        let next = String::from_utf16_lossy(&buf[..len]);
        let changed = with_app(|a| {
            if next != a.query {
                a.query = next;
                a.selected = 0;
                a.scroll_row = 0;
                a.hover_tile = None;
                a.rebuild_ranked();
                true
            } else {
                false
            }
        })
        .unwrap_or(false);
        if changed {
            repaint_hwnd_now(hwnd);
        }
    }

    unsafe fn show_power_menu(hwnd: HWND) {
        set_suppress_blur(true);
        let menu = CreatePopupMenu();
        if !menu.is_null() {
            let l1 = to_wide("Lock");
            let l2 = to_wide("Sleep");
            let l3 = to_wide("Hibernate");
            let l4 = to_wide("Restart");
            let l5 = to_wide("Shut Down");
            AppendMenuW(menu, MF_STRING, IDM_PWR_LOCK, l1.as_ptr());
            AppendMenuW(menu, MF_STRING, IDM_PWR_SLEEP, l2.as_ptr());
            AppendMenuW(menu, MF_STRING, IDM_PWR_HIBERNATE, l3.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, IDM_PWR_RESTART, l4.as_ptr());
            AppendMenuW(menu, MF_STRING, IDM_PWR_SHUTDOWN, l5.as_ptr());
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            let cmd = TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | 0x0100, pt.x, pt.y, 0, hwnd, null()) as usize;
            DestroyMenu(menu);
            let act = match cmd {
                IDM_PWR_LOCK => Some(SystemAction::Lock),
                IDM_PWR_SLEEP => Some(SystemAction::Sleep),
                IDM_PWR_HIBERNATE => Some(SystemAction::Hibernate),
                IDM_PWR_RESTART => Some(SystemAction::Restart),
                IDM_PWR_SHUTDOWN => Some(SystemAction::Shutdown),
                _ => None,
            };
            if let Some(a) = act {
                hide_launcher_outer();
                execute_system_action(hwnd, a);
            }
        }
        set_suppress_blur(false);
    }

    unsafe fn draw_launcher(app: &AppRuntime, hdc: HDC, rc: RECT) {
        let pal = app.pal();
        let bg_br = CreateSolidBrush(pal.bg);
        FillRect(hdc, &rc, bg_br);
        DeleteObject(bg_br);

        // Bottom footer band (Start11 style)
        let footer_top = rc.bottom - px(app.dpi, FOOTER_H_96);
        let footer_rc = make_rect(0, footer_top, rc.right, rc.bottom);
        let fbr = CreateSolidBrush(pal.footer_bg);
        FillRect(hdc, &footer_rc, fbr);
        DeleteObject(fbr);

        let border_pen = CreatePen(PS_SOLID, 1, pal.border);
        let old_pen = SelectObject(hdc, border_pen);
        MoveToEx(hdc, 0, footer_top, null_mut());
        LineTo(hdc, rc.right, footer_top);

        // Dark pill search bar at top
        let pad = app.pad();
        let sh = px(app.dpi, SEARCH_H_96);
        let pill_r = sh;
        let sbr = CreateSolidBrush(pal.search_bg);
        let old_br = SelectObject(hdc, sbr);
        RoundRect(hdc, pad, pad, rc.right - pad, pad + sh, pill_r, pill_r);
        SelectObject(hdc, old_br);
        DeleteObject(sbr);

        // Crisp magnifying glass icon inside search pill
        let glass_pen = CreatePen(PS_SOLID, px(app.dpi, 1).max(1), pal.muted);
        let prev_gp = SelectObject(hdc, glass_pen);
        let hollow_br = CreateSolidBrush(pal.search_bg);
        let prev_hb = SelectObject(hdc, hollow_br);
        let gx = pad + px(app.dpi, 14);
        let gy = pad + (sh - px(app.dpi, 13)) / 2;
        let gr = px(app.dpi, 10);
        Ellipse(hdc, gx, gy, gx + gr, gy + gr);
        MoveToEx(hdc, gx + gr - 2, gy + gr - 2, null_mut());
        LineTo(hdc, gx + gr + px(app.dpi, 4), gy + gr + px(app.dpi, 4));
        SelectObject(hdc, prev_hb);
        SelectObject(hdc, prev_gp);
        DeleteObject(hollow_br);
        DeleteObject(glass_pen);

        SetBkMode(hdc, TRANSPARENT as i32);

        // Header row: Apps | Games | Tools | Windows tabs (Tab to switch) + right sort toggle
        let htop = app.header_top();
        let old_font = SelectObject(hdc, app.font_small);
        let (rc_apps, rc_games, rc_tools, rc_win) = app.tab_rects();
        for (tab_id, label, trc) in [
            (ViewTab::Apps, "Apps", rc_apps),
            (ViewTab::Games, "Games", rc_games),
            (ViewTab::SystemTools, "Tools", rc_tools),
            (ViewTab::Windows, "Windows", rc_win),
        ] {
            let active = app.tab == tab_id;
            let hovered = app.hover_tab == Some(tab_id);
            let fill = if active {
                pal.tile_sel
            } else if hovered {
                pal.tile_hover
            } else {
                pal.bg
            };
            let bbr = CreateSolidBrush(fill);
            let bpen = CreatePen(PS_SOLID, 1, if active { pal.border } else { fill });
            let pb = SelectObject(hdc, bbr);
            let pp = SelectObject(hdc, bpen);
            RoundRect(hdc, trc.left, trc.top, trc.right, trc.bottom, px(app.dpi, 6), px(app.dpi, 6));
            SelectObject(hdc, pb);
            SelectObject(hdc, pp);
            DeleteObject(bbr);
            DeleteObject(bpen);
            SetTextColor(hdc, if active { pal.text } else { pal.muted });
            let mut lw = to_wide(label);
            let mut lr = trc;
            DrawTextW(hdc, lw.as_mut_ptr(), -1, &mut lr, DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX);
        }

        if app.query.trim().is_empty() {
            let brc = app.sort_btn_rect();
            let fill = if app.hover_sort_btn { pal.tile_sel } else { pal.pill_bg };
            let bbr = CreateSolidBrush(fill);
            let pb = SelectObject(hdc, bbr);
            RoundRect(hdc, brc.left, brc.top, brc.right, brc.bottom, px(app.dpi, 6), px(app.dpi, 6));
            SelectObject(hdc, pb);
            DeleteObject(bbr);
            SetTextColor(hdc, pal.text);
            let lbl = match app.sort_order {
                SortOrder::MostUsed => "Most used",
                SortOrder::Alphabetical => "A to Z",
            };
            let mut lw = to_wide(lbl);
            let mut lr = brc;
            DrawTextW(hdc, lw.as_mut_ptr(), -1, &mut lr, DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX);
        } else {
            SetTextColor(hdc, pal.muted);
            let hint = format!("{} matches · Tab switches", app.ranked.len());
            let mut hint_w = to_wide(&hint);
            let mut hrc = make_rect(rc_win.right + px(app.dpi, 8), htop, rc.right - pad, htop + px(app.dpi, HDR_H_96));
            DrawTextW(hdc, hint_w.as_mut_ptr(), -1, &mut hrc, DT_SINGLELINE | DT_VCENTER | DT_RIGHT | DT_NOPREFIX);
        }

        // 6-column Start11 icon tile grid (zero disk I/O during paint!)
        let vis_rows = app.visible_rows();
        let icon_sz = px(app.dpi, 32);

        if app.ranked.is_empty() {
            SelectObject(hdc, app.font_hdr);
            SetTextColor(hdc, pal.muted);
            let mut empty_w = to_wide("No matching apps");
            let mut er = make_rect(pad, app.grid_top() + px(app.dpi, 24), rc.right - pad, app.grid_top() + px(app.dpi, 64));
            DrawTextW(hdc, empty_w.as_mut_ptr(), -1, &mut er, DT_SINGLELINE | DT_CENTER | DT_NOPREFIX);
        } else {
            let start_idx = app.scroll_row * GRID_COLS;
            let end_idx = ((app.scroll_row + vis_rows) * GRID_COLS).min(app.ranked.len());
            for idx in start_idx..end_idx {
                let row_rel = (idx / GRID_COLS) - app.scroll_row;
                let col = idx % GRID_COLS;
                let trc = app.tile_rect(row_rel, col);
                let is_sel = idx == app.selected;
                let is_hov = app.hover_tile == Some(idx);

                if is_sel || is_hov {
                    let fill = if is_sel { pal.tile_sel } else { pal.tile_hover };
                    let br = CreateSolidBrush(fill);
                    let p = CreatePen(PS_SOLID, 1, if is_sel { pal.accent } else { fill });
                    let pb = SelectObject(hdc, br);
                    let pp = SelectObject(hdc, p);
                    RoundRect(hdc, trc.left, trc.top, trc.right, trc.bottom, px(app.dpi, 8), px(app.dpi, 8));
                    SelectObject(hdc, pb);
                    SelectObject(hdc, pp);
                    DeleteObject(br);
                    DeleteObject(p);
                }

                let ranked_item = &app.ranked[idx];
                let entry = &app.entries[ranked_item.index];
                let icon = app.icon_cache.get(&entry.id).copied().unwrap_or(null_mut());
                let ix = trc.left + (trc.right - trc.left - icon_sz) / 2;
                let iy = trc.top + px(app.dpi, 10);

                if !icon.is_null() {
                    DrawIconEx(hdc, ix, iy, icon, icon_sz, icon_sz, 0, null_mut(), DI_NORMAL);
                } else {
                    // Crisp monogram squircle for UWP/PWA apps without .lnk icon
                    let mcol = monogram_color(&entry.name);
                    let mbr = CreateSolidBrush(mcol);
                    let mp = CreatePen(PS_SOLID, 1, mcol);
                    let pb = SelectObject(hdc, mbr);
                    let pp = SelectObject(hdc, mp);
                    RoundRect(hdc, ix, iy, ix + icon_sz, iy + icon_sz, px(app.dpi, 8), px(app.dpi, 8));
                    SelectObject(hdc, pb);
                    SelectObject(hdc, pp);
                    DeleteObject(mbr);
                    DeleteObject(mp);

                    let first_ch: String = entry
                        .name
                        .chars()
                        .find(|c| c.is_alphanumeric())
                        .map(|c| c.to_uppercase().to_string())
                        .unwrap_or_else(|| "A".to_string());
                    SelectObject(hdc, app.font_hdr);
                    SetTextColor(hdc, 0x00FF_FFFF);
                    let mut ch_w = to_wide(&first_ch);
                    let mut ch_rc = make_rect(ix, iy, ix + icon_sz, iy + icon_sz);
                    DrawTextW(hdc, ch_w.as_mut_ptr(), -1, &mut ch_rc, DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX);
                }

                // Subtle pin indicator dot in top-right of pinned tiles
                if ranked_item.is_pinned {
                    let dot_r = px(app.dpi, 5);
                    let pbr = CreateSolidBrush(pal.accent);
                    let ppen = CreatePen(PS_SOLID, 1, pal.accent);
                    let pb = SelectObject(hdc, pbr);
                    let pp = SelectObject(hdc, ppen);
                    Ellipse(
                        hdc,
                        trc.right - px(app.dpi, 10),
                        trc.top + px(app.dpi, 6),
                        trc.right - px(app.dpi, 10) + dot_r,
                        trc.top + px(app.dpi, 6) + dot_r,
                    );
                    SelectObject(hdc, pb);
                    SelectObject(hdc, pp);
                    DeleteObject(pbr);
                    DeleteObject(ppen);
                }

                // 2-line centered label underneath icon
                SelectObject(hdc, app.font_tile);
                SetTextColor(hdc, pal.text);
                let mut name_w = to_wide(&entry.name);
                let mut lbl_rc = make_rect(
                    trc.left + px(app.dpi, 4),
                    iy + icon_sz + px(app.dpi, 6),
                    trc.right - px(app.dpi, 4),
                    trc.bottom - px(app.dpi, 4),
                );
                DrawTextW(
                    hdc,
                    name_w.as_mut_ptr(),
                    -1,
                    &mut lbl_rc,
                    DT_CENTER | DT_WORDBREAK | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
            }
        }

        // Footer left: user badge + name
        let av_sz = px(app.dpi, 26);
        let av_x = pad;
        let av_y = footer_top + (px(app.dpi, FOOTER_H_96) - av_sz) / 2;
        let av_br = CreateSolidBrush(pal.pill_bg);
        let pb = SelectObject(hdc, av_br);
        Ellipse(hdc, av_x, av_y, av_x + av_sz, av_y + av_sz);
        SelectObject(hdc, pb);
        DeleteObject(av_br);

        let initial: String = app
            .user_display
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "V".to_string());
        SelectObject(hdc, app.font_small);
        SetTextColor(hdc, pal.text);
        let mut init_w = to_wide(&initial);
        let mut init_rc = make_rect(av_x, av_y, av_x + av_sz, av_y + av_sz);
        DrawTextW(hdc, init_w.as_mut_ptr(), -1, &mut init_rc, DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX);

        let mut user_w = to_wide(&app.user_display);
        let mut user_rc = make_rect(av_x + av_sz + px(app.dpi, 10), footer_top, rc.right / 2, rc.bottom);
        DrawTextW(hdc, user_w.as_mut_ptr(), -1, &mut user_rc, DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_NOPREFIX);

        // Footer right: compact quick buttons
        let buttons = app.footer_buttons();
        for (idx, btn) in buttons.iter().enumerate() {
            let hov = app.hover_footer == Some(idx);
            if hov {
                let br = CreateSolidBrush(pal.tile_hover);
                let p = CreatePen(PS_SOLID, 1, pal.tile_hover);
                let pbh = SelectObject(hdc, br);
                let pph = SelectObject(hdc, p);
                RoundRect(hdc, btn.rc.left, btn.rc.top, btn.rc.right, btn.rc.bottom, px(app.dpi, 6), px(app.dpi, 6));
                SelectObject(hdc, pbh);
                SelectObject(hdc, pph);
                DeleteObject(br);
                DeleteObject(p);
            }
            SetTextColor(hdc, if hov { pal.accent } else { pal.muted });
            let mut lbl = to_wide(btn.label);
            let mut r = btn.rc;
            DrawTextW(hdc, lbl.as_mut_ptr(), -1, &mut r, DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX);
        }

        SelectObject(hdc, old_font);
        SelectObject(hdc, old_pen);
        DeleteObject(border_pen);
    }

    unsafe fn show_options_menu(hwnd: HWND) {
        let Some((pos_left, theme_mode, auto)) =
            with_app(|a| (a.state.position != "center", a.state.theme.clone(), is_autostart_enabled()))
        else {
            return;
        };
        set_suppress_blur(true);
        let menu = CreatePopupMenu();
        if !menu.is_null() {
            let hdr = to_wide(&format!("RustStart v{VERSION}"));
            AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, hdr.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            let cap_w = to_wide("Capture Windows Key & Start Button");
            let cap_on = CAPTURE_WIN_KEY.load(Ordering::Relaxed);
            AppendMenuW(menu, MF_STRING | if cap_on { MF_CHECKED } else { 0 }, IDM_CAPTURE_WIN, cap_w.as_ptr());
            let ref_w = to_wide("Refresh App Index (F5)");
            AppendMenuW(menu, MF_STRING, IDM_REFRESH, ref_w.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            let ta_w = to_wide("Theme: Auto (Windows)");
            AppendMenuW(menu, MF_STRING | if theme_mode != "light" && theme_mode != "dark" { MF_CHECKED } else { 0 }, IDM_THEME_AUTO, ta_w.as_ptr());
            let tl_w = to_wide("Theme: Light");
            AppendMenuW(menu, MF_STRING | if theme_mode == "light" { MF_CHECKED } else { 0 }, IDM_THEME_LIGHT, tl_w.as_ptr());
            let td_w = to_wide("Theme: Dark");
            AppendMenuW(menu, MF_STRING | if theme_mode == "dark" { MF_CHECKED } else { 0 }, IDM_THEME_DARK, td_w.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            let pl_w = to_wide("Position: Above Start");
            AppendMenuW(menu, MF_STRING | if pos_left { MF_CHECKED } else { 0 }, IDM_POS_LEFT, pl_w.as_ptr());
            let pc_w = to_wide("Position: Center");
            AppendMenuW(menu, MF_STRING | if !pos_left { MF_CHECKED } else { 0 }, IDM_POS_CENTER, pc_w.as_ptr());
            let au_w = to_wide("Start on Boot");
            AppendMenuW(menu, MF_STRING | if auto { MF_CHECKED } else { 0 }, IDM_AUTOSTART, au_w.as_ptr());
            let dir_w = to_wide("Open Config Folder");
            AppendMenuW(menu, MF_STRING, IDM_OPEN_DIR, dir_w.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            let ex_w = to_wide("Exit RustStart");
            AppendMenuW(menu, MF_STRING, IDM_EXIT, ex_w.as_ptr());

            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            let cmd = TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | 0x0100, pt.x, pt.y, 0, hwnd, null()) as usize;
            DestroyMenu(menu);

            let mut repaint_theme = None;
            match cmd {
                IDM_CAPTURE_WIN => {
                    let prev = CAPTURE_WIN_KEY.load(Ordering::Relaxed);
                    CAPTURE_WIN_KEY.store(!prev, Ordering::SeqCst);
                }
                IDM_REFRESH => {
                    with_app(|a| {
                        spawn_full_index_refresh(a.hwnd, Arc::clone(&a.pending), a.cache_path.clone());
                    });
                }
                IDM_THEME_AUTO | IDM_THEME_LIGHT | IDM_THEME_DARK => {
                    let next_theme = match cmd {
                        IDM_THEME_LIGHT => "light",
                        IDM_THEME_DARK => "dark",
                        _ => "auto",
                    };
                    repaint_theme = with_app(|a| {
                        a.state.theme = next_theme.to_string();
                        let _ = a.state.save_atomic(&a.state_path);
                        a.update_theme_resources();
                        (a.hwnd, a.edit_hwnd)
                    });
                }
                IDM_POS_LEFT => {
                    with_app(|a| {
                        a.state.position = "left".to_string();
                        let _ = a.state.save_atomic(&a.state_path);
                    });
                }
                IDM_POS_CENTER => {
                    with_app(|a| {
                        a.state.position = "center".to_string();
                        let _ = a.state.save_atomic(&a.state_path);
                    });
                }
                IDM_AUTOSTART => set_autostart(!is_autostart_enabled()),
                IDM_OPEN_DIR => {
                    hide_launcher_outer();
                    let dir = LauncherState::default_dir();
                    let _ = fs::create_dir_all(&dir);
                    let verb = to_wide("open");
                    let p = to_wide(&dir.to_string_lossy());
                    ShellExecuteW(null_mut(), verb.as_ptr(), p.as_ptr(), null(), null(), SW_SHOWNORMAL);
                }
                IDM_EXIT => {
                    PostMessageW(hwnd, WM_DESTROY, 0, 0);
                }
                _ => {}
            }
            if let Some((mh, eh)) = repaint_theme {
                InvalidateRect(eh, null(), 1);
                repaint_hwnd_now(mh);
            }
        }
        set_suppress_blur(false);
    }

    fn spawn_uninstall_entry(
        entry: AppEntry,
        hwnd: HWND,
        pending: Arc<Mutex<Option<PendingIndex>>>,
        cache_path: PathBuf,
    ) {
        let hwnd_addr = hwnd as usize;
        thread::spawn(move || {
            let target_dir = entry
                .icon_path
                .as_deref()
                .map(|ip| ip.rsplit_once(',').map(|(fp, _)| fp.trim()).unwrap_or(ip.trim()))
                .and_then(|f| Path::new(f).parent())
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();

            let tmp_ps1 = env::temp_dir().join("ruststart_uninstall.ps1");
            let ps1_code = r#"param([string]$AppName, [string]$TargetDir)
$regPaths = @(
  "HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*",
  "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*",
  "HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*"
)
$nameLow = $AppName.Trim().ToLowerInvariant()
$dirLow = $TargetDir.Trim().ToLowerInvariant()
$best = $null
$bestScore = 0
foreach ($item in (Get-ItemProperty $regPaths -ErrorAction SilentlyContinue)) {
  $uninst = [string]$item.UninstallString
  if (-not $uninst) { continue }
  $dn = ([string]$item.DisplayName).Trim()
  if (-not $dn) { continue }
  $dnLow = $dn.ToLowerInvariant()
  $score = 0
  if ($dnLow -eq $nameLow) { $score += 100 }
  elseif ($dnLow.StartsWith($nameLow + " ") -or $dnLow.StartsWith($nameLow + "-") -or $dnLow.StartsWith($nameLow + " (")) { $score += 90 }
  elseif ($nameLow.Length -ge 4 -and $dnLow.Contains($nameLow)) { $score += 60 }
  if ($dirLow.Length -ge 6) {
    $il = ([string]$item.InstallLocation).ToLowerInvariant()
    $di = ([string]$item.DisplayIcon).ToLowerInvariant()
    $ul = $uninst.ToLowerInvariant()
    if (($il -and $il.Contains($dirLow)) -or ($di -and $di.Contains($dirLow)) -or $ul.Contains($dirLow)) {
      $score += 85
    }
  }
  if ($score -gt $bestScore) {
    $bestScore = $score
    $best = $uninst
  }
}
if ($best -and $bestScore -ge 60) {
  $cmd = $best.Trim()
  if ($cmd -match '(?i)^msiexec(\.exe)?\s+') {
    $uargs = ($cmd -replace '(?i)^msiexec(\.exe)?\s+', '') -replace '(?i)/I\s*\{', '/X{'
    Start-Process -FilePath "msiexec.exe" -ArgumentList $uargs -Wait
    exit 0
  }
  if ($cmd.StartsWith('"')) {
    $end = $cmd.IndexOf('"', 1)
    if ($end -gt 1) {
      $exe = $cmd.Substring(1, $end - 1)
      $uargs = $cmd.Substring($end + 1).Trim()
      if ($uargs) { Start-Process -FilePath $exe -ArgumentList $uargs -Wait }
      else { Start-Process -FilePath $exe -Wait }
      exit 0
    }
  }
  $parts = $cmd -split ' ', 2
  $exe = $parts[0]
  if (Test-Path -LiteralPath $exe) {
    if ($parts.Length -gt 1 -and $parts[1].Trim()) { Start-Process -FilePath $exe -ArgumentList $parts[1].Trim() -Wait }
    else { Start-Process -FilePath $exe -Wait }
    exit 0
  }
  Start-Process -FilePath "cmd.exe" -ArgumentList "/c $cmd" -Wait
  exit 0
}
Start-Process "ms-settings:appsfeatures"
"#;
            if fs::write(&tmp_ps1, ps1_code).is_ok() {
                let _ = Command::new("powershell.exe")
                    .args([
                        "-NoProfile",
                        "-NonInteractive",
                        "-ExecutionPolicy",
                        "Bypass",
                        "-File",
                    ])
                    .arg(&tmp_ps1)
                    .arg("-AppName")
                    .arg(&entry.name)
                    .arg("-TargetDir")
                    .arg(&target_dir)
                    .creation_flags(CREATE_NO_WINDOW)
                    .status();
                let _ = fs::remove_file(&tmp_ps1);
            } else {
                unsafe {
                    let verb = to_wide("open");
                    let uri = to_wide("ms-settings:appsfeatures");
                    ShellExecuteW(null_mut(), verb.as_ptr(), uri.as_ptr(), null(), null(), SW_SHOWNORMAL);
                }
            }
            // Refresh app list automatically after uninstall completes so removed apps disappear immediately.
            spawn_full_index_refresh(hwnd_addr as HWND, pending, cache_path);
        });
    }

    unsafe fn show_row_context_menu(hwnd: HWND, tile_idx: usize) {
        let Some((pinned, shortcut_path, entry_clone, pending, cache_path)) = with_app(|a| {
            let r = a.ranked.get(tile_idx)?;
            let e = &a.entries[r.index];
            let p = match &e.launch {
                LaunchTarget::Shortcut(s) => Some(s.clone()),
                _ => None,
            };
            Some((
                r.is_pinned,
                p,
                e.clone(),
                Arc::clone(&a.pending),
                a.cache_path.clone(),
            ))
        })
        .flatten() else {
            return;
        };

        set_suppress_blur(true);
        let menu = CreatePopupMenu();
        if !menu.is_null() {
            let l1 = to_wide("Open");
            AppendMenuW(menu, MF_STRING, IDM_ROW_LAUNCH, l1.as_ptr());
            let l2 = to_wide(if pinned { "Unpin from Pinned" } else { "Pin to Pinned (Ctrl+P)" });
            AppendMenuW(menu, MF_STRING, IDM_ROW_PIN, l2.as_ptr());
            if shortcut_path.is_some() {
                let l3 = to_wide("Open File Location");
                AppendMenuW(menu, MF_STRING, IDM_ROW_LOCATION, l3.as_ptr());
            }
            if matches!(
                entry_clone.launch,
                LaunchTarget::Shortcut(_) | LaunchTarget::AppModelId(_)
            ) {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                let l4 = to_wide("Uninstall...");
                AppendMenuW(menu, MF_STRING, IDM_ROW_UNINSTALL, l4.as_ptr());
            }
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            let cmd = TrackPopupMenu(menu, TPM_RIGHTBUTTON | 0x0100, pt.x, pt.y, 0, hwnd, null()) as usize;
            DestroyMenu(menu);
            match cmd {
                IDM_ROW_LAUNCH => {
                    with_app(|a| a.selected = tile_idx);
                    launch_selected_outer();
                }
                IDM_ROW_PIN => {
                    if let Some(h) = with_app(|a| a.toggle_pin_at(tile_idx)).flatten() {
                        repaint_hwnd_now(h);
                    }
                }
                IDM_ROW_LOCATION => {
                    if let Some(p) = shortcut_path {
                        hide_launcher_outer();
                        let verb = to_wide("open");
                        let exe = to_wide("explorer.exe");
                        let args = to_wide(&format!("/select,\"{p}\""));
                        ShellExecuteW(null_mut(), verb.as_ptr(), exe.as_ptr(), args.as_ptr(), null(), SW_SHOWNORMAL);
                    }
                }
                IDM_ROW_UNINSTALL => {
                    hide_launcher_outer();
                    spawn_uninstall_entry(entry_clone, hwnd, pending, cache_path);
                }
                _ => {}
            }
        }
        set_suppress_blur(false);
    }

    unsafe fn handle_nav_key(vk: u16, ctrl: bool) -> bool {
        if vk == VK_ESCAPE {
            hide_launcher_outer();
            return true;
        }
        if vk == VK_RETURN {
            launch_selected_outer();
            return true;
        }
        if !ctrl
            && (vk == VK_LEFT
                || vk == VK_RIGHT
                || vk == VK_DOWN
                || vk == VK_UP
                || vk == VK_PRIOR
                || vk == VK_NEXT)
        {
            let main_h = with_app(|a| {
                if a.ranked.is_empty() {
                    return null_mut();
                }
                let last = a.ranked.len() - 1;
                let page = a.visible_rows() * GRID_COLS;
                match vk {
                    x if x == VK_RIGHT => a.selected = (a.selected + 1).min(last),
                    x if x == VK_LEFT => a.selected = a.selected.saturating_sub(1),
                    x if x == VK_DOWN => a.selected = (a.selected + GRID_COLS).min(last),
                    x if x == VK_UP => a.selected = a.selected.saturating_sub(GRID_COLS),
                    x if x == VK_NEXT => a.selected = (a.selected + page).min(last),
                    _ => a.selected = a.selected.saturating_sub(page),
                }
                a.ensure_selected_visible();
                a.hwnd
            })
            .unwrap_or(null_mut());
            repaint_hwnd_now(main_h);
            return true;
        }
        if vk == VK_TAB {
            let main_h = with_app(|a| {
                a.tab = match a.tab {
                    ViewTab::Apps => ViewTab::Games,
                    ViewTab::Games => ViewTab::SystemTools,
                    ViewTab::SystemTools => ViewTab::Windows,
                    ViewTab::Windows => ViewTab::Apps,
                };
                a.selected = 0;
                a.scroll_row = 0;
                a.rebuild_ranked();
                a.hwnd
            })
            .unwrap_or(null_mut());
            repaint_hwnd_now(main_h);
            return true;
        }
        if ctrl && (vk == b'P' as u16) {
            if let Some(h) = with_app(|a| {
                let sel = a.selected;
                a.toggle_pin_at(sel)
            })
            .flatten()
            {
                repaint_hwnd_now(h);
            }
            return true;
        }
        if vk == VK_F5 {
            with_app(|a| {
                spawn_full_index_refresh(a.hwnd, Arc::clone(&a.pending), a.cache_path.clone());
            });
            return true;
        }
        false
    }

    unsafe extern "system" fn edit_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
    ) -> LRESULT {
        if msg == WM_KEYDOWN {
            let vk = wp as u16;
            let ctrl = (GetKeyState(i32::from(VK_CONTROL)) as u16 & 0x8000) != 0;
            if handle_nav_key(vk, ctrl) {
                return 0;
            }
        }
        let prev = with_app(|a| a.old_edit_proc).flatten();
        let ret = if let Some(proc_fn) = prev {
            CallWindowProcW(Some(proc_fn), hwnd, msg, wp, lp)
        } else {
            DefWindowProcW(hwnd, msg, wp, lp)
        };
        // Immediately sync search reduction on any edit key/char/paste/cut message.
        if matches!(msg, WM_KEYDOWN | 0x0102 | 0x0302 | 0x0300 | 0x0303) {
            sync_query_from_edit_outer();
        }
        ret
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_TOGGLE_SHOW => {
                toggle_launcher_outer();
                return 0;
            }
            WM_HIDE_LAUNCHER => {
                hide_launcher_outer();
                return 0;
            }
            WM_KEYDOWN => {
                let vk = wp as u16;
                let ctrl = (GetKeyState(i32::from(VK_CONTROL)) as u16 & 0x8000) != 0;
                if handle_nav_key(vk, ctrl) {
                    return 0;
                }
            }
            WM_APPS_READY => {
                let need_paint = with_app(|a| {
                    let next = a.pending.lock().ok().and_then(|mut g| g.take());
                    if let Some(pkg) = next {
                        a.entries = pkg.entries;
                        let mut merged_any = false;
                        for (id, c) in pkg.usage_counts {
                            let before = a.state.launch_count(&id);
                            a.state.merge_external_count(&id, c);
                            if a.state.launch_count(&id) != before {
                                merged_any = true;
                            }
                        }
                        if merged_any {
                            let _ = a.state.save_atomic(&a.state_path);
                        }
                        for (id, h_raw) in pkg.icons {
                            let new_h = h_raw as HICON;
                            if let Some(old_h) = a.icon_cache.insert(id, new_h) {
                                if !old_h.is_null() && old_h != new_h {
                                    DestroyIcon(old_h);
                                }
                            }
                        }
                        a.rebuild_ranked();
                        a.visible
                    } else {
                        false
                    }
                })
                .unwrap_or(false);
                if need_paint {
                    InvalidateRect(hwnd, null(), 0);
                } else {
                    trim_working_set();
                }
                return 0;
            }
            WM_ACTIVATE => {
                if (wp & 0xFFFF) as u32 == WA_INACTIVE {
                    let should_hide = with_app(|a| !a.suppress_blur && a.visible).unwrap_or(false);
                    if should_hide {
                        hide_launcher_outer();
                    }
                }
                return 0;
            }
            WM_COMMAND => {
                let code = ((wp >> 16) & 0xFFFF) as u32;
                if code == EN_CHANGE {
                    sync_query_from_edit_outer();
                    return 0;
                }
            }
            WM_CTLCOLOREDIT => {
                return APP.with(|cell| {
                    let Ok(b) = cell.try_borrow() else {
                        return 0;
                    };
                    let Some(a) = b.as_ref() else {
                        return 0;
                    };
                    let hdc = wp as HDC;
                    SetTextColor(hdc, a.pal().text);
                    SetBkColor(hdc, a.pal().search_bg);
                    a.br_input as isize
                });
            }
            WM_MOUSEMOVE => {
                let pt = point_from_lparam(lp);
                let dirty = with_app(|a| {
                    let ht = a.hit_tile(pt);
                    let (rc_apps, rc_games, rc_tools, rc_win) = a.tab_rects();
                    let htab = if in_rect(pt, rc_apps) {
                        Some(ViewTab::Apps)
                    } else if in_rect(pt, rc_games) {
                        Some(ViewTab::Games)
                    } else if in_rect(pt, rc_tools) {
                        Some(ViewTab::SystemTools)
                    } else if in_rect(pt, rc_win) {
                        Some(ViewTab::Windows)
                    } else {
                        None
                    };
                    let hs = a.query.trim().is_empty() && in_rect(pt, a.sort_btn_rect());
                    let hf = a.footer_buttons().iter().position(|b| in_rect(pt, b.rc));
                    if ht != a.hover_tile || htab != a.hover_tab || hs != a.hover_sort_btn || hf != a.hover_footer {
                        a.hover_tile = ht;
                        a.hover_tab = htab;
                        a.hover_sort_btn = hs;
                        a.hover_footer = hf;
                        if let Some(t) = ht {
                            a.selected = t;
                        }
                        true
                    } else {
                        false
                    }
                })
                .unwrap_or(false);
                if dirty {
                    InvalidateRect(hwnd, null(), 0);
                }
                return 0;
            }
            WM_MOUSEWHEEL => {
                let delta = ((wp >> 16) & 0xFFFF) as u16 as i16;
                with_app(|a| {
                    let vis = a.visible_rows();
                    let max_scroll = a.total_rows().saturating_sub(vis);
                    if delta > 0 {
                        a.scroll_row = a.scroll_row.saturating_sub(1);
                    } else {
                        a.scroll_row = (a.scroll_row + 1).min(max_scroll);
                    }
                });
                InvalidateRect(hwnd, null(), 0);
                return 0;
            }
            WM_LBUTTONDOWN => {
                let pt = point_from_lparam(lp);
                enum ClickOutcome {
                    None,
                    Repaint,
                    LaunchSelected,
                    Footer(FooterKind),
                }
                let outcome = with_app(|a| {
                    let (rc_apps, rc_games, rc_tools, rc_win) = a.tab_rects();
                    if in_rect(pt, rc_apps) && a.tab != ViewTab::Apps {
                        a.tab = ViewTab::Apps;
                        a.selected = 0;
                        a.scroll_row = 0;
                        a.rebuild_ranked();
                        return ClickOutcome::Repaint;
                    }
                    if in_rect(pt, rc_games) && a.tab != ViewTab::Games {
                        a.tab = ViewTab::Games;
                        a.selected = 0;
                        a.scroll_row = 0;
                        a.rebuild_ranked();
                        return ClickOutcome::Repaint;
                    }
                    if in_rect(pt, rc_tools) && a.tab != ViewTab::SystemTools {
                        a.tab = ViewTab::SystemTools;
                        a.selected = 0;
                        a.scroll_row = 0;
                        a.rebuild_ranked();
                        return ClickOutcome::Repaint;
                    }
                    if in_rect(pt, rc_win) && a.tab != ViewTab::Windows {
                        a.tab = ViewTab::Windows;
                        a.selected = 0;
                        a.scroll_row = 0;
                        a.rebuild_ranked();
                        return ClickOutcome::Repaint;
                    }
                    if a.query.trim().is_empty() && in_rect(pt, a.sort_btn_rect()) {
                        a.sort_order = match a.sort_order {
                            SortOrder::MostUsed => SortOrder::Alphabetical,
                            SortOrder::Alphabetical => SortOrder::MostUsed,
                        };
                        a.selected = 0;
                        a.scroll_row = 0;
                        a.rebuild_ranked();
                        return ClickOutcome::Repaint;
                    }
                    if let Some(tile) = a.hit_tile(pt) {
                        a.selected = tile;
                        return ClickOutcome::LaunchSelected;
                    }
                    for btn in a.footer_buttons() {
                        if in_rect(pt, btn.rc) {
                            return ClickOutcome::Footer(btn.kind);
                        }
                    }
                    ClickOutcome::None
                })
                .unwrap_or(ClickOutcome::None);
                match outcome {
                    ClickOutcome::None => {}
                    ClickOutcome::Repaint => {
                        if let Some(eh) = with_app(|a| a.edit_hwnd) {
                            SetFocus(eh);
                        }
                        repaint_hwnd_now(hwnd);
                    }
                    ClickOutcome::LaunchSelected => launch_selected_outer(),
                    ClickOutcome::Footer(kind) => match kind {
                        FooterKind::Files => {
                            hide_launcher_outer();
                            execute_system_action(hwnd, SystemAction::Explorer);
                        }
                        FooterKind::Downloads => {
                            hide_launcher_outer();
                            if let Ok(profile) = env::var("USERPROFILE") {
                                let dl = PathBuf::from(profile).join("Downloads");
                                let verb = to_wide("open");
                                let p = to_wide(&dl.to_string_lossy());
                                ShellExecuteW(
                                    null_mut(),
                                    verb.as_ptr(),
                                    p.as_ptr(),
                                    null(),
                                    null(),
                                    SW_SHOWNORMAL,
                                );
                            }
                        }
                        FooterKind::Settings => {
                            hide_launcher_outer();
                            execute_system_action(hwnd, SystemAction::Settings);
                        }
                        FooterKind::Power => show_power_menu(hwnd),
                    },
                }
                return 0;
            }
            WM_RBUTTONUP => {
                let pt = point_from_lparam(lp);
                if let Some(tile) = with_app(|a| a.hit_tile(pt)).flatten() {
                    show_row_context_menu(hwnd, tile);
                } else {
                    show_options_menu(hwnd);
                }
                return 0;
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED => {
                let edit_h = with_app(|a| {
                    a.update_theme_resources();
                    a.edit_hwnd
                })
                .unwrap_or(null_mut());
                if !edit_h.is_null() {
                    InvalidateRect(edit_h, null(), 1);
                }
                InvalidateRect(hwnd, null(), 0);
                return 0;
            }
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                let mem = CreateCompatibleDC(hdc);
                let bmp = CreateCompatibleBitmap(hdc, rc.right, rc.bottom);
                let old = SelectObject(mem, bmp);
                APP.with(|cell| {
                    if let Ok(b) = cell.try_borrow() {
                        if let Some(a) = b.as_ref() {
                            draw_launcher(a, mem, rc);
                        }
                    }
                });
                BitBlt(hdc, 0, 0, rc.right, rc.bottom, mem, 0, 0, SRCCOPY);
                SelectObject(mem, old);
                DeleteObject(bmp);
                DeleteDC(mem);
                EndPaint(hwnd, &ps);
                return 0;
            }
            WM_DESTROY => {
                with_app(|a| {
                    for (_, h) in a.icon_cache.drain() {
                        if !h.is_null() {
                            DestroyIcon(h);
                        }
                    }
                    if !a.br_input.is_null() {
                        DeleteObject(a.br_input);
                    }
                    DeleteObject(a.font_search);
                    DeleteObject(a.font_hdr);
                    DeleteObject(a.font_tile);
                    DeleteObject(a.font_small);
                });
                PostQuitMessage(0);
                return 0;
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }

    pub fn run() {
        unsafe {
            let hinst: HINSTANCE = GetModuleHandleW(null());
            let cls = to_wide("RustStartLauncherWindow");
            let mutex_name = to_wide("Global\\ruststart_single_instance");
            let mutex = CreateMutexW(null(), 0, mutex_name.as_ptr());
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let existing = FindWindowW(cls.as_ptr(), null());
                if !existing.is_null() {
                    PostMessageW(existing, WM_TOGGLE_SHOW, 0, 0);
                }
                if !mutex.is_null() {
                    CloseHandle(mutex);
                }
                return;
            }

            let dpi = (GetDpiForSystem() as i32).max(96);
            let app_icon = LoadIconW(hinst, std::ptr::without_provenance::<u16>(1));
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: app_icon,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: cls.as_ptr(),
                hIconSm: app_icon,
            };
            if RegisterClassExW(&wc) == 0 {
                return;
            }

            let title = to_wide("RustStart");
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                cls.as_ptr(),
                title.as_ptr(),
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                px(dpi, WIN_W_96),
                px(dpi, WIN_H_96),
                null_mut(),
                null_mut(),
                hinst,
                null(),
            );
            if hwnd.is_null() {
                return;
            }

            let edit_cls = to_wide("EDIT");
            let pad = px(dpi, PAD_96);
            let sh = px(dpi, SEARCH_H_96);
            let edit_hwnd = CreateWindowExW(
                0,
                edit_cls.as_ptr(),
                null(),
                WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
                pad + px(dpi, 36),
                pad + px(dpi, 9),
                px(dpi, WIN_W_96) - pad * 2 - px(dpi, 50),
                sh - px(dpi, 16),
                hwnd,
                std::ptr::without_provenance_mut(101),
                hinst,
                null(),
            );

            let font_search = mk_font(dpi, 14, FW_NORMAL as i32);
            let font_hdr = mk_font(dpi, 14, FW_SEMIBOLD as i32);
            let font_tile = mk_font(dpi, 11, FW_NORMAL as i32);
            let font_small = mk_font(dpi, 11, FW_MEDIUM as i32);

            SendMessageW(edit_hwnd, WM_SETFONT, font_search as usize, 1);
            SendMessageW(
                edit_hwnd,
                EM_SETMARGINS,
                (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                0,
            );
            let cue = to_wide("Search apps");
            SendMessageW(edit_hwnd, EM_SETCUEBANNER, 1, cue.as_ptr() as isize);

            let prev_proc_raw = SetWindowLongPtrW(
                edit_hwnd,
                GWLP_WNDPROC,
                edit_subclass_proc as *const () as isize,
            );
            let old_edit_proc: WNDPROC = if prev_proc_raw != 0 {
                Some(std::mem::transmute::<
                    isize,
                    unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
                >(prev_proc_raw))
            } else {
                None
            };

            let state_path = LauncherState::default_state_path();
            let cache_path = LauncherState::default_cache_path();
            let state = LauncherState::load_from_path(&state_path);
            let cached = load_app_cache(&cache_path);
            let initial_entries = if cached.is_empty() {
                scan_fast_local_entries()
            } else {
                cached
            };
            let pending = Arc::new(Mutex::new(None));
            let user_display = env::var("USERNAME")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "User".to_string());

            let mut app = AppRuntime {
                hwnd,
                edit_hwnd,
                old_edit_proc,
                dpi,
                light: false,
                br_input: null_mut(),
                font_search,
                font_hdr,
                font_tile,
                font_small,
                user_display,
                visible: false,
                suppress_blur: false,
                tab: ViewTab::Apps,
                sort_order: SortOrder::MostUsed,
                query: String::new(),
                entries: initial_entries,
                ranked: Vec::new(),
                selected: 0,
                scroll_row: 0,
                hover_tile: None,
                hover_tab: None,
                hover_sort_btn: false,
                hover_footer: None,
                state,
                state_path,
                cache_path: cache_path.clone(),
                icon_cache: HashMap::new(),
                pending: Arc::clone(&pending),
            };
            app.update_theme_resources();
            app.rebuild_ranked();

            APP.with(|cell| {
                *cell.borrow_mut() = Some(app);
            });

            HOOK_HWND.store(hwnd as usize, Ordering::SeqCst);
            let h_kbd: HHOOK = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), hinst, 0);
            let h_mouse: HHOOK = SetWindowsHookExW(WH_MOUSE_LL, Some(ll_mouse_proc), hinst, 0);

            // Refresh full app + UWP/PWA index once on background thread, then watch Start Menu folders (0 ms idle CPU).
            spawn_full_index_refresh(hwnd, Arc::clone(&pending), cache_path.clone());
            spawn_start_menu_watcher(hwnd, pending, cache_path);

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            HOOK_HWND.store(0, Ordering::SeqCst);
            if !h_kbd.is_null() {
                UnhookWindowsHookEx(h_kbd);
            }
            if !h_mouse.is_null() {
                UnhookWindowsHookEx(h_mouse);
            }
            if !mutex.is_null() {
                CloseHandle(mutex);
            }
        }
    }
}
