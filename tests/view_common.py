"""What the tests of the live view share. python view_....py --hidden OFFHANDY.EXE tests the live view of this program on a Windows
desktop of its own, which nobody sees: import this module first, and the script starts itself again there."""
import ctypes, hidden, json, os, shutil, subprocess, sys, tempfile, time
from ctypes import wintypes as w

OUT = os.environ.setdefault('OFFHANDY_TEST_FOLDER', os.path.join(tempfile.gettempdir(), 'offhandy-view-tests'))  # logs, the copy of the tool, its profile
os.makedirs(OUT, exist_ok=True)
u = ctypes.windll.user32
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))


if sys.argv[1:2] == ['--hidden'] and sys.argv[2:]:
    hidden.run(sys.argv[0], sys.argv[2:], OUT, 600)
if sys.argv[1:2] != ['--log']:
    sys.exit('only with --hidden OFFHANDY.EXE: nothing may appear on the screen of the user')
sys.stdout = sys.stderr = open(sys.argv[2], 'a', encoding='utf-8', buffering=1)
EXE = os.path.abspath(sys.argv[3])
import web_tests as R

for name, args, result in (
        ('GetWindow', [w.HWND, w.UINT], w.HWND), ('IsWindowVisible', [w.HWND], w.BOOL), ('GetWindowLongW', [w.HWND, ctypes.c_int], ctypes.c_long),
        ('MonitorFromWindow', [w.HWND, w.DWORD], w.HMONITOR), ('GetMonitorInfoW', [w.HMONITOR, ctypes.c_void_p], w.BOOL),
        ('SetWindowPos', [w.HWND, w.HWND] + [ctypes.c_int] * 4 + [w.UINT], w.BOOL),
        ('ShowWindow', [w.HWND, ctypes.c_int], w.BOOL), ('DestroyWindow', [w.HWND], w.BOOL),
        ('CreateWindowExW', [w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD] + [ctypes.c_int] * 4 + [w.HWND, w.HMENU, w.HINSTANCE, w.LPVOID], w.HWND)):
    getattr(u, name).argtypes, getattr(u, name).restype = args, result


def cls(h):
    b = ctypes.create_unicode_buffer(100)
    u.GetClassNameW(w.HWND(h), b, 100)
    return b.value


def rect(h):
    r = w.RECT()
    u.GetWindowRect(w.HWND(h), ctypes.byref(r))
    return r.left, r.top, r.right, r.bottom


class Screen(ctypes.Structure):
    _fields_ = [('size', w.DWORD), ('whole', w.RECT), ('work', w.RECT), ('flags', w.DWORD)]


def in_corner(h):
    """Whether a window is in the lower right corner of its screen, above the taskbar."""
    screen, r = Screen(ctypes.sizeof(Screen)), rect(h)
    u.GetMonitorInfoW(u.MonitorFromWindow(h, 2), ctypes.byref(screen))
    return abs(screen.work.right - r[2]) < 30 and abs(screen.work.bottom - r[3]) < 30


def order():
    """The visible windows from the top to the bottom."""
    out = []

    @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def each(h, _):
        if u.IsWindowVisible(h):
            out.append(h)
        return True
    u.EnumWindows(each, 0)
    return out


def layers_there():
    return {cls(h).split('_')[1]: h for h in order() if cls(h).startswith('OffhandyView_')}


def window(title, x, y, width, height, style=0x10CF0000):
    """A window that never takes the focus. It lies on top of the others of this desktop."""
    h = u.CreateWindowExW(0x08000080, 'Static', title, style, x, y, width, height, None, None, None, None)
    u.SetWindowPos(h, 0, 0, 0, 0, 0, 0x13)
    return h


def start():
    """The live view with an open stdin, in the same size on every screen."""
    return subprocess.Popen([EXE, '--view'], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, env=dict(os.environ, OFFHANDY_VIEW_CAPTURE='1', OFFHANDY_VIEW_SCALE='1'))


def send(process, **message):
    process.stdin.write((json.dumps(message) + '\n').encode())
    process.stdin.flush()
