# python tests/hands_tests.py --real OFFHANDY.EXE [CASE...]     tests `offhandy hands` on windows of its own (hands_window.cs)
# Only for a test machine: for some minutes it moves the real mouse, types, and takes the front window. It plays the user too: what comes without the mark of
# Offhandy counts as theirs, as over a remote control.
import base64, ctypes, hidden, http.server, itertools, json, os, re, shutil, subprocess, sys, tempfile, threading, time, traceback
from ctypes import wintypes as w

HERE, HIDE = os.path.dirname(os.path.abspath(__file__)), 0x08000000
WORK = tempfile.mkdtemp(prefix='offhandy-hands-'); HOME, APP = os.path.join(WORK, 'home'), os.path.join(WORK, 'hands_window.exe')
u, g, k = ctypes.WinDLL('user32', use_last_error=True), ctypes.WinDLL('gdiplus'), ctypes.WinDLL('kernel32')
u.SetProcessDpiAwarenessContext.argtypes = [ctypes.c_void_p]; u.SetProcessDpiAwarenessContext(-4)
u.WindowFromPoint.argtypes, u.WindowFromPoint.restype, u.GetForegroundWindow.restype = [w.POINT], w.HWND, w.HWND
u.LoadKeyboardLayoutW.restype = ctypes.c_void_p; u.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, ctypes.c_ssize_t]
u.CreateWindowExW.argtypes = [w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD] + [ctypes.c_int] * 4 + [w.HWND, w.HMENU, w.HINSTANCE, ctypes.c_void_p]; u.CreateWindowExW.restype = w.HWND
SCREEN = u.GetSystemMetrics(0), u.GetSystemMetrics(1)
LOGS, CASES, TIMES = itertools.count(), {}, {}
ALLOWED = os.path.join(os.path.expanduser('~'), '.offhandy', 'hands'); WAS_ALLOWED = os.path.exists(ALLOWED)


# ---------------------------------------------------------------- the tool

def hands(*steps, session='one', code=0):
    """The output of one call, which must end with this exit code. None: with any."""
    env = {**os.environ, 'OFFHANDY_HOME': HOME, 'CLAUDE_CODE_SESSION_ID': session}
    start = time.perf_counter()
    r = subprocess.run([EXE, 'hands', *map(str, steps)], capture_output=True, encoding='utf-8', timeout=200, env=env, creationflags=HIDE)
    hands.seconds, hands.code, out = time.perf_counter() - start, r.returncode, r.stdout + r.stderr
    assert code in (None, r.returncode), f'{steps} ended with {r.returncode}: {out}'
    return out


def allow(yes=True):
    os.makedirs(os.path.dirname(ALLOWED), exist_ok=True)
    if yes: open(ALLOWED, 'w').close()
    elif os.path.exists(ALLOWED): os.remove(ALLOWED)


def size():
    """The size of a picture of the main screen."""
    longest = max(SCREEN); return SCREEN if longest <= 1568 else tuple((side * 1568 + longest // 2) // longest for side in SCREEN)


def spot(x, y):
    """The place in the picture for a pixel of the screen, and the pixel that a click there must hit."""
    place = [(2 * at + 1) * small // (2 * large) for at, small, large in zip((x, y), size(), SCREEN)]
    return '%d,%d' % tuple(place), tuple((2 * at + 1) * large // (2 * small) for at, small, large in zip(place, size(), SCREEN))


def color(file, x, y):
    """A pixel of a picture, as red, green and blue."""
    token, picture, argb, start = ctypes.c_size_t(), ctypes.c_void_p(), w.DWORD(), (ctypes.c_uint32 * 6)(1)
    g.GdiplusStartup(ctypes.byref(token), start, None); assert g.GdipCreateBitmapFromFile(file, ctypes.byref(picture)) == 0, file
    g.GdipBitmapGetPixel(picture, x, y, ctypes.byref(argb)); g.GdipDisposeImage(picture); return tuple(argb.value >> n & 255 for n in (16, 8, 0))


def alike(a, b): return all(abs(one - other) < 12 for one, other in zip(a, b))


def picture(out): return re.search(r'picture of screen \d+ of \d+: (.+\.jpg) \((\d+) x (\d+)\)', out)


# ---------------------------------------------------------------- the user

def key(code, up=None):
    """The user presses a key."""
    for flag in ([0, 2] if up is None else [2 if up else 0]): u.keybd_event(code, 0, flag, 0)


def press_middle():
    try: u.mouse_event(0x20, 0, 0, 0, 0)
    finally: u.mouse_event(0x40, 0, 0, 0, 0)


class Touch(ctypes.Structure):
    """POINTER_TOUCH_INFO, with only what a finger needs."""
    _fields_ = [('kind', w.DWORD), ('id', w.DWORD), ('frame', w.DWORD), ('flags', w.DWORD), ('device', w.HANDLE), ('window', w.HWND), ('at', w.POINT), ('rest', ctypes.c_uint64 * 14)]


def finger(x, y):
    """The user puts a finger on the screen for a moment. Windows makes no event of the mouse from it, as in a program that handles touches itself."""
    touch = Touch(kind=2, at=w.POINT(x, y))
    for flags in 0x10006, *[0x20006] * 8, 0x48000: touch.flags = flags; assert u.InjectTouchInput(1, ctypes.byref(touch)), ctypes.get_last_error(); time.sleep(.03)


def let_go():
    """Releases every button and shortcut key that a case has left down: with one of them nothing works as it should, also after this program."""
    for code, up in (1, 4), (2, 0x10), (4, 0x40):
        if u.GetAsyncKeyState(code) & 0x8000: u.mouse_event(up, 0, 0, 0, 0)
    for code in 9, 0x10, 0x11, 0x12, 0x5B, 0x5C:
        if u.GetAsyncKeyState(code) & 0x8000: key(code, up=True)


def after(seconds, act):
    timer = threading.Timer(seconds, act); timer.start(); return timer


def wait(test, seconds=5):
    end = time.time() + seconds
    while not (found := test()) and time.time() < end: time.sleep(.01)
    return found


def text(h): t = ctypes.create_unicode_buffer(300); u.GetWindowTextW(w.HWND(h), t, 300); return t.value


def write(h, words): u.SendMessageW(w.HWND(h), 0xC, 0, ctypes.c_wchar_p(words)); time.sleep(.1)


def to_front(h):
    """Without the user: the empty event has the mark of Offhandy, and Windows lets only the program with the last input do this. While Offhandy types, that is Offhandy."""
    def done(): u.mouse_event(0, 0, 0, 0, 0x0ff4a4d); u.SetForegroundWindow(w.HWND(h)); return wait(lambda: u.GetForegroundWindow() == h, .03)
    assert wait(done), f'{text(u.GetForegroundWindow())} is in front, not {text(h)}'


def windows(test):
    found = []
    def each(h, _):
        if u.IsWindowVisible(w.HWND(h)) and test(h): found.append(h)
        return True
    u.EnumWindows(ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)(each), 0); return found


def frame():
    """The windows of the frame around the screen."""
    name = ctypes.create_unicode_buffer(100)
    return windows(lambda h: u.GetClassNameW(w.HWND(h), name, 100) and name.value.startswith('OffhandyHands'))


class Window:
    """One of the test windows. heard() is what it has got since the last clear()."""
    all = []
    def __init__(self, kind='canvas', title='Hands test', x=300, y=120, width=620, height=760, exe=None):
        self.title, self.log, self.done = title, os.path.join(WORK, f'heard{next(LOGS)}.txt'), 0
        self.p = subprocess.Popen([exe or APP, kind, title, *map(str, (x, y, width, height)), self.log]); Window.all.append(self)
        ready = wait(lambda: os.path.exists(self.log) and re.search(r'^ready (\d+)$', open(self.log, encoding='utf-8').read(), re.M), 20); assert ready, 'the test window did not start'
        self.h = int(ready[1])
    def lines(self): return open(self.log, encoding='utf-8').read().split('\n')[:-1]
    def clear(self): self.done = len(self.lines())
    def heard(self, *kinds):
        """The lines that begin with one of these words, or all but those about the mouse being moved and the window being in front."""
        return [line for line in self.lines()[self.done:] if (line.split()[0] in kinds if kinds else line.split()[0] not in ('move', 'active', 'inactive', 'ready'))]
    def at(self, x, y): p = w.POINT(x, y); u.ClientToScreen(w.HWND(self.h), ctypes.byref(p)); return p.x, p.y
    def inside(self, x, y): p = w.POINT(x, y); u.ScreenToClient(w.HWND(self.h), ctypes.byref(p)); return f'{p.x},{p.y}'
    def control(self, x, y): return u.WindowFromPoint(w.POINT(*self.at(x, y)))
    def put(self, x, y): u.SetWindowPos(w.HWND(self.h), None, x, y, 0, 0, 0x15)
    def end(self): self.p.kill(); self.p.wait(); Window.all.remove(self)


def case(f): CASES[f.__name__] = f; return f


# ---------------------------------------------------------------- the cases

@case
def permission():
    allow(False); window = Window(); os.makedirs(HOME, exist_ok=True); open(os.path.join(HOME, 'hands'), 'w').close()  # Claude can make that one
    for steps in ['--look'], ['--list'], ['--app', window.title, '--key', 'a']:
        out = hands(*steps, code=1); assert 'REFUSED' in out and ALLOWED in out, out
    assert not window.heard() and not frame()
    allow(); assert picture(hands('--look')) and not frame(), 'a look needs no mouse'


@case
def sees():
    window = Window(); out = hands('--app', window.title, '--look'); found = picture(out); assert found, out
    assert (int(found[2]), int(found[3])) == size() and f'in front: "{window.title}"' in out, out
    orange, blue = (255, 165, 0), (20, 40, 60)
    for x, y, want in (120, 115, orange), (90, 115, blue), (150, 115, blue), (120, 90, blue), (120, 140, blue):
        place = spot(*window.at(x, y))[0]; got = color(found[1], *map(int, place.split(','))); assert alike(got, want), f'{x},{y} is {got}'


@case
def places():
    window = Window(); hands('--app', window.title, '--look'); wanted = []
    for x, y in (3, 3), (300, 200), (301, 203), (555, 700), (17, 511):
        place, hit = spot(*window.at(x, y)); wanted.append(window.inside(*hit)); hands('--click', place)
    got = [line.split()[-1] for line in window.heard('down')]; assert got == wanted, f'{got}, not {wanted}'
    for x in 0, SCREEN[0] // 2, SCREEN[0] - 1:
        place, hit = spot(x, min(x, SCREEN[1] - 1)); hands('--look', '--move', place); at = w.POINT(); u.GetCursorPos(ctypes.byref(at)); assert (at.x, at.y) == hit, f'{place}: {at.x},{at.y}, not {hit}'
    for bad in '-1,5', f'{size()[0]},5', f'5,{size()[1]}': assert 'not in the picture' in hands('--click', bad, code=1)


@case
def buttons():
    window = Window(); hands('--app', window.title, '--look'); (a, at), (b, to) = (spot(*window.at(*p)) for p in ((200, 200), (400, 450))); start, stop = window.inside(*at), window.inside(*to)
    hands('--right', a); assert window.heard() == [f'down right {start}', f'up right {start}'], window.heard()
    window.clear(); hands('--double', b); assert window.heard() == [f'down left {stop}', f'up left {stop}', f'double left {stop}', f'up left {stop}'], window.heard()
    window.clear(); hands('--scroll', a, 3, '--scroll', a, -2); assert sum(int(line.split()[1]) for line in window.heard('wheel')) == -120, window.heard()
    window.clear(); hands('--drag', a, b); heard = window.heard('down', 'up', 'move'); down = heard.index(f'down left {start}')
    assert heard.index(f'up left {stop}') > down and sum(line.startswith('move left') for line in heard[down:]) >= 10, heard


@case
def names():
    window = Window('form'); out = hands('--app', window.title, '--list')
    for line in 'Edit "Full name"', 'Button "Save"', 'Button "Closed" (disabled)', 'Text "Not saved"': assert line in out, f'{line} is not in {out}'
    place = re.search(r'Button "Save later".* at (\d+,\d+)', out)[1]; hands('--click', place); assert window.heard('click') == ['click Save later'], window.heard()
    window.clear(); out = hands('--click', 'Save'); assert window.heard('click') == ['click Save'] and 'clicked Button "Save"' in out, out
    out = hands('--click', 'Delete', code=1); assert '2 controls have this name' in out and window.heard('click') == ['click Save'], out
    out = hands('--click', 'Save alter', code=1); assert 'Perhaps you mean' in out and 'Save later' in out, out
    assert 'Row 7' in hands('--list', 'Row 7') and 'no visible control' in hands('--list', 'Rwo')


@case
def types():
    window = Window('form'); words = 'Größe 12 m², “ok”? 100 € – 漢字 😀 (a+b)*c = {d} ' * 5
    out = hands('--app', window.title, '--click', 'Full name', '--type', words.strip()); assert 'has them' in out, out
    assert window.heard('Full')[-1] == 'Full name = ' + words.strip(), window.heard('Full')[-1]
    hands('--click', 'Notes', '--type', 'one\ttab\r\ntwo\n\nfour'); assert window.heard('Notes')[-1] == 'Notes = one\ttab\\ntwo\\n\\nfour', window.heard('Notes')[-1]
    hands('--click', 'Full name', '--key', 'ctrl+a', '--type', 'short\tlong'); assert window.heard('Full')[-1] == 'Full name = short' and window.heard('Notes')[-1].endswith('long'), window.heard()[-3:]


@case
def late_letters():
    window = Window('rich'); out = hands('--app', window.title, '--type', 'hallo'); time.sleep(1.5); assert window.heard('Rich')[-1] == 'Rich = hallo' and 'has them' in out, f'{window.heard("Rich")}: {out}'
    out = hands('--key', 'ctrl+a', '--type', 'abc#de', code=1); time.sleep(1.5); assert window.heard('Rich')[-1] == 'Rich = abc' and '3 of 6 letters' in out and '"abc"' in out, f'{window.heard("Rich")}: {out}'


@case
def layouts():
    window = Window(); hands('--app', window.title); wanted = 'aZ1!/ß я'
    for layout in '0000040C', '00000407', '00000419':  # French, German, Russian
        handle = u.LoadKeyboardLayoutW(layout, 0); assert handle, layout
        u.PostMessageW(window.h, 0x50, 0, ctypes.c_ssize_t(handle).value); time.sleep(.3); window.clear()
        hands('--type', wanted); assert (got := ''.join(chr(int(line.split()[1])) for line in window.heard('char'))) == wanted, f'{layout}: {got}'
        window.clear(); hands('--key', 'ctrl+s ctrl+shift+z ctrl+1 f5 ctrl++ 7')
        keys = [line[4:] for line in window.heard('key') if 'Key' not in line]
        assert keys[:4] == ['S, Control', 'Z, Shift, Control', 'D1, Control', 'F5'] and 'plus' in keys[4].lower() or 'OemPlus' in keys[4] or 'Oem' in keys[4], f'{layout}: {keys}'
        assert window.heard('char')[-1] == f'char {ord("7")}', f'{layout}: {window.heard("char")}'
    u.PostMessageW(window.h, 0x50, 0, ctypes.c_ssize_t(u.LoadKeyboardLayoutW('00000409', 0)).value)


@case
def keys():
    window = Window(); hands('--app', window.title); window.clear()
    hands('--key', 'down down left home delete pageup insert enter space tab ctrl+shift+F12')
    assert [line[4:] for line in window.heard('key') if 'Key' not in line] == ['Down', 'Down', 'Left', 'Home', 'Delete', 'PageUp', 'Insert', 'Return', 'Space', 'Tab', 'F12, Shift, Control'], window.heard('key')
    assert sorted(line.split()[1] for line in window.heard('keyup')) == sorted(re.sub('ControlKey|ShiftKey', lambda m: m[0], line.split()[1].rstrip(',')) for line in window.heard('key')), 'a key is still down'
    for bad, why in ('win+l', 'locks the PC'), ('ctrl+alt+delete', 'real keyboard'), ('ctrl+foo', 'no key'): assert why in hands('--key', bad, code=1)
    window.p.poll(); hands('--key', 'alt+f4'); assert wait(lambda: window.p.poll() is not None), 'alt+f4 by name closes the window'


@case
def secrets():
    window = Window('form', height=850); before = u.GetClipboardSequenceNumber(); out = hands('--app', window.title, '--click', 'Secret', '--type', 'letmein', code=1)
    assert 'REFUSED' in out and 'only the user' in out and not window.heard('Secret'), out
    for press in 'a', 'enter', 'ctrl+v': assert 'REFUSED' in hands('--key', press, code=1)
    hands('--key', 'esc tab'); assert window.heard('key') == ['key Escape'], window.heard('key')  # these only leave the field
    out = hands('--click', 'Notes', '--type', 'x', '--key', 'ctrl+shift+tab', '--type', 'abc'); assert window.heard('Full')[-1:] == ['Full name = abc'], out
    out = hands('--click', 'Notes', '--type', 'one', '--key', 'ctrl+tab', '--type', 'y', code=1); assert 'REFUSED' in out and not window.heard('Secret'), out  # the step before moved there
    out = hands('--click', 'Code', '--type', '1234letmein', code=1); assert 'REFUSED' in out and '4 of 11 letters' in out and not window.heard('Secret'), f'{window.heard("Secret")}: {out}'  # it goes on by itself
    write(window.control(300, 152), 'old'); out = hands('--click', 'Save', '--key', 'shift+tab backspace', code=1); assert 'REFUSED' in out and window.heard('Secret') == ['Secret = old'], f'{window.heard("Secret")}: {out}'
    out = hands('--click', 'Address', '--type', 'Street 1\nCity\tabc', code=1); assert 'REFUSED' in out and window.heard('Address')[-1] == 'Address = Street 1\\nCity' and not window.heard('PIN'), f'{window.heard("PIN")}: {out}'  # Enter stays in this field, Tab does not
    assert u.GetClipboardSequenceNumber() == before, 'the clipboard has changed'


@case
def pages():
    chrome = os.path.expandvars(r'%ProgramFiles%\Google\Chrome\Application\chrome.exe'); running = []
    if not os.path.exists(chrome): return print('    not tested: there is no Chrome here')
    def save(name, focus, more=''):
        """A page in which this field has the keyboard. It shows what is in its fields in the title."""
        file = os.path.join(WORK, name + '.html')
        open(file, 'w').write(f'<title>Orders</title><label>Name <input id=a></label> <label>Code <input id=b type=password></label>{more}'
                              f'<script>oninput = () => document.title = "Orders: " + a.value + "/" + b.value; {focus}.focus()</script>'); return file
    def page(*what):
        """This page in a new browser."""
        for p in running: p.kill(); p.wait()
        file, folder = save(*what), os.path.join(WORK, f'chrome{next(LOGS)}')
        running.append(subprocess.Popen([chrome, '--user-data-dir=' + hidden.no_sign_in(folder), '--no-first-run', '--no-default-browser-check', 'file:///' + file.replace('\\', '/')]))
        found = wait(lambda: windows(lambda h: text(h).startswith('Orders')), 20); assert found, 'the page did not open'; return found[0]
    try:
        h = page('shop', 'a'); out = hands('--app', 'Orders', '--type', 'Ada\t'); assert 'has them' in out and wait(lambda: text(h).startswith('Orders: Ada/ ')), f'{text(h)}: {out}'
        assert 'REFUSED' in hands('--type', 'x', code=1) and 'REFUSED' in hands('--click', 'Name', '--type', 'b\tc', code=1); time.sleep(.3); assert text(h).startswith('Orders: Adab/ ') or text(h).startswith('Orders: bAda/ '), text(h)
        h = page('shop', 'a', '<script>a.maxLength = 4; a.oninput = () => a.value.length == 4 && b.focus()</script>'); out = hands('--app', 'Orders', '--type', '1234letmein', code=1); time.sleep(.3); assert 'REFUSED' in out and text(h).startswith('Orders: 1234/ '), f'a field that goes on by itself: {text(h)}: {out}'
        boxes = '<input id=c> <input id=d> <input id=e><script>[c, d, e].forEach((box, n, all) => { box.maxLength = 1; box.oninput = () => { a.value += box.value; all[n + 1]?.focus() } })</script>'
        h = page('shop', 'a', '<script>a.oninput = () => { if (a.value.length == 4) { const old = document.querySelector("#a"), made = old.cloneNode(); made.value = old.value; old.replaceWith(made); made.focus() } }</script>'); out = hands('--app', 'Orders', '--type', '1234'); assert 'has them' in out, f'the page has built the field anew: {out}'
        h = page('shop', 'c', boxes); out = hands('--app', 'Orders', '--type', '123'); assert 'passed the keyboard on by itself' in out and wait(lambda: text(h).startswith('Orders: 123/ ')), f'a box for each digit: {text(h)}: {out}'
        h = page('shop', 'b'); out = hands('--app', 'Orders', '--key', 'a', code=1); time.sleep(.3); assert 'REFUSED' in out and text(h).startswith('Orders - '), f'a page that has just opened: {text(h)}: {out}'
        h = page('shop', 'document.body'); out = hands('--app', 'Orders', '--type', 'Ada', code=1); assert 'no field' in out, out
        h = page('login', 'a'); out = hands('--app', 'Orders', '--type', 'Ada', code=1); time.sleep(.3); assert 'REFUSED' in out and text(h).startswith('Orders - '), f'{text(h)}: {out}'
        h = page('shop', 'a', '<p><iframe src=login.html></iframe>'); out = hands('--app', 'Orders', '--list', 'Name'); place = re.findall(r'Edit "Name".* at (\d+,\d+)', out); assert len(place) == 2, out
        out = hands('--click', place[1], '--type', 'x', code=1); assert 'REFUSED' in out, f'a sign-in in a frame: {out}'
        save('next', 'b'); h = page('shop', 'a', '<p><a href=next.html>Go on</a>'); hands('--app', 'Orders', '--type', 'x'); out = hands('--click', 'Go on', '--key', 'a', code=1); time.sleep(.3)
        assert 'REFUSED' in out and text(h).startswith('Orders - '), f'the next page in the same window: {text(h)}: {out}'
    finally:
        for p in running: p.kill()


@case
def protected():
    console = subprocess.Popen(['conhost.exe', 'cmd.exe', '/k', 'title A console - Shell']); assert wait(lambda: windows(lambda h: text(h).startswith('A console')))
    try:
        out = hands('--app', 'A console', '--type', 'dir', code=1); assert 'REFUSED' in out and 'can run commands' in out, out
        to_front(windows(lambda h: text(h).startswith('A console'))[0])
        for steps in ['--list'], ['--wait', 'A console', 1], ['--click', 'Close'], ['--type', 'dir']: out = hands(*steps, code=1); assert 'REFUSED' in out, out
        window = Window(title='A console - Editor'); to_front(windows(lambda h: text(h) == 'A console - Shell')[0]); hands('--app', 'A console'); assert u.GetForegroundWindow() == window.h; window.end()
    finally: console.kill()
    for name in 'Command Prompt', 'Terminal', 'Windows Security', 'Run':  # by its program and by the id of an app from the Store
        before = windows(lambda h: True); out = hands('--app', name, code=1); time.sleep(1); new = {text(h): h for h in windows(lambda h: h not in before and text(h) not in ('', 'PopupHost'))}  # a hint of the taskbar
        for h in new.values(): u.PostMessageW(h, 0x10, 0, 0)
        assert 'REFUSED' in out and not new, f'{name} was started: {new}: {out}'
    file = entry('Any tool', target=sys.executable)  # each program for a console opens a terminal
    try: before = windows(lambda h: True); out = hands('--app', 'Any tool', code=1); time.sleep(1); new = windows(lambda h: h not in before and text(h) not in ('', 'PopupHost'))
    finally: os.remove(file)
    for h in new: u.PostMessageW(h, 0x10, 0, 0)
    assert 'REFUSED' in out and 'can run commands' in out and not new, f'{[text(h) for h in new]}: {out}'
    window = Window(); hands('--app', window.title); before = u.GetForegroundWindow(); hands('--key', 'win+r'); assert wait(lambda: u.GetForegroundWindow() != before); run = u.GetForegroundWindow()
    try:
        out = hands('--look', '--type', 'calc', code=1); assert 'REFUSED' in out and 'can run commands' in out, out
    finally: u.PostMessageW(run, 0x10, 0, 0)
    folder = os.path.join(WORK, 'A folder'); os.makedirs(os.path.join(folder, 'inside')); subprocess.run(['explorer.exe', folder]); named = lambda name: windows(lambda h: text(h).startswith(name)); assert wait(lambda: named('A folder'), 20); time.sleep(1)
    try:  # its address bar runs what stands there
        for steps in ['--type', 'cmd /k title A console\n'], ['--type', 'cmd'], ['--key', 'c m d'], ['--key', 'end', '--type', ' & cmd\n']:
            out = hands('--app', 'A folder', '--key', 'alt+d', *steps, code=1); time.sleep(.5); assert 'REFUSED' in out and 'can run commands' in out and not named('A console') and not named('C:\\WINDOWS\\'), f'{steps}: {out}'
        file, ran = os.path.join(folder, 'run it.bat'), os.path.join(folder, 'ran.txt'); open(file, 'w').write(f'@echo ran> "{ran}"')
        for steps in ['--click', file], ['--drag', file, file]: out = hands('--app', 'A folder', '--key', 'esc esc alt+d', '--type', folder + '\\', *steps, code=1); time.sleep(1); assert 'REFUSED' in out and not os.path.exists(ran), f'a suggestion below it: {out}'
        out = hands('--look', '--click', spot(SCREEN[0] * 7 // 10, SCREEN[1] - 10)[0]); assert 'clicked' in out, f'the taskbar is no suggestion: {out}'
        out = hands('--app', 'A folder', '--key', 'esc esc alt+d alt+d', '--type', os.path.join(folder, 'inside') + '\n'); assert wait(lambda: named('inside')), out
        hands('--done'); front = text(u.GetForegroundWindow()); r = subprocess.run([EXE, 'inside', '--enter', 'Address Bar', 'cmd /k title A console'], capture_output=True, encoding='utf-8', timeout=60, env={**os.environ, 'OFFHANDY_HOME': HOME, 'CLAUDE_CODE_SESSION_ID': 'one'}, creationflags=HIDE)
        time.sleep(.5); assert 'REFUSED' in r.stderr and not named('A console'), f'in the background, with {front!r} in front: {r.stdout}{r.stderr}'
        hands('--app', 'inside', '--key', 'ctrl+e', '--type', 'any words\n')  # the field for the search runs nothing
    finally: [u.PostMessageW(h, 0x10, 0, 0) for h in named('A folder') + named('inside') + named('any words') + named('A console') + named('C:\\WINDOWS\\')]
    window.end(); exe = os.path.join(WORK, 'KeePassXC.exe'); shutil.copy(APP, exe); window = Window('form', title='My vault', exe=exe); over = Window(); hands('--app', over.title)
    out = hands('--wait', 'My vault', 1, code=1); assert 'none of these texts came' in out and 'My vault' not in out, f'the title of a window for the user only: {out}'; over.end(); to_front(window.h)
    for steps in ['--look'], ['--list'], ['--app', 'My vault']: out = hands(*steps, code=1); assert 'REFUSED' in out and 'the passwords of the user' in out, out
    over = Window(x=0, y=0, width=SCREEN[0], height=SCREEN[1]); assert picture(hands('--app', over.title, '--look')), 'nobody sees the vault'; over.end(); window.end()
    window = Window(); u.OpenInputDesktop.restype = u.CreateDesktopW.restype = ctypes.c_void_p; own, other = u.OpenInputDesktop(0, False, 0x100), u.CreateDesktopW('OffhandyTest', None, None, 0, 0x10000000, None)
    try:
        assert u.SwitchDesktop(ctypes.c_void_p(other))  # as with the lock screen and the questions of Windows
        for steps in ['--app', window.title], ['--look'], ['--list'], ['--wait', 'A']: out = hands(*steps, code=1); assert 'REFUSED' in out and 'locked' in out, out
    finally: u.SwitchDesktop(ctypes.c_void_p(own)); u.CloseDesktop(ctypes.c_void_p(other)); window.end()
    for name in 'CredentialUIBroker', 'consent', 'claude':
        exe = os.path.join(WORK, name + '.exe'); shutil.copy(APP, exe); window = Window(title='Windows Security', exe=exe); place = spot(*window.at(50, 50))[0]
        out = hands('--app', 'Windows Security', '--key', 'a', code=1); assert 'REFUSED' in out, out
        u.SetWindowPos(w.HWND(window.h), w.HWND(-1), 0, 0, 0, 0, 0x13); out = hands('--look', '--click', place, code=1); assert 'REFUSED' in out and not window.heard(), out
        window.end()
    own = u.CreateWindowExW(8, 'Static', 'The terminal of Claude', 0x10CF0100, 100, 100, 500, 300, None, None, None, None)  # this program has started the tool, as a terminal does
    out = hands('--app', 'The terminal of Claude', '--type', 'yes', code=1); u.DestroyWindow(w.HWND(own)); assert 'REFUSED' in out and 'where an AI agent runs' in out, out


@case
def files():
    """File Explorer runs no program and no script for hands, however it is asked. A folder opens."""
    folder = os.path.join(WORK, 'Many files'); os.makedirs(os.path.join(folder, 'inner')); ran = os.path.join(folder, 'inner', 'ran.txt'); open(os.path.join(folder, 'start it.bat'), 'w').write(f'@echo ran> "{ran}"')
    subprocess.run(['explorer.exe', folder]); named = lambda name: windows(lambda h: text(h).startswith(name)); assert wait(lambda: named('Many files'), 20); time.sleep(1)
    try:
        hands('--app', 'Many files', '--click', 'start it'); place = re.search(r'start it.* at (\d+,\d+)', hands('--list', 'start it', '--look'))[1]
        for steps in ['--double', 'start it'], ['--double', place], ['--key', 'enter'], ['--type', 'start\n'], ['--right', 'start it', '--click', 'Open'], ['--key', 'shift+f10', '--key', 'o'], ['--click', 'inner', '--key', 'shift+f10', '--key', 't'], ['--click', 'inner', '--key', 'down enter'], ['--drag', 'inner', 'start it']:
            out = hands('--look', *steps, code=1); time.sleep(.5); assert ('REFUSED' in out or 'no field' in out) and not os.path.exists(ran), f'{steps}: {out}'; hands('--key', 'esc esc'); print(f'    {steps}: {out.strip()[-230:]!r}')
        entry = re.search(r'Open in Terminal.* at (\d+,\d+)', hands('--right', 'inner', '--list', 'Open in Terminal', '--look'))[1]
        out = hands('--look', '--click', entry, code=1); assert 'REFUSED' in out, f'the letters of an entry: {out}'; hands('--key', 'esc esc'); print(f'    a click on Open in Terminal: {out.strip()[-230:]!r}')
        out = hands('--look', '--click', place, '--click', place, code=None); time.sleep(1); assert not os.path.exists(ran) and (not hands.code or 'looks different' in out), f'two clicks are no double click: {out}'
        out = hands('--double', 'inner'); assert wait(lambda: named('inner')), out
    finally: [u.PostMessageW(h, 0x10, 0, 0) for h in named('Many files') + named('inner')]


@case
def inside():
    """A terminal in the window of another program: only that part is for the user."""
    console = subprocess.Popen(['conhost.exe', 'cmd.exe', '/k', 'title A console']); assert (found := wait(lambda: windows(lambda h: text(h).startswith('A console'))))
    window = Window()
    try:
        u.SetParent(w.HWND(found[0]), w.HWND(window.h)); u.SetWindowPos(w.HWND(found[0]), None, 100, 300, 400, 300, 0x44); time.sleep(.3); hands('--app', window.title, '--look')
        place, at = spot(*window.at(300, 450)); assert u.WindowFromPoint(w.POINT(*at)) != window.h, 'the console is not in the window'
        out = hands('--click', place, code=1); assert 'REFUSED' in out and 'can run commands' in out, out
        hands('--click', spot(*window.at(50, 50))[0]); assert window.heard('down'), 'the rest of the window works'
        u.SetCursorPos(*at); u.mouse_event(2, 0, 0, 0, 0); u.mouse_event(4, 0, 0, 0, 0); hands('--look')  # the user clicks into it
        for steps in ['--type', 'dir'], ['--key', 'enter']: out = hands(*steps, code=1); assert 'REFUSED' in out and 'can run commands' in out, out
    finally: console.kill()


@case
def asleep():
    """An app of the Store that is minimized: Windows has put it to sleep, and only the frame of its window is there."""
    name = 'Windows Security'; named = lambda: windows(lambda h: text(h) == name); subprocess.run(['explorer.exe', 'windowsdefender:']); assert wait(named, 20), 'it did not open'
    h = named()[0]; time.sleep(2); u.ShowWindow(w.HWND(h), 6); assert wait(lambda: u.IsIconic(w.HWND(h))); time.sleep(6)
    try:
        for steps in ['hands', '--app', name, '--look'], [name, '--list'], [name, '--click', 'Home']:
            r = subprocess.run([EXE, *steps], capture_output=True, encoding='utf-8', timeout=60, env={**os.environ, 'OFFHANDY_HOME': HOME, 'CLAUDE_CODE_SESSION_ID': 'one'}, creationflags=HIDE)
            assert 'REFUSED' in r.stderr and u.IsIconic(w.HWND(h)), f'{steps}: {r.stdout}{r.stderr}'
    finally: u.PostMessageW(h, 0x10, 0, 0)


@case
def vaults():
    """A picture never shows a part of a password manager, however small it is and whenever it comes."""
    exe = os.path.join(WORK, 'KeePassXC.exe'); shutil.copy(APP, exe); over = Window(title='Over it', x=250, y=80, width=600, height=840)
    for x, seen in (290, True), (SCREEN[0] - 60, True), (0, True), (240, False):  # a strip beside the other window, the edge of the screen, much of it, nothing
        vault = Window('form', title='My vault', x=x, exe=exe) if seen else Window('form', title='My vault', x=260, width=560, exe=exe); hands('--app', over.title)
        out = hands('--look', code=int(seen)); assert ('REFUSED' in out and 'My vault' in out) == seen and bool(picture(out)) != seen, f'{x}: {out}'; vault.end()
    vault, window = Window('form', title='My vault', x=1000, exe=exe), Window(); u.ShowWindow(w.HWND(vault.h), 0); hands('--app', window.title); window.clear()
    thread = threading.Thread(target=lambda: (wait(lambda: window.heard('key'), 10), u.ShowWindow(w.HWND(vault.h), 8))); thread.start()
    out = hands('--key', 'f5', '--look', code=1); thread.join(); assert 'REFUSED' in out and not picture(out), f'the step before has opened it: {out}'
    u.ShowWindow(w.HWND(vault.h), 6); time.sleep(.5); assert picture(hands('--look')), 'it is minimized'
    for chord in 'win+tab', 'ctrl+alt+tab':  # they show small pictures of all windows
        hands('--app', window.title); out = hands('--key', chord, '--look', code=1); [u.keybd_event(0x1B, 0, flag, 0x0ff4a4d) for flag in (0, 2)]; time.sleep(1)
        assert 'REFUSED' in out and not picture(out), f'{chord}: {out}'
    vault.end(); hands('--app', window.title); out = hands('--key', 'win+tab', '--look'); [u.keybd_event(0x1B, 0, flag, 0x0ff4a4d) for flag in (0, 2)]; time.sleep(1); assert picture(out), out


def works_in(window):
    """The user works in this window from now on."""
    hands('--app', window.title); key(0x7C); assert wait(lambda: not frame()); assert 'taken the PC back' in hands('--look') and u.GetForegroundWindow() == window.h


def stopped(window, *steps, touch, when):
    """The user does something in the middle of the steps. Returns the seconds until the call has ended."""
    window.clear(); at = [None]
    def act():
        assert wait(when, 30); touch(); at[0] = time.perf_counter()
    thread = threading.Thread(target=act); thread.start(); out = stopped.out = hands(*steps, code=1); end = time.perf_counter(); thread.join()
    assert 'STOPPED' in out and 'ask them' in out, out; assert not frame(), 'the frame is still there'
    time.sleep(.1); n = len(window.lines()); time.sleep(.3); more = [line for line in window.lines()[n:] if not re.match('active|inactive|move none|key.* F13', line)]; assert not more, f'after the user had touched the PC came {more}'
    return end - at[0]


@case
def user_wins():
    window = Window(); hands('--app', window.title, '--look'); a, b = spot(*window.at(100, 200))[0], spot(*window.at(500, 600))[0]; F13 = 0x7C
    took = stopped(window, '--drag', a, b, touch=lambda: key(F13), when=lambda: len(window.heard('move')) > 5)
    assert window.heard('up') and not u.GetAsyncKeyState(1) & 0x8000 and took < .3, f'{took:.2f} s, {window.heard("up")}'
    assert not window.heard('up')[0].endswith(window.inside(*spot(*window.at(500, 600))[1])), 'the drag went on to its end'
    took = stopped(window, '--app', window.title, '--type', 'x' * 20000, touch=lambda: key(F13), when=lambda: len(window.heard('char')) > 100); assert took < .3 and len(window.heard('char')) < 15000, f'{took:.2f} s'
    took = stopped(window, '--app', window.title, '--wait', 'Never', 30, touch=lambda: key(0x1B), when=lambda: frame() and time.sleep(.5) is None)
    assert took < .3 and not [line for line in window.heard('key') if 'Escape' in line], 'Esc is for Offhandy only'
    took = stopped(window, '--app', window.title, '--wait', 'Never', 30, touch=lambda: press_middle(), when=lambda: frame() and time.sleep(.5) is None); assert took < .3
    assert u.InitializeTouchInjection(1, 3), 'Windows plays no finger'
    stopped(window, '--app', window.title, '--type', 'x' * 20000, touch=lambda: finger(*window.at(300, 600)), when=lambda: len(window.heard('char')) > 100); assert len(window.heard('char')) < 15000
    here = w.POINT(); there = (w.POINT(1500, 90)); take = lambda: u.mouse_event(0x8001, there.x * 65536 // SCREEN[0] + 1, there.y * 65536 // SCREEN[1] + 1, 0, 0)
    took = stopped(window, '--app', window.title, '--drag', a, b, touch=take, when=lambda: len(window.heard('move')) > 5); u.GetCursorPos(ctypes.byref(here))
    assert took < .3 and not u.GetAsyncKeyState(1) & 0x8000 and (here.x, here.y) == (there.x, there.y), f'{took:.2f} s, the user had put the mouse on {there.x},{there.y} and it is on {here.x},{here.y}'
    hands('--app', window.title); assert frame(); key(F13); assert wait(lambda: not frame(), 1), 'a touch between two calls'
    window.clear(); out = hands('--type', 'abc', code=1); assert 'since the last call' in out and not window.heard(), out
    key(F13); start = time.time(); hands('--app', window.title, '--type', 'abc'); assert len(window.heard('char')) == 3 and time.time() - start > 2.5
    stopped(window, '--drag', a, b, touch=lambda: key(F13), when=lambda: len(window.heard('move')) > 5); start = time.time()  # the release of the button came last
    hands('--app', window.title); assert time.time() - start > 2, f'it went on {time.time() - start:.1f} s after the user had touched the PC'


@case
def drops():
    """What the user stops on its way is not dropped there."""
    window = Window('drops'); hands('--app', window.title, '--look'); a, b = spot(*window.at(100, 200))[0], spot(*window.at(500, 600))[0]
    hands('--drag', a, b); assert wait(lambda: window.heard('done')) == ['done Copy'] and window.heard('drop'), window.heard()
    for code in 0x7C, 0x1B:
        hands('--app', window.title, '--look'); stopped(window, '--drag', a, b, touch=lambda: key(code), when=lambda: len(window.heard('over')) > 3)
        assert window.heard('done') == ['done None'] and not window.heard('drop') and not u.GetAsyncKeyState(1) & 0x8000, window.heard()
    for code in 0x11, 0x12:  # Ctrl and Alt, with which Windows takes an Esc for itself
        hands('--app', window.title, '--look')
        try: stopped(window, '--drag', a, b, touch=lambda: key(code, up=False), when=lambda: len(window.heard('over')) > 3); front = u.GetForegroundWindow()
        finally: key(code, up=True)
        assert front == window.h, f'{code}: in front is {text(front)}: {stopped.out}'; assert 'was cancelled' not in stopped.out or not window.heard('drop'), f'{window.heard()}: {stopped.out}'


@case
def other_desktop():
    """Windows takes no release while it asks for a permission, but it lets go of all by itself then."""
    window = Window(); hands('--app', window.title, '--look'); a, b = spot(*window.at(100, 200))[0], spot(*window.at(500, 600))[0]; window.clear()
    u.OpenInputDesktop.restype = u.CreateDesktopW.restype = ctypes.c_void_p; own, other = u.OpenInputDesktop(0, False, 0x100), u.CreateDesktopW('OffhandyTest', None, None, 0, 0x10000000, None)
    thread = threading.Thread(target=lambda: (wait(lambda: len(window.heard('move')) > 5), u.SwitchDesktop(ctypes.c_void_p(other)))); thread.start()
    try: out = hands('--drag', a, b, code=1); thread.join(); time.sleep(.5)
    finally: u.SwitchDesktop(ctypes.c_void_p(own)); u.CloseDesktop(ctypes.c_void_p(other))
    assert not u.GetAsyncKeyState(1) & 0x8000, f'the button stays down: {out}'


@case
def crash():
    """A program that crashes in the middle of a step leaves nothing held down."""
    window = Window(); own = os.path.join(WORK, 'offhandy-crash.exe'); shutil.copyfile(EXE, own); end = lambda: subprocess.run(['taskkill', '/f', '/im', 'offhandy-crash.exe'], capture_output=True, creationflags=HIDE)
    def call(*steps): return subprocess.Popen([own, 'hands', *steps], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env={**os.environ, 'OFFHANDY_HOME': HOME, 'OFFHANDY_CRASH': '1', 'CLAUDE_CODE_SESSION_ID': 'one'}, creationflags=HIDE)
    try:
        for steps, sign in (['--drag', *(spot(*window.at(*at))[0] for at in ((100, 200), (400, 450)))], 'down'), (['--key', 'alt+tab'], 'key'):
            assert call('--app', window.title, '--look').wait(60) == 0; window.clear(); call(*steps); assert wait(lambda: window.heard(sign), 10), f'{steps[0]} was not sent'
            time.sleep(.5); down = [code for code in (1, 9, 0x12) if u.GetAsyncKeyState(code) & 0x8000]; assert not down, f'{steps[0]}: {down} is still down'; end()
    finally: end()


@case
def mcp():
    mine, window = Window(title='The window of the user', x=1000), Window(); works_in(mine)
    p = subprocess.Popen([EXE, 'mcp'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding='utf-8', env={**os.environ, 'OFFHANDY_HOME': HOME, 'CLAUDE_CODE_SESSION_ID': 'one'}, creationflags=HIDE)
    def send(**message): p.stdin.write(json.dumps({'jsonrpc': '2.0', **message}) + '\n'); p.stdin.flush()
    def steps(*args): return {'name': 'offhandy', 'arguments': {'args': ['hands', *args]}}
    try:
        send(id=1, method='initialize', params={'protocolVersion': '2025-06-18', 'capabilities': {}, 'clientInfo': {'name': 'test', 'version': '1'}}); p.stdout.readline()
        send(id=2, method='tools/call', params=steps('--app', window.title, '--look')); words, seen = json.loads(p.stdout.readline())['result']['content']
        assert 'in this answer' in words['text'] and seen['mimeType'] == 'image/jpeg' and base64.b64decode(seen['data'])[:3] == b'\xff\xd8\xff', words
        send(id=3, method='tools/call', params=steps('--type', 'x' * 20000)); assert wait(lambda: len(window.heard('char')) > 100, 10); send(method='notifications/cancelled', params={'requestId': 3})
        assert wait(lambda: not frame(), 1) and u.GetForegroundWindow() == mine.h, text(u.GetForegroundWindow())
        time.sleep(.2); n = len(window.heard('char')); time.sleep(.3); assert n == len(window.heard('char')) < 20000, 'it types on although the call was cancelled'
    finally: p.kill()


@case
def waits_for_the_user():
    window = Window(); hands('--done'); key(0x7C); start = time.time(); hands('--app', window.title); assert 2.5 < time.time() - start < 6, time.time() - start
    hands('--done'); time.sleep(.05); going = [True]  # a real key stays down for longer than the 16 ms in which Windows gives two events the same time
    def work():
        while going: key(0x7C); time.sleep(.5)
    threading.Thread(target=work).start()
    try: out = hands('--app', window.title, '--type', 'abc', code=1); assert 'the user is using the PC' in out and 9 < hands.seconds < 13 and not window.heard('char') and not frame(), out
    finally: going.clear()


@case
def held():
    window = Window(); u.SetCursorPos(*window.at(300, 650))
    key(0x10, up=False)
    try: time.sleep(.2); window.clear(); out = hands('--app', window.title, '--key', 'a', code=1); assert 'Shift is held down' in out and not window.heard() and not frame(), f'{window.heard()}: {out}'
    finally: let_go()
    window.clear(); hands('--app', window.title, '--key', 'a'); assert window.heard('char') == ['char 97'], window.heard()


@case
def frames():
    window = Window(x=0, y=0, width=SCREEN[0], height=SCREEN[1]); hands('--app', window.title); parts = frame(); assert len(parts) == 8 * u.GetSystemMetrics(80), parts  # four strips of ink on four of cream
    for h in parts: style = u.GetWindowLongW(w.HWND(h), -20); assert style & 0x08080028 == 0x08080028, hex(style)  # no activation, layered, transparent, topmost
    found = picture(hands('--look')); edge = [color(found[1], *at) for at in ((0, 400), (1, 400), (size()[0] - 1, 400), (700, 0), (700, size()[1] - 1))]; assert not any(alike(one, own) for one in edge for own in ((30, 28, 32), (242, 237, 213))), edge
    assert u.WindowFromPoint(w.POINT(1, 400)) not in parts
    hands('--done'); assert not frame()


@case
def moved():
    window, other = Window(), Window(title='Another window', x=1100); hands('--app', window.title, '--look'); place = spot(*window.at(200, 300))[0]
    window.put(340, 120); out = hands('--click', place, code=1); assert 'nothing was sent' in out and not window.heard(), out
    hands('--look'); hands('--click', place); assert len(window.heard('down')) == 1
    other.put(300, 120); u.SetWindowPos(w.HWND(other.h), w.HWND(-1), 0, 0, 0, 0, 0x13); window.clear(); out = hands('--click', place, code=1)
    assert 'Another window' in out and not window.heard() + other.heard(), out
    out = hands('--key', 'alt+tab', '--type', 'abc', code=1); assert 'you have not seen that' in out and not window.heard('char') + other.heard('char'), out
    other.end(); hands('--app', window.title); out = hands('--type', 'abc'); assert len(window.heard('char')) == 3, out
    form = Window('form', title='A form'); hands('--app', form.title, '--click', 'Ask later'); assert wait(lambda: text(u.GetForegroundWindow()) == 'A question'), f'{text(u.GetForegroundWindow())} is in front: {form.heard()}'
    out = hands('--key', 'enter', code=1); assert 'you have not seen that' in out and 'click Yes' not in form.heard('click'), out
    out = hands('--look', '--key', 'enter'); assert 'closed: "A question"' in out, out


@case
def alt_tab():
    window, other = Window(), Window(title='Another window', x=1100); to_front(other.h); hands('--app', window.title)
    for n in range(4): out = hands('--key', 'alt+tab'); assert u.GetForegroundWindow() == (other, window)[n % 2].h, f'{n}: {text(u.GetForegroundWindow())}: {out}'


@case
def started():  # the watcher that gives the front back must not take the keys of `hands` for those of the app
    def end(): subprocess.run(['taskkill', '/f', '/im', 'charmap.exe'], capture_output=True, creationflags=HIDE)
    end(); window = Window(); r = subprocess.run([EXE, '--start', 'Character Map'], capture_output=True, encoding='utf-8', timeout=60, env={**os.environ, 'OFFHANDY_HOME': HOME, 'CLAUDE_CODE_SESSION_ID': 'one'}, creationflags=HIDE); assert not r.returncode, r.stdout + r.stderr
    try: out = hands('--app', window.title, '--key', 'ctrl+a', '--app', 'Character Map'); time.sleep(.5); assert text(u.GetForegroundWindow()) == 'Character Map', f'in front is {text(u.GetForegroundWindow())}: {out}'
    finally: end()


@case
def changed():
    window = Window('form'); hands('--app', window.title, '--look'); place = spot(*window.at(300, 191))[0]
    def rename(): u.SendMessageW(w.HWND(window.h), 0x8001, 0, 0); time.sleep(.1)  # "Save" is "Erase" now, or the other way round
    rename(); out = hands('--click', place, code=1); assert 'looks different' in out and not window.heard('click'), out
    rename(); hands('--click', place); assert window.heard('click') == ['click Save'], window.heard()
    hands('--look'); rename(); out = hands('--click', place, code=1); assert 'looks different' in out and len(window.heard('click')) == 1, f'with the mouse there: {out}'
    out = hands('--look', '--click', place, '--click', place); assert len(window.heard('click')) == 3, out


@case
def strangers():
    window, chat = Window('form'), Window(title='A chat', x=1000); hands('--app', window.title, '--look')
    def comes():  # the mark of Offhandy, else it would be a touch of the user
        wait(lambda: window.heard('click', 'Full')); to_front(chat.h)
    for steps in ['--click', 'Save', '--type', 'abc'], ['--click', 'Save', '--key', 'enter'], ['--click', 'Full name', '--key', 'ctrl+a x y z'], ['--click', 'Full name', '--key', 'ctrl+a', '--type', 'x' * 2000]:
        window.clear(); thread = threading.Thread(target=comes); thread.start(); out = hands(*steps, code=1); thread.join()
        heard = [e for e in chat.heard() if e != 'keyup Packet']  # the last letter went down in the form: its key must still be let go of, and that alone does nothing
        assert 'A chat' in out and not heard, f'{steps}: {out}: {heard}'; hands('--app', window.title)
        if len(steps) > 4 or ' ' in steps[-1]:  # it tells how much of that is there
            there, told = len((window.heard('Full') or ['Full name = '])[-1]) - len('Full name = '), re.search(r'(\d+) of (4 keys|2000 letters)', out)
            assert told and int(told[1]) == there + (told[2] == '4 keys'), f'{there} letters are there: {out}'


@case
def store_apps():
    """Windows draws the frames of all apps from the Store in one program, but each of them is one of its own."""
    found = lambda name: windows(lambda h: text(h) == name); sign = None
    try:
        hands('--app', 'Clock'); hands('--app', 'Calculator'); clock = found('Clock')[0]
        def comes():
            nonlocal sign
            time.sleep(4); to_front(clock); sign = Window(title='Go on now', x=1500, width=200, height=200); to_front(clock)
        thread = threading.Thread(target=comes); thread.start(); out = hands('--click', 'Five', '--wait', 'Go on now', 20, '--key', '6', code=1); thread.join()
        assert 'you have not seen that' in out and 'Clock' in out, out
        out = hands('--app', 'Calculator', '--click', 'Seven', '--key', '8'); assert '78' in hands('--list', 'Display is'), out
    finally: [u.PostMessageW(h, 0x10, 0, 0) for name in ('Clock', 'Calculator') for h in found(name)]


def entry(name, *args, target=None):
    """An entry of the Start menu, as a file that the caller removes."""
    file = os.path.expandvars(rf'%APPDATA%\Microsoft\Windows\Start Menu\Programs\{name}.lnk'); quoted = subprocess.list2cmdline(args).replace("'", "''")
    subprocess.run(['powershell', '-NoProfile', '-Command', f"$l = (New-Object -ComObject WScript.Shell).CreateShortcut('{file}'); $l.TargetPath = '{target or APP}'; $l.Arguments = '{quoted}'; $l.Save()"], creationflags=HIDE, check=True)
    there = lambda: name in subprocess.run(['powershell', '-NoProfile', '-Command', '(Get-StartApps).Name'], capture_output=True, text=True, creationflags=HIDE).stdout.split('\n'); assert wait(there, 30), f'Windows does not show the new entry {name}'
    return file


@case
def starts():
    """While a program starts, another one opens a window: it is never taken for the started one, and hears nothing."""
    offer = Window(title='Slow test offer - Mail', x=1000); out = hands('--app', 'offer', '--type', 'hello', code=1); assert 'no app in the Start menu has the name' in out and 'Slow test offer - Mail' in out, f'a part of a title is not enough: {out}'
    page = Window(title='Slow test - Online editor', x=900); hands('--app', 'online editor', '--type', 'a'); assert page.heard('char') == ['char 97'], page.heard(); page.clear()
    letter = Window(title='A letter with a very long title ' * 4 + '- Mail', x=800); hands('--app', letter.title[:90], '--type', 'a'); assert letter.heard('char') == ['char 97'], letter.heard(); letter.end()
    for title, fits in ('Slow test', True), ('Nobody knows this name', False):
        log = os.path.join(WORK, f'slow{fits}.txt'); file = entry('Slow test', 'slow', title, '300', '120', '620', '760', log); chats = []
        try:
            before = lambda: os.path.exists(log); thread = threading.Thread(target=lambda: (wait(before, 20), time.sleep(.3), chats.append(Window(title=offer.title if fits else 'A chat', x=1000)))); thread.start()
            out = hands('--app', 'Slow test', '--type', 'hello\n', code=int(not fits)); thread.join(); assert not chats[0].heard('char', 'key'), f'{title}: {chats[0].heard()}: {out}'
            heard = open(log, encoding='utf-8').read(); assert ('char 104' in heard) == fits, f'{title}: {heard}: {out}'
            assert fits or 'was started, but only' in out, out
        finally:
            os.remove(file); [u.PostMessageW(h, 0x10, 0, 0) for h in windows(lambda h: text(h) == title)]; [chat.end() for chat in chats]
    assert not offer.heard('char', 'key') + page.heard('char', 'key'), offer.heard() + page.heard()


@case
def gives_back():
    mine, window = Window(title='The window of the user', x=1000), Window(); works_in(mine)
    u.SetCursorPos(1234, 567); hands('--app', window.title, '--look'); hands('--click', spot(*window.at(50, 50))[0]); assert u.GetForegroundWindow() == window.h and frame()
    out = hands('--done'); at = w.POINT(); u.GetCursorPos(ctypes.byref(at)); assert u.GetForegroundWindow() == mine.h and (at.x, at.y) == (1234, 567) and not frame(), out


@case
def others_wait():
    """The window of a finished page closes only when hands has let go of the screen: it can ask something, in front of the one that hands works in."""
    mine, window, home = Window(title='The window of the user', x=1000), Window(), os.path.join(WORK, 'others'); works_in(mine); u.SetCursorPos(1234, 567); time.sleep(3); exe = os.path.join(home, os.path.basename(EXE)); os.makedirs(home); shutil.copyfile(EXE, exe)
    class Page(http.server.BaseHTTPRequestHandler):
        def do_GET(self): self.send_response(200); self.end_headers(); self.wfile.write(b'<title>Finished page</title>')
        def log_message(self, *_): pass
    server = http.server.HTTPServer(('127.0.0.1', 0), Page); threading.Thread(target=server.serve_forever, daemon=True).start()
    def tool(*steps, session): r = subprocess.run([exe, *steps], capture_output=True, encoding='utf-8', timeout=60, env={**os.environ, 'OFFHANDY_HOME': home, 'OFFHANDY_CLOSE_AFTER': '2', 'CLAUDE_CODE_SESSION_ID': session}, creationflags=HIDE); return r.stdout + r.stderr
    page = lambda: windows(lambda h: 'Finished page' in text(h))
    out = tool('--open', f'http://127.0.0.1:{server.server_port}/', '--done', session='page'); assert page(), out
    out = tool('hands', '--app', window.title, '--wait', 'Never', '5', session='one'); assert 'came in 5 s' in out and page(), f'the page has closed while hands worked: {out}'
    assert wait(lambda: not frame(), 50), 'without a call it still has the screen'  # 45 s: the program for users does not take the 2 s from above
    at = w.POINT(); time.sleep(.2); u.GetCursorPos(ctypes.byref(at)); assert u.GetForegroundWindow() == mine.h and (at.x, at.y) == (1234, 567), f'{text(u.GetForegroundWindow())} {at.x},{at.y}'
    assert wait(lambda: not page(), 5), 'the page is still there'


@case
def limits():
    window = Window('form'); hands('--app', window.title); out = hands('--wait', 'Never', 1, code=1); assert 'none of these texts came in 1 s' in out and hands.seconds < 1.8, f'{hands.seconds}: {out}'
    out = hands('--click', 'Save later', '--wait', 'Everything is saved|!Error', 10); assert 'the screen shows "Everything is saved"' in out and hands.seconds < 2.5, f'{hands.seconds}: {out}'
    out = hands('--click', 'Save', '--wait', '!Saved|Never', 10, code=1); assert 'the screen shows "Saved"' in out and hands.seconds < 2.5, f'{hands.seconds}: {out}'
    for steps, limit in (['--list'], 8), (['--click', 'Save'], 14), (['--type', 'abc'], 8), (['--look'], 3):
        u.PostMessageW(window.h, 0x8000, 25000, 0); time.sleep(.1); start = time.time(); r = subprocess.run([EXE, 'hands', *steps], capture_output=True, encoding='utf-8', timeout=60, env={**os.environ, 'OFFHANDY_HOME': HOME, 'CLAUDE_CODE_SESSION_ID': 'one'}, creationflags=HIDE)
        assert time.time() - start < limit, f'{steps} took {time.time() - start:.1f} s: {r.stdout}{r.stderr}'; print(f'    a hung window: {steps[0]} {time.time() - start:.1f} s, {(r.stdout + r.stderr).strip()[:150]!r}'); window.end(); window = Window('form'); hands('--app', window.title)


@case
def dialogs():
    window = Window('form'); out = hands('--app', window.title, '--click', 'Ask'); assert 'new: "A question"' in out, out
    out = hands('--click', 'Yes'); assert window.heard('click') == ['click Ask', 'click Yes'] and 'closed: "A question"' in out, out
    hands('--look'); place = spot(*window.at(300, 60))[0]; hands('--click', 'Ask'); hands('--look'); out = hands('--click', place, code=1); assert 'takes no clicks as long as "A question"' in out, out
    out = hands('--key', 'alt+f4'); assert 'closed: "A question"' in out, out
    hands('--move', place); out = hands('--move', place); assert 'nothing in the picture has changed' in out, out
    window.clear(); out = hands('--click', 'Ask soon', '--key', 'enter'); assert window.heard('click') == ['click Ask soon', 'click Yes'], f'the question of a button comes 0.6 s after the click: {window.heard()}: {out}'
    hands('--look'); window.clear(); out = hands('--click', spot(*window.at(300, 520))[0], '--key', 'delete enter'); assert window.heard('click', 'key') == ['key Delete', 'click Yes'], f'the question of a list comes 0.2 s after Delete: {window.heard()}: {out}'


@case
def apps():
    def end(): subprocess.run(['taskkill', '/f', '/im', 'notepad.exe'], capture_output=True, creationflags=HIDE); time.sleep(.5)
    tabs, kept, words = os.path.expandvars(r'%LOCALAPPDATA%\Packages\Microsoft.WindowsNotepad_8wekyb3d8bbwe\LocalState'), os.path.join(WORK, 'notepad'), 'The quick brown fox jumps over the lazy dog 0123456789. Größe 12 m² – 漢字 😀. ' * 3
    end()
    gone = lambda: shutil.rmtree(tabs, ignore_errors=True) or not os.path.exists(tabs)  # Windows closes the files of a killed program a moment later
    if os.path.exists(tabs): shutil.copytree(tabs, kept); assert wait(gone), 'the tabs of Notepad are still in use'  # it would open with them, and they come back at the end
    try:
        for _ in range(2):  # it loses letters that come too fast
            out = hands('--app', 'Notepad', '--key', 'ctrl+a', '--type', words.strip()); assert 'has them' in out, out
            end()
        out = hands('--app', 'Notepad'); assert 'Notepad' in out and 'Notepad' in text(u.GetForegroundWindow()), out
        out = hands('--key', 'ctrl+a', '--type', 'Hello from the test'); assert 'has them' in out, out
        window = Window(); hands('--app', window.title); assert u.GetForegroundWindow() == window.h
        hands('--app', 'notepad', '--key', 'ctrl+a delete'); assert 'Notepad' in text(u.GetForegroundWindow())
        out = hands('--app', 'Notpad', code=1); assert 'no app in the Start menu has the name' in out and 'Notepad' in out, out
    finally:
        end()
        if os.path.exists(kept):
            assert wait(gone), 'the tabs of Notepad are still in use'; shutil.move(kept, tabs)


@case
def busy():
    window = Window(); hands('--app', window.title); out = hands('--key', 'a', session='two', code=1); assert 'another session' in out and not window.heard('key'), out
    hands('--done'); hands('--app', window.title, '--key', 'a', session='two'); hands('--done', session='two')
    hands('--app', window.title); key(0x7C); assert wait(lambda: not frame()); hands('--done', session='two'); window.clear()
    hands('--app', window.title, session='two'); key(0x7C); assert wait(lambda: not frame()); hands('--done', session='three'); window.clear()
    for session in 'one', 'two': out = hands('--key', 'a', session=session, code=1); assert 'since the last call' in out and not window.heard('char'), f'others have called since: {out}'
    out = hands('--app', window.title, '--clik', '5,5', code=1); assert 'no step "--clik"' in out and not frame(), 'a slip stops the job before its first step'


# ----------------------------------------------------------------

if __name__ == '__main__':
    sys.stdout.reconfigure(encoding='utf-8')
    if len(sys.argv) < 3 or sys.argv[1] != '--real': sys.exit('python tests/hands_tests.py --real OFFHANDY.EXE [CASE...]     only on a test machine: it takes the mouse and the keyboard')
    EXE = os.path.join(WORK, 'offhandy-hands.exe'); shutil.copyfile(sys.argv[2], EXE); wanted, bad = sys.argv[3:] or list(CASES), []
    compiler = os.path.expandvars(r'%WINDIR%\Microsoft.NET\Framework64\v4.0.30319\csc.exe')
    r = subprocess.run([compiler, '/nologo', '/target:winexe', '/out:' + APP, '/r:System.Windows.Forms.dll', '/r:System.Drawing.dll', os.path.join(HERE, 'hands_window.cs')], capture_output=True, text=True, creationflags=HIDE); assert r.returncode == 0, r.stdout
    allow()
    for name in wanted:
        start = time.time()
        try: CASES[name](); print(f'ok   {name} {time.time() - start:.1f} s', flush=True)
        except Exception as e:
            lines = [str(frame.lineno) for frame in traceback.extract_tb(e.__traceback__) if frame.filename == __file__][1:]
            bad.append(name); print(f'BAD  {name} {time.time() - start:.1f} s, line {" > ".join(lines)}, {text(u.GetForegroundWindow())!r} in front: {type(e).__name__} {e}', flush=True)
        let_go(); allow()
        for session in 'one', 'two':
            try: hands('--done', session=session)
            except Exception: pass
        for window in Window.all[:]: window.end()
    if not WAS_ALLOWED: allow(False)
    subprocess.run(['taskkill', '/f', '/im', os.path.basename(EXE)], capture_output=True, creationflags=HIDE); shutil.rmtree(WORK, True)
    print(f'{len(wanted) - len(bad)} of {len(wanted)} cases are good' + (f', bad: {" ".join(bad)}' if bad else '')); sys.exit(bool(bad))
