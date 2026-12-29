"""Puts the desktop of the test VM back between two runs. Runs in the VM.
  python sweep.py mark           notes which programs run now. Fails when a window is open: somebody else is at work there, or left it behind.
                                 Was that already noted since Windows started, then a benchmark was stopped in the middle: this sweeps, and the first note stays
  python sweep.py sweep [JSON]   ends every program that was started since then, lets go of mouse buttons and keys, closes all windows, and empties Downloads and
                                 the folders in JSON: {"FOLDER": ["what stays in it", ...], ...}
Both print which buttons and keys were held down: {"held": [...]}"""
import csv, ctypes, json, os, pathlib, shutil, stat, subprocess, sys, time
from ctypes import wintypes

MARK = pathlib.Path(__file__).with_name('mark.json')
# These belong to Windows, or to the connection with the PC outside. They come and go by themselves.
KEEP = {'csrss.exe', 'winlogon.exe', 'dwm.exe', 'explorer.exe', 'sihost.exe', 'svchost.exe', 'taskhostw.exe', 'fontdrvhost.exe', 'ctfmon.exe', 'smartscreen.exe', 'pythonw.exe', 'tasklist.exe', 'conhost.exe'}
BUTTONS = {'left button': (1, 0x04, 0), 'right button': (2, 0x10, 0), 'middle button': (4, 0x40, 0), 'fourth button': (5, 0x100, 1), 'fifth button': (6, 0x100, 2)}  # key code, and how mouse_event lets go
KEYS = {'left Shift': (0xA0, 2), 'right Shift': (0xA1, 2), 'left Ctrl': (0xA2, 2), 'right Ctrl': (0xA3, 3), 'left Alt': (0xA4, 2), 'right Alt': (0xA5, 3), 'left Windows key': (0x5B, 3), 'right Windows key': (0x5C, 3)}
user32, kernel32 = ctypes.windll.user32, ctypes.windll.kernel32
kernel32.GetTickCount64.restype = ctypes.c_ulonglong


def programs():
    """{(process id, name)} of all programs in the session of the user, without this one and the one that has started it: speed.py."""
    session = wintypes.DWORD(); kernel32.ProcessIdToSessionId(os.getpid(), ctypes.byref(session))
    rows = csv.reader(subprocess.run(['tasklist', '/fo', 'csv', '/nh'], capture_output=True, text=True).stdout.splitlines())
    return {(row[1], row[0].lower()) for row in rows if len(row) > 3 and row[3] == str(session.value) and row[0].lower() not in KEEP and int(row[1]) not in (os.getpid(), os.getppid())}


def windows():
    """{handle: title} of the open windows, without the desktop and the parts of Windows that are never closed."""
    titles = {}

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(window, _):
        title, hidden = ctypes.create_unicode_buffer(200), wintypes.DWORD()
        user32.GetWindowTextW(window, title, 200); ctypes.windll.dwmapi.DwmGetWindowAttribute(window, 14, ctypes.byref(hidden), 4)  # cloaked: made visible, but not shown
        if user32.IsWindowVisible(window) and title.value and not hidden.value and title.value not in ('Program Manager', 'Windows Input Experience'): titles[window] = title.value
        return True
    user32.EnumWindows(each, 0)
    return titles


def let_go():
    """A tool that is stopped in the middle can leave a button or a key held down, and then real clicks and keys go wrong for the next tool. Gives the names of what was held."""
    held = [name for name, (code, *_) in {**BUTTONS, **KEYS}.items() if user32.GetAsyncKeyState(code) & 0x8000]
    for name in held:
        if name in KEYS: user32.keybd_event(KEYS[name][0], 0, KEYS[name][1], 0)
        else: user32.mouse_event(BUTTONS[name][1], 0, 0, BUTTONS[name][2], 0)
    return held


def close_windows():
    """What is still open belongs to File Explorer, which stays: folders and its dialogs. When one of them does not close, Explorer has to start anew."""
    for attempt in range(40):
        if not (left := windows()): return
        if attempt == 25: subprocess.run(['taskkill', '/F', '/IM', 'explorer.exe'], capture_output=True); time.sleep(1); os.startfile('explorer.exe'); time.sleep(3)
        for window in left: user32.PostMessageW(window, 0x10, 0, 0)  # WM_CLOSE
        time.sleep(0.2)
    sys.exit(f'these windows do not close: {list(left.values())}')


def writable(remove, path, _):
    """A folder that File Explorer or a tool has marked as read-only cannot be removed before that mark is gone."""
    os.chmod(path, stat.S_IWRITE); remove(path)


def empty(folder, stays):
    """Also when a program that has just ended still holds a file for a moment."""
    folder.mkdir(parents=True, exist_ok=True); end = time.time() + 15
    while True:
        try:
            for entry in folder.iterdir():
                if entry.name not in stays: shutil.rmtree(entry, onexc=writable) if entry.is_dir() else (entry.chmod(stat.S_IWRITE), entry.unlink())
            return
        except OSError as problem:
            if time.time() > end: sys.exit(f'could not empty {folder}: {problem}')
            time.sleep(0.4)


if ctypes.windll.shell32.IsUserAnAdmin(): sys.exit('The runner in the VM has admin rights, which programs of a user do not have. Start the VM again.')
started, held = time.time() - kernel32.GetTickCount64() / 1000, []
note = json.loads(MARK.read_text('utf-8')) if MARK.exists() else {'started': 0}
if abs(note['started'] - started) < 300:  # seconds: the clock of a VM jumps a little
    for _ in range(5):  # a browser needs a moment to end all its parts
        new = programs() - {tuple(program) for program in note['programs']}
        if not new: break
        subprocess.run(['taskkill', '/F'] + [part for pid, _ in new for part in ('/PID', pid)], capture_output=True)
        time.sleep(0.2)
    held = let_go(); close_windows()
    for folder, stays in {r'%USERPROFILE%\Downloads': [], **json.loads(sys.argv[2] if len(sys.argv) > 2 else '{}')}.items(): empty(pathlib.Path(os.path.expandvars(folder)), stays)
elif sys.argv[1] != 'mark': sys.exit('Windows was started again since "mark": nobody knows which programs belong to it')
else:
    if open_now := windows(): sys.exit(f'The desktop of the VM is not empty: {list(open_now.values())}')
    held = let_go(); MARK.write_text(json.dumps({'started': started, 'programs': sorted(programs())}), 'utf-8')
print(json.dumps({'held': held}))
