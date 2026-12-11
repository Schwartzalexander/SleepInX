#![windows_subsystem = "windows"]
#![allow(static_mut_refs)]

use serde::{Deserialize, Serialize};
use std::{ffi::OsStr, mem::zeroed, os::windows::{ffi::OsStrExt, process::CommandExt}, path::PathBuf, ptr::null_mut, time::Instant};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{Power::SetSuspendState, Registry::*},
    UI::{Shell::*, WindowsAndMessaging::*},
};

const WM_TRAY: u32 = WM_USER + 1;
const WM_APP_EXIT: u32 = WM_APP + 10;
const ID_TIMER: usize = 1;
const ID_INPUT: i32 = 100;
const ID_START: i32 = 101;
const ID_STOP: i32 = 102;
const ID_EXIT: i32 = 104;
const ID_SAVE: i32 = 105;
const ID_BACK: i32 = 106;
const ID_AUTOSTART: i32 = 107;
const ID_HUE: i32 = 108;
const ID_DISPLAY: i32 = 109;
const ID_COUNTDOWN: i32 = 110;
const ID_ACTION: i32 = 111;
const ID_MINUTES_LABEL: i32 = 112;
const BST_CHECKED: isize = 1;
const BST_UNCHECKED: isize = 0;
const BS_AUTOCHECKBOX: u32 = 0x0003;
const VK_ESCAPE: u32 = 0x1B;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PowerAction {
    #[default]
    Sleep,
    Hibernate,
    Shutdown,
}
impl PowerAction {
    const ALL: [Self; 3] = [Self::Sleep, Self::Hibernate, Self::Shutdown];
    fn label(self) -> &'static str {
        match self { Self::Sleep => "Sleep", Self::Hibernate => "Hibernate", Self::Shutdown => "Shutdown" }
    }
    fn suspend_mode(self) -> Option<bool> {
        match self { Self::Sleep => Some(false), Self::Hibernate => Some(true), Self::Shutdown => None }
    }
}
fn countdown_text(remain: u64, action: PowerAction) -> String {
    format!("{:02}:{:02}:{:02} bis {}", remain / 3600, (remain / 60) % 60, remain % 60, action.label())
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Config {
    default_display_minutes: u32,
    run_at_startup: bool,
    disable_hue_sync: bool,
    last_timer_minutes: u32,
    last_power_action: PowerAction,
}
impl Default for Config {
    fn default() -> Self { Self { default_display_minutes: 10, run_at_startup: false, disable_hue_sync: false, last_timer_minutes: 30, last_power_action: PowerAction::Sleep } }
}

struct App {
    main_hwnd: HWND,
    hwnd: HWND,
    icon: HICON,
    config: Config,
    config_path: PathBuf,
    running: bool,
    deadline: Option<Instant>,
    settings_page: bool,
    dark: bool,
    dark_brush: HBRUSH,
    title_font: HFONT,
    body_font: HFONT,
    timer_font: HFONT,
    input_brush: HBRUSH,
    hue_was_syncing: bool,
}
static mut APP: Option<App> = None;

fn wide(s: &str) -> Vec<u16> { OsStr::new(s).encode_wide().chain(Some(0)).collect() }
fn exe_dir() -> PathBuf { std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default() }
fn load_config(path: &PathBuf) -> Config {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
fn save_config() {
    unsafe {
        if let Some(a) = APP.as_ref() {
            if let Ok(data) = serde_json::to_vec_pretty(&a.config) {
                if std::fs::write(&a.config_path, data).is_err() {
                    notify_error("Die config.json neben der EXE konnte nicht gespeichert werden. Bitte Schreibrechte im Programmordner prüfen.");
                }
            }
        }
    }
}

fn text(hwnd: HWND, value: &str) {
    unsafe { SetWindowTextW(hwnd, wide(value).as_ptr()); }
}
unsafe fn child(parent: HWND, class: &str, label: &str, style: u32, id: i32, x: i32, y: i32, w: i32, h: i32) -> HWND {
    unsafe { CreateWindowExW(0, wide(class).as_ptr(), wide(label).as_ptr(), WS_CHILD | WS_VISIBLE | style,
        x, y, w, h, parent, id as HMENU, GetModuleHandleW(null_mut()), null_mut()) }
}
unsafe fn button(hwnd: HWND, label: &str, id: i32, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        child(hwnd, "BUTTON", label, WS_TABSTOP | BS_OWNERDRAW as u32, id, x, y, w, h);
    }
}
unsafe fn input(hwnd: HWND, value: u32, id: i32, x: i32, y: i32, w: i32) -> HWND {
    unsafe {
        child(hwnd, "STATIC", "", 0x000D, 120, x, y, w, 40);
        let edit = child(hwnd, "EDIT", &value.to_string(), ES_NUMBER as u32 | WS_TABSTOP, id, x+8, y+6, w-16, 28);
        SendMessageW(edit, WM_SETFONT, APP.as_ref().unwrap().body_font as usize, 1);
        SendMessageW(edit, 0x00C5, 5, 0);
        edit
    }
}
unsafe fn create_controls(hwnd: HWND, settings: bool) {
    unsafe {
        let font = GetStockObject(DEFAULT_GUI_FONT);
        let title = child(hwnd, "STATIC", if settings { "Einstellungen" } else { "Sleep In X" }, 0, 0, 20, 17, 290, 40);
        let title_font = APP.as_ref().unwrap().title_font;
        SendMessageW(title, WM_SETFONT, title_font as usize, 1);
        if settings {
            let section = child(hwnd, "STATIC", "Display-Sleep nach Timer (Minuten)", 0, 0, 20, 67, 290, 26);
            SendMessageW(section, WM_SETFONT, font as usize, 1);
            let val = APP.as_ref().map(|a| a.config.default_display_minutes).unwrap_or(10);
            input(hwnd, val, ID_DISPLAY, 20, 99, 64);
            let unit = child(hwnd, "STATIC", "min", 0x0200, ID_MINUTES_LABEL, 90, 99, 32, 40);
            SendMessageW(unit, WM_SETFONT, APP.as_ref().unwrap().body_font as usize, 1);
            child(hwnd, "BUTTON", "Mit Windows starten", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX, ID_AUTOSTART, 20, 153, 290, 30);
            child(hwnd, "BUTTON", "Philips Hue Sync während Timer pausieren", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX, ID_HUE, 20, 192, 290, 30);
            let note = child(hwnd, "STATIC", "Hue Sync: Einstellungen > Allgemein >\nApp-Konnektivität > Fernsteuerung aktivieren.", 0, 0, 20, 224, 290, 40);
            SendMessageW(note, WM_SETFONT, font as usize, 1);
            button(hwnd, "Speichern", ID_SAVE, 20, 276, 138, 38);
            button(hwnd, "Zurück", ID_BACK, 172, 276, 138, 38);
            button(hwnd, "Beenden", ID_EXIT, 20, 322, 290, 38);
            let a = APP.as_ref().unwrap();
            let auto = GetDlgItem(hwnd, ID_AUTOSTART);
            SendMessageW(auto, BM_SETCHECK, if a.config.run_at_startup { BST_CHECKED as usize } else { BST_UNCHECKED as usize }, 0);
            let hue = GetDlgItem(hwnd, ID_HUE);
            SendMessageW(hue, BM_SETCHECK, if a.config.disable_hue_sync { BST_CHECKED as usize } else { BST_UNCHECKED as usize }, 0);
        } else {
            let a = APP.as_ref().unwrap();
            if a.running {
                let remain = a.deadline.map(|d| d.saturating_duration_since(Instant::now()).as_secs()).unwrap_or(0);
                let s = countdown_text(remain, a.config.last_power_action);
                let count = child(hwnd, "STATIC", &s, 0, ID_COUNTDOWN, 20, 73, 290, 48);
                let timer_font = APP.as_ref().unwrap().timer_font;
                SendMessageW(count, WM_SETFONT, timer_font as usize, 1);
                button(hwnd, "Stop", ID_STOP, 103, 143, 130, 40);
            } else {
                let edit = input(hwnd, a.config.last_timer_minutes.clamp(1,10080), ID_INPUT, 20, 85, 64);
                SetWindowSubclass(edit, Some(edit_subclass), 1, hwnd as usize);
                let unit = child(hwnd, "STATIC", "min", 0x0200, ID_MINUTES_LABEL, 90, 85, 32, 40);
                SendMessageW(unit, WM_SETFONT, a.body_font as usize, 1);
                let select = child(hwnd, "COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32 | CBS_OWNERDRAWFIXED as u32 | CBS_HASSTRINGS as u32, ID_ACTION, 128, 85, 116, 180);
                SendMessageW(select, WM_SETFONT, a.body_font as usize, 1);
                for action in PowerAction::ALL {
                    SendMessageW(select, CB_ADDSTRING, 0, wide(action.label()).as_ptr() as isize);
                }
                SendMessageW(select, CB_SETITEMHEIGHT, 0, 30);
                SendMessageW(select, CB_SETITEMHEIGHT, usize::MAX, 34);
                let mut bounds: RECT = zeroed();
                GetWindowRect(select, &mut bounds);
                // Native combo borders vary with the Windows theme.
                SendMessageW(select, CB_SETITEMHEIGHT, usize::MAX, (34 + 40 - (bounds.bottom - bounds.top)) as isize);
                SendMessageW(select, CB_SETCURSEL, a.config.last_power_action as usize, 0);
                button(hwnd, "Start", ID_START, 250, 85, 60, 40);
                SetFocus(edit);
            }
        }
    }
}

unsafe fn popup(settings: bool) {
    unsafe { popup_at(settings, None); }
}
unsafe fn popup_at(settings: bool, position: Option<(i32, i32)>) {
    unsafe {
        let Some(a) = APP.as_mut() else { return };
        if !a.hwnd.is_null() { DestroyWindow(a.hwnd); a.hwnd = null_mut(); }
        a.settings_page = settings;
        let (w, h) = (336, if settings { 380 } else { 220 });
        let mut p: POINT = zeroed();
        GetCursorPos(&mut p);
        let (x, y) = position.unwrap_or((p.x - w / 2, p.y - h - 8));
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, wide("SleepInXWindow").as_ptr(), wide("Sleep In X").as_ptr(),
            WS_POPUP | WS_BORDER | WS_SYSMENU, x, y, w, h, null_mut(), null_mut(), GetModuleHandleW(null_mut()), null_mut());
        a.hwnd = hwnd;
        create_controls(hwnd, settings);
        RegisterHotKey(hwnd, 1, 0, VK_ESCAPE as u32);
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
    }
}

unsafe fn rebuild_timer(hwnd: HWND) {
    unsafe {
        loop {
            let control = GetWindow(hwnd, GW_CHILD);
            if control.is_null() { break; }
            DestroyWindow(control);
        }
        create_controls(hwnd, false);
        InvalidateRect(hwnd, null_mut(), 1);
    }
}
unsafe extern "system" fn edit_subclass(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, parent: usize) -> LRESULT {
    unsafe {
        if msg == WM_KEYDOWN && wp as u32 == 0x0D {
            PostMessageW(parent as HWND, WM_COMMAND, ID_START as usize, 0);
            return 0;
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

fn powercfg(minutes: u32) {
    for mode in ["ac", "dc"] {
        let _ = std::process::Command::new("powercfg.exe").args(["/change", &format!("monitor-timeout-{mode}"), &minutes.to_string()]).creation_flags(0x08000000).status();
    }
}

fn execute_power_action(action: PowerAction) -> Result<(), String> {
    if let Some(hibernate) = action.suspend_mode() {
        suspend(hibernate).map_err(|error| format!("{} fehlgeschlagen: {error}", action.label()))
    } else {
        let status = std::process::Command::new("shutdown.exe")
            .args(["/s", "/t", "0"]).creation_flags(0x08000000).status()
            .map_err(|error| format!("Shutdown fehlgeschlagen: {error}"))?;
        if status.success() { Ok(()) } else { Err(format!("Shutdown fehlgeschlagen: {status}")) }
    }
}

fn suspend(hibernate: bool) -> Result<(), std::io::Error> {
    use windows_sys::Win32::{Security::*, System::Threading::*};
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token) == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let result = (|| {
            let mut luid = zeroed();
            if LookupPrivilegeValueW(null_mut(), wide("SeShutdownPrivilege").as_ptr(), &mut luid) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            let privileges = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }],
            };
            let mut previous: TOKEN_PRIVILEGES = zeroed();
            let mut size = 0;
            if AdjustTokenPrivileges(token, 0, &privileges, std::mem::size_of_val(&previous) as u32, &mut previous, &mut size) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            let error = GetLastError();
            if error != ERROR_SUCCESS {
                return Err(std::io::Error::from_raw_os_error(error as i32));
            }
            // Never force suspension and never fall back to shutdown on failure.
            let result = if SetSuspendState(hibernate, false, false) {
                Ok(())
            } else {
                Err(std::io::Error::last_os_error())
            };
            AdjustTokenPrivileges(token, 0, &previous, 0, null_mut(), null_mut());
            result
        })();
        CloseHandle(token);
        result
    }
}

fn set_autostart(enabled: bool) {
    unsafe {
        let keypath = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let name = wide("SleepInX");
        let mut key: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, keypath.as_ptr(), 0, KEY_SET_VALUE, &mut key) != ERROR_SUCCESS { return; }
        if enabled {
            let exe = std::env::current_exe().unwrap_or_default();
            let value = wide(&format!("\"{}\"", exe.display()));
            RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, value.as_ptr() as *const u8, (value.len() * 2) as u32);
        } else { RegDeleteValueW(key, name.as_ptr()); }
        RegCloseKey(key);
    }
}

mod hue;

fn hue_sync(enable: bool) {
    unsafe {
        if enable && !APP.as_ref().unwrap().hue_was_syncing { return; }
        match hue::set_sync(enable) {
            Ok(was_syncing) => APP.as_mut().unwrap().hue_was_syncing = !enable && was_syncing,
            Err(error) => {
                notify_error(&error);
            }
        }
    }
}
fn notify_error(error: &str) {
    unsafe {
        let Some(a) = APP.as_ref() else { return };
        let mut data: NOTIFYICONDATAW = zeroed();
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = a.main_hwnd;
        data.uID = 1;
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_WARNING;
        for (out, ch) in data.szInfo.iter_mut().take(255).zip(error.encode_utf16()) { *out = ch; }
        let title = wide("Sleep In X");
        data.szInfoTitle[..title.len()].copy_from_slice(&title);
        Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_SELECTED, ODS_FOCUS};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, SetFocus, UnregisterHotKey};

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_CREATE => 0,
            WM_TRAY => {
                match lp as u32 {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => popup(false),
                    WM_RBUTTONUP => popup(true),
                    _ => {}
                }
                0
            }
            WM_COMMAND => {
                match (wp & 0xffff) as i32 {
                    ID_INPUT if (wp >> 16) as u16 == EN_CHANGE as u16 => {
                        let mut b = [0u16; 24];
                        GetWindowTextW(GetDlgItem(hwnd, ID_INPUT), b.as_mut_ptr(), 24);
                        if let Ok(value) = String::from_utf16_lossy(&b).trim_matches('\0').parse::<u32>() {
                            if (1..=10080).contains(&value) {
                                APP.as_mut().unwrap().config.last_timer_minutes = value;
                                save_config();
                            }
                        }
                    }
                    ID_ACTION if (wp >> 16) as u32 == CBN_SELCHANGE => {
                        let index = SendMessageW(GetDlgItem(hwnd, ID_ACTION), CB_GETCURSEL, 0, 0);
                        if let Some(action) = PowerAction::ALL.get(index as usize) {
                            APP.as_mut().unwrap().config.last_power_action = *action;
                            save_config();
                        }
                    }
                    ID_START => {
                        let mut b = [0u16; 24]; GetWindowTextW(GetDlgItem(hwnd, ID_INPUT), b.as_mut_ptr(), 24);
                        let mins = String::from_utf16_lossy(&b).trim_matches(char::from(0)).parse::<u64>().unwrap_or(0);
                        if mins > 0 && mins <= 10080 {
                            let a = APP.as_mut().unwrap(); a.running = true; a.deadline = Some(Instant::now() + std::time::Duration::from_secs(mins * 60));
                            a.config.last_timer_minutes = mins as u32;
                            save_config();
                            powercfg(1); if a.config.disable_hue_sync { hue_sync(false); }
                            rebuild_timer(hwnd);
                        }
                    }
                    ID_STOP => {
                        let a = APP.as_mut().unwrap(); a.running = false; a.deadline = None;
                        powercfg(a.config.default_display_minutes); if a.hue_was_syncing { hue_sync(true); }
                        rebuild_timer(hwnd);
                    }
                    ID_AUTOSTART | ID_HUE => {}
                    ID_SAVE => {
                        let mut b = [0u16; 16]; GetWindowTextW(GetDlgItem(hwnd, ID_DISPLAY), b.as_mut_ptr(), 16);
                        let n = String::from_utf16_lossy(&b).trim_matches(char::from(0)).parse::<u32>().unwrap_or(10).clamp(1, 120);
                        let a = APP.as_mut().unwrap(); a.config.default_display_minutes = n;
                        a.config.run_at_startup = SendMessageW(GetDlgItem(hwnd, ID_AUTOSTART), BM_GETCHECK, 0, 0) == BST_CHECKED as isize;
                        a.config.disable_hue_sync = SendMessageW(GetDlgItem(hwnd, ID_HUE), BM_GETCHECK, 0, 0) == BST_CHECKED as isize;
                        save_config(); set_autostart(a.config.run_at_startup); DestroyWindow(hwnd); APP.as_mut().unwrap().hwnd = null_mut();
                    }
                    ID_BACK => popup(false),
                    ID_EXIT => { PostMessageW(APP.as_ref().unwrap().main_hwnd, WM_APP_EXIT, 0, 0); }
                    _ => {}
                }
                0
            }
            WM_APP_EXIT => {
                let a = APP.as_mut().unwrap();
                if a.running {
                    a.running = false;
                    a.deadline = None;
                    powercfg(a.config.default_display_minutes);
                    if a.hue_was_syncing { hue_sync(true); }
                }
                PostQuitMessage(0);
                0
            }
            WM_TIMER if wp == ID_TIMER => {
                let a = APP.as_mut().unwrap();
                if a.running {
                    if a.deadline.map(|d| d <= Instant::now()).unwrap_or(false) {
                        a.running = false; a.deadline = None; powercfg(a.config.default_display_minutes);
                        if a.hue_was_syncing { hue_sync(true); }
                        if !a.hwnd.is_null() { DestroyWindow(a.hwnd); a.hwnd = null_mut(); }
                        if let Err(error) = execute_power_action(a.config.last_power_action) { notify_error(&error); }
                    } else if !a.hwnd.is_null() {
                        let remain = a.deadline.unwrap().saturating_duration_since(Instant::now()).as_secs();
                        let s = countdown_text(remain, a.config.last_power_action);
                        text(GetDlgItem(a.hwnd, ID_COUNTDOWN), &s);
                    }
                }
                0
            }
            WM_DRAWITEM => {
                let item = &*(lp as *const DRAWITEMSTRUCT);
                if item.CtlID == ID_ACTION as u32 {
                    let a = APP.as_ref().unwrap();
                    let selected = item.itemState & ODS_SELECTED != 0;
                    let brush = if selected { GetSysColorBrush(COLOR_HIGHLIGHT) } else { a.input_brush };
                    FillRect(item.hDC, &item.rcItem, brush);
                    SetBkMode(item.hDC, TRANSPARENT as i32);
                    SetTextColor(item.hDC, if selected { GetSysColor(COLOR_HIGHLIGHTTEXT) } else if a.dark { 0x00F2F2F2 } else { 0x00202020 });
                    let old = SelectObject(item.hDC, a.body_font);
                    if let Some(action) = PowerAction::ALL.get(item.itemID as usize) {
                        let mut rect = item.rcItem;
                        rect.left += 5;
                        DrawTextW(item.hDC, wide(action.label()).as_ptr(), -1, &mut rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                    }
                    SelectObject(item.hDC, old);
                    if item.itemState & ODS_FOCUS != 0 { DrawFocusRect(item.hDC, &item.rcItem); }
                    return 1;
                }
                let input_frame = item.CtlID == 120;
                let color = if input_frame { if APP.as_ref().unwrap().dark { 0x00303030 } else { 0x00F2F2F2 } }
                    else if item.itemState & ODS_SELECTED != 0 { 0x00505050 } else { 0x00383838 };
                let brush = CreateSolidBrush(color);
                FillRect(item.hDC, &item.rcItem, brush);
                DeleteObject(brush);
                let border = CreateSolidBrush(if input_frame { 0x00686868 } else { 0x00585858 });
                FrameRect(item.hDC, &item.rcItem, border);
                DeleteObject(border);
                if !input_frame {
                    SetBkMode(item.hDC, TRANSPARENT as i32);
                    SetTextColor(item.hDC, 0x00FFFFFF);
                    let font = APP.as_ref().map(|a| a.body_font).unwrap_or(GetStockObject(DEFAULT_GUI_FONT));
                    let old = SelectObject(item.hDC, font);
                    let mut value = [0u16; 128];
                    GetWindowTextW(item.hwndItem, value.as_mut_ptr(), 128);
                    let mut rect = item.rcItem;
                    DrawTextW(item.hDC, value.as_ptr(), -1, &mut rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                    SelectObject(item.hDC, old);
                    if item.itemState & ODS_FOCUS != 0 { InflateRect(&mut rect, -4, -4); DrawFocusRect(item.hDC, &rect); }
                }
                1
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORBTN => {
                if let Some(a) = APP.as_ref() {
                    if msg == WM_CTLCOLORBTN {
                        SetTextColor(wp as HDC, 0x00FFFFFF);
                        SetBkColor(wp as HDC, 0x00343434);
                        return a.dark_brush as LRESULT;
                    }
                    if msg == WM_CTLCOLOREDIT {
                        if a.dark {
                            SetTextColor(wp as HDC, 0x00F2F2F2);
                            SetBkColor(wp as HDC, 0x00303030);
                            return a.input_brush as LRESULT;
                        } else {
                            SetTextColor(wp as HDC, 0x00202020);
                            SetBkColor(wp as HDC, 0x00F2F2F2);
                            return a.input_brush as LRESULT;
                        }
                    }
                    if a.dark {
                        SetTextColor(wp as HDC, 0x00F2F2F2);
                        SetBkColor(wp as HDC, 0x00202020);
                        return a.dark_brush as LRESULT;
                    }
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_ERASEBKGND => {
                if let Some(a) = APP.as_ref() {
                    if a.dark {
                        let mut rect: RECT = zeroed();
                        GetClientRect(hwnd, &mut rect);
                        FillRect(wp as HDC, &rect, a.dark_brush);
                        return 1;
                    }
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_HOTKEY if hwnd != APP.as_ref().unwrap().main_hwnd => { DestroyWindow(hwnd); APP.as_mut().unwrap().hwnd = null_mut(); 0 }
            WM_ACTIVATE if (wp & 0xffff) == WA_INACTIVE as usize && hwnd != APP.as_ref().unwrap().main_hwnd => { DestroyWindow(hwnd); APP.as_mut().unwrap().hwnd = null_mut(); 0 }
            WM_CLOSE if hwnd != APP.as_ref().unwrap().main_hwnd => { DestroyWindow(hwnd); APP.as_mut().unwrap().hwnd = null_mut(); 0 }
            WM_DESTROY => {
                if hwnd != APP.as_ref().map(|a| a.main_hwnd).unwrap_or(null_mut()) {
                    UnregisterHotKey(hwnd, 1);
                    if hwnd == APP.as_ref().map(|a| a.hwnd).unwrap_or(null_mut()) { APP.as_mut().unwrap().hwnd = null_mut(); }
                }
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

fn main() {
    unsafe {
        let instance = GetModuleHandleW(null_mut());
        let class = wide("SleepInXWindow");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance, lpszClassName: class.as_ptr(), hCursor: LoadCursorW(null_mut(), IDC_ARROW), hbrBackground: (COLOR_WINDOW + 1) as HBRUSH, ..zeroed() };
        RegisterClassW(&wc);
        let icon = load_app_icon(instance);
        let dark = system_is_dark();
        let dark_brush = CreateSolidBrush(0x00202020);
        let title_font = CreateFontW(-25, 0, 0, 0, FW_SEMIBOLD as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, DEFAULT_PITCH as u32, wide("Segoe UI").as_ptr());
        let body_font = CreateFontW(-20, 0, 0, 0, FW_NORMAL as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, DEFAULT_PITCH as u32, wide("Segoe UI").as_ptr());
        let timer_font = CreateFontW(-25, 0, 0, 0, FW_SEMIBOLD as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, DEFAULT_PITCH as u32, wide("Segoe UI").as_ptr());
        let input_brush = CreateSolidBrush(if dark { 0x00303030 } else { 0x00F2F2F2 });
        APP = Some(App { main_hwnd: null_mut(), hwnd: null_mut(), icon, config: load_config(&exe_dir().join("config.json")), config_path: exe_dir().join("config.json"), running: false, deadline: None, settings_page: false, dark, dark_brush, title_font, body_font, timer_font, input_brush, hue_was_syncing: false });
        let hidden = CreateWindowExW(0, class.as_ptr(), wide("Sleep In X").as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), instance, null_mut());
        APP.as_mut().unwrap().main_hwnd = hidden;
        let mut data: NOTIFYICONDATAW = zeroed();
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32; data.hWnd = hidden; data.uID = 1; data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP; data.uCallbackMessage = WM_TRAY; data.hIcon = icon;
        let tip = wide("Sleep In X"); data.szTip[..tip.len()].copy_from_slice(&tip);
        Shell_NotifyIconW(NIM_ADD, &data);
        SetTimer(hidden, ID_TIMER, 1000, None);
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 { TranslateMessage(&msg); DispatchMessageW(&msg); }
        Shell_NotifyIconW(NIM_DELETE, &data);
        if let Some(a) = APP.take() {
            if !a.icon.is_null() { DestroyIcon(a.icon); }
            if !a.dark_brush.is_null() { DeleteObject(a.dark_brush); }
            if !a.title_font.is_null() { DeleteObject(a.title_font); }
            DeleteObject(a.body_font);
            DeleteObject(a.timer_font);
            DeleteObject(a.input_brush);
        }
    }
}

fn load_app_icon(instance: HINSTANCE) -> HICON {
    unsafe {
        let bytes = include_bytes!("../sleepinx.ico");
        if bytes.len() >= 22 {
            let size = u32::from_le_bytes(bytes[14..18].try_into().unwrap());
            let offset = u32::from_le_bytes(bytes[18..22].try_into().unwrap()) as usize;
            if offset + size as usize <= bytes.len() {
                let icon = CreateIconFromResourceEx(bytes[offset..].as_ptr(), size, 1, 0x0003_0000, 32, 32, LR_DEFAULTCOLOR);
                if !icon.is_null() { return icon; }
            }
        }
        let icon = LoadIconW(instance, 1 as *const u16);
        if !icon.is_null() { icon } else { LoadIconW(null_mut(), IDI_APPLICATION) }
    }
}

fn system_is_dark() -> bool {
    unsafe {
        let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let name = wide("AppsUseLightTheme");
        let mut value: u32 = 1;
        let mut size = std::mem::size_of::<u32>() as u32;
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut value as *mut _ as *mut _, &mut size) == ERROR_SUCCESS && value == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn config_keeps_last_timer_and_supports_old_files() {
        let config: Config = serde_json::from_str(r#"{"default_display_minutes":10}"#).unwrap();
        assert_eq!(config.last_timer_minutes, 30);
        assert_eq!(config.last_power_action, PowerAction::Sleep);
        let config = Config { last_timer_minutes: 47, ..Config::default() };
        let decoded: Config = serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        assert_eq!(decoded.last_timer_minutes, 47);
    }
    #[test]
    fn power_actions_persist_and_map_to_distinct_operations() {
        assert_eq!(PowerAction::Sleep.suspend_mode(), Some(false));
        assert_eq!(PowerAction::Hibernate.suspend_mode(), Some(true));
        assert_eq!(PowerAction::Shutdown.suspend_mode(), None);
        for action in PowerAction::ALL {
            let config = Config { last_power_action: action, ..Config::default() };
            let json = serde_json::to_string(&config).unwrap();
            let decoded: Config = serde_json::from_str(&json).unwrap();
            assert_eq!(decoded.last_power_action, action);
            assert!(json.contains(&action.label().to_lowercase()));
        }
    }
    #[test]
    fn icon_is_valid_and_loads_without_generic_fallback() {
        let bytes = include_bytes!("../sleepinx.ico");
        assert_eq!(i32::from_le_bytes(bytes[26..30].try_into().unwrap()), 64);
        assert_eq!(i32::from_le_bytes(bytes[30..34].try_into().unwrap()), 128);
        unsafe {
            let size = u32::from_le_bytes(bytes[14..18].try_into().unwrap());
            let icon = CreateIconFromResourceEx(bytes[22..].as_ptr(), size, 1, 0x30000, 32, 32, LR_DEFAULTCOLOR);
            assert!(!icon.is_null(), "embedded icon rejected by Windows");
            DestroyIcon(icon);
        }
    }
    #[test]
    fn buttons_paint_dark_background() {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let bitmap = CreateBitmap(100, 50, 1, 32, null_mut());
            assert!(!dc.is_null() && !bitmap.is_null());
            let old = SelectObject(dc, bitmap);
            let item = DRAWITEMSTRUCT {
                CtlType: 4, CtlID: ID_START as u32, itemID: 0, itemAction: 1, itemState: 0,
                hwndItem: null_mut(), hDC: dc, rcItem: RECT { left:0, top:0, right:100, bottom:50 }, itemData: 0,
            };
            wndproc(null_mut(), WM_DRAWITEM, ID_START as usize, &item as *const _ as isize);
            assert_eq!(GetPixel(dc, 8, 8), 0x00383838);
            assert_eq!(GetTextColor(dc), 0x00FFFFFF);
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
        }
    }
}
