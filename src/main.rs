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
const BST_CHECKED: isize = 1;
const BST_UNCHECKED: isize = 0;
const BS_AUTOCHECKBOX: u32 = 0x0003;
const VK_ESCAPE: u32 = 0x1B;

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Config {
    default_display_minutes: u32,
    run_at_startup: bool,
    disable_hue_sync: bool,
}
impl Default for Config {
    fn default() -> Self { Self { default_display_minutes: 10, run_at_startup: false, disable_hue_sync: false } }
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
            if let Ok(data) = serde_json::to_vec_pretty(&a.config) { let _ = std::fs::write(&a.config_path, data); }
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
        let b = child(hwnd, "BUTTON", label, WS_TABSTOP | BS_PUSHBUTTON as u32, id, x, y, w, h);
        let empty = wide("");
        SetWindowTheme(b, empty.as_ptr(), empty.as_ptr());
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
            let val = wide(&val.to_string());
            let edit = CreateWindowExW(WS_EX_CLIENTEDGE, wide("EDIT").as_ptr(), val.as_ptr(),
                WS_CHILD | WS_VISIBLE | ES_NUMBER as u32 | WS_TABSTOP, 20, 99, 290, 38, hwnd,
                ID_DISPLAY as HMENU, GetModuleHandleW(null_mut()), null_mut());
            SendMessageW(edit, WM_SETFONT, font as usize, 1);
            SendMessageW(edit, 0x00D3, 10, 10);
            child(hwnd, "BUTTON", "Mit Windows starten", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX, ID_AUTOSTART, 20, 153, 290, 30);
            child(hwnd, "BUTTON", "Philips Hue Sync während Timer pausieren", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX, ID_HUE, 20, 192, 290, 30);
            button(hwnd, "Speichern", ID_SAVE, 20, 244, 138, 38);
            button(hwnd, "Zurück", ID_BACK, 172, 244, 138, 38);
            button(hwnd, "Beenden", ID_EXIT, 20, 290, 290, 38);
            let a = APP.as_ref().unwrap();
            let auto = GetDlgItem(hwnd, ID_AUTOSTART);
            SendMessageW(auto, BM_SETCHECK, if a.config.run_at_startup { BST_CHECKED as usize } else { BST_UNCHECKED as usize }, 0);
            let hue = GetDlgItem(hwnd, ID_HUE);
            SendMessageW(hue, BM_SETCHECK, if a.config.disable_hue_sync { BST_CHECKED as usize } else { BST_UNCHECKED as usize }, 0);
        } else {
            let a = APP.as_ref().unwrap();
            if a.running {
                let remain = a.deadline.map(|d| d.saturating_duration_since(Instant::now()).as_secs()).unwrap_or(0);
                let s = format!("{:02}:{:02}:{:02}", remain / 3600, (remain / 60) % 60, remain % 60);
                let count = child(hwnd, "STATIC", &s, 0, ID_COUNTDOWN, 20, 73, 290, 48);
                let timer_font = CreateFontW(-32, 0, 0, 0, FW_SEMIBOLD as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, DEFAULT_PITCH as u32, wide("Segoe UI").as_ptr());
                SendMessageW(count, WM_SETFONT, timer_font as usize, 1);
                button(hwnd, "Stop", ID_STOP, 103, 143, 130, 40);
            } else {
                let edit = CreateWindowExW(WS_EX_CLIENTEDGE, wide("EDIT").as_ptr(), wide("30").as_ptr(),
                    WS_CHILD | WS_VISIBLE | ES_NUMBER as u32 | WS_TABSTOP, 20, 85, 190, 40, hwnd,
                    ID_INPUT as HMENU, GetModuleHandleW(null_mut()), null_mut());
                SendMessageW(edit, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT) as usize, 1);
                SendMessageW(edit, 0x00D3, 10, 10);
                SetWindowSubclass(edit, Some(edit_subclass), 1, hwnd as usize);
                button(hwnd, "Start", ID_START, 220, 85, 90, 40);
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
        let (w, h) = (336, if settings { 350 } else if a.running { 220 } else { 166 });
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

unsafe fn popup_position() -> Option<(i32, i32)> {
    unsafe {
        let hwnd = APP.as_ref()?.hwnd;
        if hwnd.is_null() { return None; }
        let mut r: RECT = zeroed();
        if GetWindowRect(hwnd, &mut r) != 0 { Some((r.left, r.top)) } else { None }
    }
}
unsafe extern "system" fn edit_subclass(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, parent: usize) -> LRESULT {
    unsafe {
        if msg == WM_KEYDOWN && wp as u32 == 0x0D {
            SendMessageW(parent as HWND, WM_COMMAND, ID_START as usize, 0);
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

fn hue_sync(enable: bool) {
    // Best-effort pause/resume via NtSuspendProcess for the Hue Sync app, if running.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE { return; }
        let mut entry: PROCESSENTRY32W = zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let name = String::from_utf16_lossy(&entry.szExeFile);
                if name.trim_end_matches('\0').eq_ignore_ascii_case("HueSync.exe") {
                    let proc = OpenProcess(PROCESS_SUSPEND_RESUME, 0, entry.th32ProcessID);
                    if !proc.is_null() {
                        let f = if enable { "NtResumeProcess" } else { "NtSuspendProcess" };
                        let module = GetModuleHandleW(wide("ntdll.dll").as_ptr());
                        let addr = GetProcAddress(module, f.as_bytes().as_ptr());
                        if let Some(call) = addr { let func: unsafe extern "system" fn(HANDLE) -> i32 = std::mem::transmute(call); func(proc); }
                        CloseHandle(proc);
                    }
                }
                if Process32NextW(snap, &mut entry) == 0 { break; }
            }
        }
        CloseHandle(snap);
    }
}

use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Controls::SetWindowTheme;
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
                    ID_START => {
                        let mut b = [0u16; 24]; GetWindowTextW(GetDlgItem(hwnd, ID_INPUT), b.as_mut_ptr(), 24);
                        let mins = String::from_utf16_lossy(&b).trim_matches(char::from(0)).parse::<u64>().unwrap_or(0);
                        if mins > 0 && mins <= 10080 {
                            let position = popup_position();
                            let a = APP.as_mut().unwrap(); a.running = true; a.deadline = Some(Instant::now() + std::time::Duration::from_secs(mins * 60));
                            powercfg(1); if a.config.disable_hue_sync { hue_sync(false); }
                            popup_at(false, position);
                        }
                    }
                    ID_STOP => {
                        let a = APP.as_mut().unwrap(); a.running = false; a.deadline = None;
                        powercfg(a.config.default_display_minutes); if a.config.disable_hue_sync { hue_sync(true); }
                        popup_at(false, popup_position());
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
                    if a.config.disable_hue_sync { hue_sync(true); }
                }
                PostQuitMessage(0);
                0
            }
            WM_TIMER if wp == ID_TIMER => {
                let a = APP.as_mut().unwrap();
                if a.running {
                    if a.deadline.map(|d| d <= Instant::now()).unwrap_or(false) {
                        a.running = false; a.deadline = None; powercfg(a.config.default_display_minutes);
                        if a.config.disable_hue_sync { hue_sync(true); }
                        SetSuspendState(false, true, false);
                        if !a.hwnd.is_null() { DestroyWindow(a.hwnd); a.hwnd = null_mut(); }
                    } else if !a.hwnd.is_null() {
                        let remain = a.deadline.unwrap().saturating_duration_since(Instant::now()).as_secs();
                        let s = format!("{:02}:{:02}:{:02}", remain / 3600, (remain / 60) % 60, remain % 60);
                        text(GetDlgItem(a.hwnd, ID_COUNTDOWN), &s);
                    }
                }
                0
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
                            SetBkColor(wp as HDC, 0x00202020);
                            return a.dark_brush as LRESULT;
                        } else {
                            SetTextColor(wp as HDC, 0x00202020);
                            SetBkColor(wp as HDC, 0x00FFFFFF);
                            return GetSysColorBrush(COLOR_WINDOW) as LRESULT;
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
        APP = Some(App { main_hwnd: null_mut(), hwnd: null_mut(), icon, config: load_config(&exe_dir().join("config.json")), config_path: exe_dir().join("config.json"), running: false, deadline: None, settings_page: false, dark, dark_brush, title_font });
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
