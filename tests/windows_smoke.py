"""Exercise a disposable copy of the real EXE. Restores AC/DC display settings.

Run: python tests/windows_smoke.py path/to/SleepInX.exe
"""
import ctypes as c
from ctypes import wintypes as w
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time
import uuid

u = c.WinDLL("user32", use_last_error=True)
u.FindWindowW.argtypes = [w.LPCWSTR, w.LPCWSTR]
u.FindWindowW.restype = w.HWND
u.GetDlgItem.argtypes = [w.HWND, c.c_int]
u.GetDlgItem.restype = w.HWND
u.GetWindow.argtypes = [w.HWND, w.UINT]
u.GetWindow.restype = w.HWND
u.SendMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
u.SendMessageW.restype = w.LPARAM
u.GetWindowRect.argtypes = [w.HWND, c.POINTER(w.RECT)]
u.GetWindowLongW.argtypes = [w.HWND, c.c_int]
callback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
u.CreateDesktopW.argtypes = [w.LPCWSTR, w.LPCWSTR, c.c_void_p, w.DWORD, w.DWORD, c.c_void_p]
u.CreateDesktopW.restype = w.HANDLE
u.EnumDesktopWindows.argtypes = [w.HANDLE, callback, w.LPARAM]
u.CloseDesktop.argtypes = [w.HANDLE]
u.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
u.IsWindowVisible.argtypes = [w.HWND]

def windows(pid):
    found = []
    @callback
    def visit(hwnd, _):
        process = w.DWORD()
        u.GetWindowThreadProcessId(hwnd, c.byref(process))
        if process.value == pid:
            found.append(hwnd)
        return True
    u.EnumDesktopWindows(desktop, visit, 0)
    return found

def wait_for(predicate):
    deadline = time.monotonic() + 6
    while time.monotonic() < deadline:
        result = predicate()
        if result:
            return result
        time.sleep(0.05)
    raise AssertionError("Windows UI operation timed out")

def rect(hwnd):
    r = w.RECT()
    assert u.GetWindowRect(hwnd, c.byref(r))
    return r.left, r.top, r.right, r.bottom

def command(hwnd, n):
    u.SendMessageW(hwnd, 0x0111, n, 0)

def power(*args):
    return subprocess.check_output(["powercfg.exe", *args], creationflags=0x08000000)

old = re.findall(rb"0x([0-9a-fA-F]+)", power("/query", "SCHEME_CURRENT", "SUB_VIDEO", "VIDEOIDLE"))[-2:]
assert len(old) == 2
root = Path(os.environ["TEMP"]) / "opencode"
root.mkdir(exist_ok=True)
work = Path(tempfile.mkdtemp(prefix="sleepinx-smoke-", dir=root))
exe = work / "SleepInX.exe"
shutil.copy2(sys.argv[1], exe)
(work / "config.json").write_text(json.dumps({"last_timer_minutes": 4321}), encoding="utf-8")
desktop_name = "SleepInXTest" + uuid.uuid4().hex
desktop = u.CreateDesktopW(desktop_name, None, None, 0, 0x10000000, None)
assert desktop, c.get_last_error()
u.SetThreadDesktop.argtypes = [w.HANDLE]
assert u.SetThreadDesktop(desktop), c.get_last_error()
class STARTUPINFO(c.Structure):
    _fields_ = [
        ("cb", w.DWORD), ("reserved", w.LPWSTR), ("desktop", w.LPWSTR), ("title", w.LPWSTR),
        ("x", w.DWORD), ("y", w.DWORD), ("cx", w.DWORD), ("cy", w.DWORD),
        ("charsx", w.DWORD), ("charsy", w.DWORD), ("fill", w.DWORD), ("flags", w.DWORD),
        ("show", w.WORD), ("reservedsize", w.WORD), ("reservedbytes", c.c_void_p),
        ("stdin", w.HANDLE), ("stdout", w.HANDLE), ("stderr", w.HANDLE),
    ]
class PROCESS_INFORMATION(c.Structure):
    _fields_ = [("process", w.HANDLE), ("thread", w.HANDLE), ("pid", w.DWORD), ("tid", w.DWORD)]
k = c.WinDLL("kernel32", use_last_error=True)
k.CreateProcessW.argtypes = [w.LPCWSTR, w.LPWSTR, c.c_void_p, c.c_void_p, w.BOOL, w.DWORD, c.c_void_p, w.LPCWSTR, c.POINTER(STARTUPINFO), c.POINTER(PROCESS_INFORMATION)]
k.WaitForSingleObject.argtypes = [w.HANDLE, w.DWORD]
k.GetExitCodeProcess.argtypes = [w.HANDLE, c.POINTER(w.DWORD)]
k.TerminateProcess.argtypes = [w.HANDLE, w.UINT]
k.CloseHandle.argtypes = [w.HANDLE]
info = STARTUPINFO()
info.cb = c.sizeof(info)
info.desktop = desktop_name
proc = PROCESS_INFORMATION()
assert k.CreateProcessW(str(exe), None, None, None, False, 0, None, str(work), c.byref(info), c.byref(proc)), c.get_last_error()
class Process:
    pid = proc.pid
    @property
    def returncode(self):
        return self.poll()
    def poll(self):
        code = w.DWORD()
        k.GetExitCodeProcess(proc.process, c.byref(code))
        return None if code.value == 259 else code.value
    def wait(self, timeout):
        if k.WaitForSingleObject(proc.process, int(timeout*1000)) != 0:
            raise subprocess.TimeoutExpired(str(exe), timeout)
        return self.poll()
    def terminate(self):
        k.TerminateProcess(proc.process, 1)
process = Process()
try:
    hidden = wait_for(lambda: windows(process.pid))
    hidden = hidden[0]
    u.SendMessageW(hidden, 0x0401, 1, 0x0202)  # tray left-click
    popup = wait_for(lambda: next((h for h in windows(process.pid) if u.IsWindowVisible(h)), None))
    u.SetWindowPos.argtypes = [w.HWND, w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.UINT]
    u.SetWindowPos(popup, None, 100, 100, 0, 0, 0x0015)
    before = rect(popup)
    edit = u.GetDlgItem(popup, 100)
    assert edit
    buffer = c.create_unicode_buffer(32)
    u.GetWindowTextW.argtypes = [w.HWND, w.LPWSTR, c.c_int]
    u.GetWindowTextW(edit, buffer, 32)
    assert buffer.value == "4321", buffer.value
    u.SendMessageW(edit, 0x00B1, 0, -1)  # EM_SETSEL: select all
    for ch in "47":
        u.SendMessageW(edit, 0x0102, ord(ch), 0)  # WM_CHAR: real edit notifications
    wait_for(lambda: json.loads((work / "config.json").read_text())["last_timer_minutes"] == 47)
    start = u.GetDlgItem(popup, 101)
    select = u.GetDlgItem(popup, 111)
    unit = u.GetDlgItem(popup, 112)
    frame = u.GetDlgItem(popup, 120)
    assert select and unit and frame
    assert u.SendMessageW(select, 0x0146, 0, 0) == 3  # CB_GETCOUNT
    assert u.SendMessageW(select, 0x0147, 0, 0) == 0  # default: Sleep
    row_rects = [rect(h) for h in (frame, unit, select, start)]
    assert len({r[1] for r in row_rects}) == 1, row_rects
    assert len({r[3] for r in row_rects}) == 1, row_rects
    assert rect(frame)[2] - rect(frame)[0] == 64
    g = c.WinDLL("gdi32", use_last_error=True)
    u.GetDC.argtypes = [w.HWND]
    u.GetDC.restype = w.HDC
    u.ReleaseDC.argtypes = [w.HWND, w.HDC]
    g.SelectObject.argtypes = [w.HDC, w.HANDLE]
    g.SelectObject.restype = w.HANDLE
    g.GetTextExtentPoint32W.argtypes = [w.HDC, w.LPCWSTR, c.c_int, c.POINTER(w.SIZE)]
    dc = u.GetDC(edit)
    old_font = g.SelectObject(dc, u.SendMessageW(edit, 0x0031, 0, 0))
    try:
        for label, available in (("9999", rect(edit)[2] - rect(edit)[0]),
                                 ("min", 32), ("Hibernate", 116 - 28), ("Start", 60 - 8)):
            size = w.SIZE()
            assert g.GetTextExtentPoint32W(dc, label, len(label), c.byref(size))
            assert size.cx <= available, (label, size.cx, available)
    finally:
        g.SelectObject(dc, old_font)
        u.ReleaseDC(edit, dc)
    for index, name in enumerate(("sleep", "hibernate", "shutdown")):
        u.SendMessageW(select, 0x014E, index, 0)  # CB_SETCURSEL
        command(popup, 111 | (1 << 16))  # CBN_SELCHANGE
        assert json.loads((work / "config.json").read_text())["last_power_action"] == name
    # Reopening must restore the saved choice, without executing any power action.
    u.SendMessageW(popup, 0x0010, 0, 0)
    u.SendMessageW(hidden, 0x0401, 1, 0x0202)
    popup = wait_for(lambda: next((h for h in windows(process.pid) if u.IsWindowVisible(h)), None))
    u.SetWindowPos(popup, None, 100, 100, 0, 0, 0x0015)
    assert rect(popup) == before
    select = u.GetDlgItem(popup, 111)
    assert u.SendMessageW(select, 0x0147, 0, 0) == 2
    start = u.GetDlgItem(popup, 101)
    assert u.GetWindowLongW(start, -16) & 0xF == 0xB, "Button is not owner-drawn"
    # The actual painting is covered by the Rust GDI unit test.
    command(popup, 101)
    wait_for(lambda: u.GetDlgItem(popup, 102))
    assert rect(popup) == before, "Start changed position or size"
    assert not u.GetDlgItem(popup, 100), "Input remains visible"
    assert json.loads((work / "config.json").read_text())["last_timer_minutes"] == 47
    # Validate that the counter is updated without replacing the window.
    counter = u.GetDlgItem(popup, 110)
    u.GetWindowTextW(counter, buffer, 32)
    assert " bis Shutdown" in buffer.value, buffer.value
    initial_count = buffer.value
    def countdown_changed():
        u.GetWindowTextW(counter, buffer, 32)
        return initial_count != buffer.value
    wait_for(countdown_changed)
    command(popup, 102)
    wait_for(lambda: u.GetDlgItem(popup, 100))
    assert rect(popup) == before, "Stop changed position or size"
    u.GetWindowTextW(u.GetDlgItem(popup, 100), buffer, 32)
    assert buffer.value == "47", "Last timer value was lost"
    assert u.SendMessageW(u.GetDlgItem(popup, 111), 0x0147, 0, 0) == 2
    u.SendMessageW(hidden, 0x0401, 1, 0x0205)  # tray right-click
    settings = wait_for(lambda: next((h for h in windows(process.pid) if u.GetDlgItem(h, 104)), None))
    settings_input = u.GetDlgItem(settings, 109)
    settings_unit = u.GetDlgItem(settings, 112)
    settings_frame = u.GetDlgItem(settings, 120)
    assert settings_input and settings_unit and settings_frame
    assert rect(settings_frame)[2] - rect(settings_frame)[0] == 64
    assert rect(settings_unit)[0] == rect(settings_frame)[2] + 6
    command(settings, 104)
    process.wait(timeout=6)
    assert process.returncode == 0
    print("PASS: aligned controls, all power selections, remembered input/action, stable Start/Stop geometry, live countdown, Exit")
    print("Disposable test directory:", work)
finally:
    if process.poll() is None:
        # Close only the disposable test instance, not the user's running app.
        for hwnd in windows(process.pid):
            u.SendMessageW(hwnd, 0x800A, 0, 0)
        try:
            process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            process.terminate()
    for mode, value in zip(["ac", "dc"], old):
        power(f"/set{mode}valueindex", "SCHEME_CURRENT", "SUB_VIDEO", "VIDEOIDLE", str(int(value, 16)))
    power("/setactive", "SCHEME_CURRENT")
    u.CloseDesktop(desktop)
    k.CloseHandle(proc.thread)
    k.CloseHandle(proc.process)
