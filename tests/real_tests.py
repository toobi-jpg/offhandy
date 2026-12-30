# python real_tests.py --real OFFHANDY.EXE [CASE...]     tests what only a desktop with a monitor shows: covered pages and the window in front
# Only for a test machine that nobody uses: for some minutes a window of a user is in front there and gets letters from the real keyboard, and browsers with
# test profiles open and close behind it.
import contextlib, ctypes, json, os, re, shutil, subprocess, sys, tempfile, threading, time
from ctypes import wintypes as w
os.environ.setdefault('OFFHANDY_TEST_FOLDER', os.path.join(tempfile.gettempdir(), 'offhandy-real-tests'))
import web_tests as R
from web_tests import HIDE, WORK, text, u

CASES = {}
def case(test): CASES[test.__name__] = test; return test


def ui(*steps, more=(), session='real'):
    """Runs the tool. Returns the exit code, the output and the seconds."""
    env = dict(os.environ, CLAUDE_CODE_SESSION_ID=session, OFFHANDY_CHROME_ARGS=json.dumps(list(more))); t = time.perf_counter()
    try: r = subprocess.run([R.exe(), *steps], capture_output=True, encoding='utf-8', errors='replace', env=env, timeout=90, creationflags=HIDE)
    except subprocess.TimeoutExpired as e: return 'timeout', (e.stdout or b'').decode('utf-8', 'replace'), 90
    return r.returncode, r.stdout + r.stderr, time.perf_counter() - t


class Person(R.User):
    """The user at the keyboard: a letter every 10 ms goes to the window in front, whichever that is. end() says what went wrong for them."""
    def __init__(self, maximized=False):
        super().__init__(); self.go, self.sent, self.fronts = True, [], []
        if maximized: u.ShowWindow(w.HWND(self.h), 3)
        u.mouse_event(0, 0, 0, 0, 0); u.SetForegroundWindow(w.HWND(self.h))  # Windows allows it to the program with the last input
        end = time.time() + 5
        while u.GetForegroundWindow() != self.h and time.time() < end: time.sleep(.02)
        assert u.GetForegroundWindow() == self.h, 'the window of the user did not come to the front'
        time.sleep(.3); self.got.clear(); self.mouse = self.pointer(); self.keys = threading.Thread(target=self.type, daemon=True); self.keys.start()
    def type(self):
        while self.go:
            code = 65 + len(self.sent) % 26; u.keybd_event(code, 0, 0, 0); u.keybd_event(code, 0, 2, 0); self.sent.append(code); front = u.GetForegroundWindow()
            if front != self.h and (not self.fronts or self.fronts[-1] != front): self.fronts.append(front)
            time.sleep(.01)
    @staticmethod
    def pointer(): p = w.POINT(); u.GetCursorPos(ctypes.byref(p)); return p.x, p.y
    def end(self):
        self.go = False; self.keys.join(); time.sleep(.5); got = [key for message, key in self.got if message == 'WM_KEYDOWN']; mouse = self.pointer()
        others = [m for m in self.got if m[0] not in ('WM_KEYDOWN', 'WM_MOUSEMOVE')]; u.PostMessageW(w.HWND(self.h), 0x10, 0, 0)  # Windows sends a move also when only the windows below the mouse change
        return [f'{len(self.sent)} letters were typed, {len(got)} arrived'] * (got != self.sent) + [f'in front came {[(text(u.GetClassNameW, h), text(u.GetWindowTextW, h)) for h in self.fronts]}'] * bool(self.fronts) + [f'the window of the user got {others[:9]}'] * bool(others) + [f'the mouse went from {self.mouse} to {mouse}'] * (mouse != self.mouse)


def told(case): return {e['k']: e['v'] for e in sorted((e for e in list(R.LOG) if e['c'] == case), key=lambda e: e['n'])}
def profile(name): return ['--user-data-dir=' + R.hidden.no_sign_in(os.path.join(WORK, 'real-' + name)), '--no-first-run', '--no-default-browser-check', '--disable-sync', '--lang=en-US']


@case
def covered():
    """On one screen Offhandy's own Chrome or a window of the user lies over the window of the job in Edge or Chrome: the page works all the same."""
    for name in 'edge', 'chrome':
        for over in 'its own Chrome', 'the user':
            person = Person(maximized=over == 'the user'); ui('--open', R.BASE + 'events.html'); R.LOG.clear()
            code, out, took = ui(name, '--open', R.BASE + 'hard.html?case=real', '--set', 'Full name', 'Ada', '--click', 'Send form', more=profile(name)); sent = told('real').get('sent') or {}
            yield code or sent.get('name') != 'Ada' or took > 12, f'{name} under {over}: exit {code} after {took:.1f} s, the page heard {sent}: {out[-400:]}'
            code, out, took = ui(name, '--open', R.BASE + 'more.html?case=next', '--set', 'Amount', '5', '--look', more=profile(name)); yield code or told('next').get('num') != '5' or took > 12, f'{name} under {over}, the next page: exit {code} after {took:.1f} s: {out[-400:]}'
            ui('--close', more=profile(name)); wrong = person.end(); yield wrong, f'{name} under {over}: {wrong}'; time.sleep(2)


def end(*programs): [subprocess.run(['taskkill', '/f', '/im', program + '.exe'], capture_output=True) for program in programs]; time.sleep(1)


@case
def starts():
    """--start opens apps from the Store and a classic one behind the window in which the user types, and they keep each letter."""
    for name, words, program in ('Calculator', 'Button "Seven"', 'CalculatorApp'), ('Character Map', 'ComboBox', 'charmap'), ('ms-settings:display', 'Night light', 'SystemSettings'):
        end(program); person = Person(); code, out, took = ui('--start', name, '--list'); yield code or words not in out or ' behind the windows of the user' not in out, f'{name}: exit {code} after {took:.1f} s: {out[-400:]}'
        code, out, _ = ui('--start', name, '--list'); wrong = person.end(); yield code or 'is open already' not in out or words not in out, f'{name} once more: exit {code}: {out[-400:]}'; yield wrong, f'{name}: {wrong}'; end(program)


def shown(name=''): return [h for h in R.all_windows() if u.IsWindowVisible(w.HWND(h)) and h != u.GetShellWindow() and name in text(u.GetWindowTextW, h)]


@case
def opens_and_closes():
    """--start takes the English name of an app from the Store, a classic one or one with more rights, opens it behind the window of the user, and --close closes it."""
    for name, title, program in [('Calculator', 'Calculator', 'CalculatorApp'), ('Settings', 'Settings', 'SystemSettings'), ('Clock', 'Clock', 'Time'), ('Media Player', 'Media Player', 'Microsoft.Media.Player'), ('Snipping Tool', 'Snipping Tool', 'SnippingTool'), ('Paint', 'Untitled - Paint', 'mspaint'),
                                 ('Character Map', 'Character Map', 'charmap'), ('System Information', 'System Information', 'msinfo32'), ('Control Panel', 'Control Panel', None), ('Task Manager', 'Task Manager', 'Taskmgr'), ('Registry Editor', 'Registry Editor', 'regedit')]:
        if program: end(program)
        person = Person(maximized=True); code, out, took = ui('--start', name); yield code or 'behind the windows of the user' not in out or not shown(title), f'{name}: exit {code} after {took:.1f} s: {out[-300:]}'
        code, out, _ = ui(title, '--close')
        if 'Download and install updates now?' in out: ui(title, '--click', 'Maybe later'); code, out, _ = ui(title, '--close')  # the Clock, when the Store has a new version
        time.sleep(1); yield code or f'closed "{title}"' not in out or shown(title), f'{name} --close: exit {code}, {len(shown(title))} windows are left: {out[-300:]}'; wrong = person.end(); yield wrong, f'{name}: {wrong}'
        for h in shown(title): u.PostMessageW(w.HWND(h), 0x112, 0xF060, 0)  # nothing ends a program with more rights from here, and in front it keeps the keys
    for name in 'Terminal', 'Command Prompt', 'Run', 'Windows Security':
        before = shown(); code, out, _ = ui('--start', name); time.sleep(1); new = [(text(u.GetClassNameW, h), text(u.GetWindowTextW, h)) for h in shown() if h not in before and not text(u.GetClassNameW, h).startswith('Offhandy')]; yield code != 1 or 'REFUSED' not in out or new, f'{name}: exit {code}, new windows {new}: {out[-300:]}'


@case
def files_and_front():
    """--start opens a folder, a text and a program by their paths behind the window in which the user types. --front waits for them, and then really has the front."""
    place = os.path.join(WORK, 'files åß日'); shutil.rmtree(place, ignore_errors=True); os.makedirs(place); file = os.path.join(place, 'my song.txt'); open(file, 'w').write('la la'); front = lambda: text(u.GetWindowTextW, u.GetForegroundWindow())
    with notepad() as person:
        end('charmap')
        for path, words in (place, 'my song'), (file, 'la la'), (os.path.expandvars(r'%SystemRoot%\System32\charmap.exe'), 'ComboBox'):
            code, out, took = ui('--start', path, '--list'); yield code or words not in out or 'does not name' in out or ' behind the windows of the user' not in out and 'in a window that its program had open before' not in out, f'{path}: exit {code} after {took:.1f} s: {out[-500:]}'
            count = len(shown()); code, out, _ = ui('--start', path, '--list'); yield code or 'is open already' not in out or words not in out or len(shown()) != count, f'{path} once more: exit {code}: {out[-400:]}'
        code, out, took = ui('my song.txt', '--front'); yield code != 1 or 'has used the keyboard or the mouse all the time' not in out, f'--front while the user types: exit {code} after {took:.1f} s: {out[-300:]}'
        wrong = person.end(); yield wrong, f'the user: {wrong}'
        for name in 'my song.txt', 'files åß日', 'Character Map':
            code, out, took = ui(name, '--front'); time.sleep(1); yield code or 'is in front of the user now' not in out or name not in front(), f'--front for {name}: exit {code} after {took:.1f} s, in front is "{front()}": {out[-300:]}'
        for h in shown('my song.txt'): u.ShowWindow(w.HWND(h), 6)
        time.sleep(1); code, out, _ = ui('my song.txt', '--front'); time.sleep(1); yield code or 'my song.txt' not in front(), f'--front for a minimized window: exit {code}, in front is "{front()}": {out[-300:]}'
        ui('--open', R.BASE + 'events.html'); code, out, _ = ui('page', '--front'); time.sleep(1); yield code or text(u.GetClassNameW, u.GetForegroundWindow()) != 'Chrome_WidgetWin_1', f'--front for a page: exit {code}, in front is "{front()}": {out[-300:]}'; ui('--close')
        end('charmap')
        for h in shown('files åß日'): u.PostMessageW(w.HWND(h), 0x10, 0, 0)


@case
def more_rights():
    """Windows hides the controls of a program with more rights. The list and a step say that, and not only that there is no such control."""
    person = Person(maximized=True); ui('--start', 'Task Manager')
    for steps in ['--list'], ['--click', 'Processes'], ['--right', 'Processes']: code, out, _ = ui('Task Manager', *steps); yield 'more rights' not in out, f'{steps}: exit {code}: {out[-300:]}'
    ui('Task Manager', '--close'); wrong = person.end(); yield wrong, f'the user: {wrong}'


@case
def right_on_a_text():
    """The number in Calculator has a menu with Copy and Paste. A right click on it ends no app, and the output never calls that a success."""
    end('CalculatorApp'); person = Person(maximized=True); ui('--start', 'Calculator'); code, out, _ = ui('Calculator', '--right', 'Display is 0'); time.sleep(2)
    yield not shown('Calculator'), f'Calculator has ended: exit {code}: {out[-300:]}'; yield not code and '"Copy"' not in out, f'exit {code}: {out[-300:]}'
    wrong = person.end(); yield wrong, f'the user: {wrong}'; end('CalculatorApp')


@contextlib.contextmanager
def notepad():
    """Notepad without the tabs of its last run, behind the window of the user."""
    def fresh(): end('Notepad'); shutil.rmtree(os.path.expandvars(r'%LOCALAPPDATA%\Packages\Microsoft.WindowsNotepad_8wekyb3d8bbwe\LocalState\TabState'), ignore_errors=True)
    fresh(); person = Person(maximized=True); code, out, _ = ui('--start', 'Notepad', '--set', 'Text editor', 'alpha beta'); assert not code, out[-300:]
    try: yield person
    finally: person.end(); fresh()


@case
def menus_in_notepad():
    """The editor and a tab have menus of their own. Closing a tab asks about its text, and the next run answers. A double click at a place takes a word."""
    with notepad() as person:
        code, out, _ = ui('Notepad', '--right', 'Text editor'); yield code or '"Select all"' not in out or 'is still open' in out, f'the editor: exit {code}: {out[-400:]}'
        code, out, _ = ui('Notepad', '--right', 'TabItem "alpha beta. Modified."'); yield code or '"Close tab"' not in out or 'is still open' in out, f'the tab: exit {code}: {out[-400:]}'
        code, out, _ = ui('Notepad', '--click', 'Close tab'); yield code or 'Button "Cancel"' not in out, f'its entry in the next run: exit {code}: {out[-400:]}'
        code, out, _ = ui('Notepad', '--click', 'Cancel', '--look'); yield code or not shown('alpha beta'), f'the answer: exit {code}: {out[-300:]}'
        code, out, _ = ui('Notepad', '--double', '60,95'); yield code or '5 of 10 characters' not in out and 'looks different there now' not in out, f'the double click: exit {code}: {out[-300:]}'
        wrong = person.end(); yield wrong, f'the user: {wrong}'


@case
def asks_at_close():
    """An app that asks about changes stays open, and the output has its question and its buttons. The next run answers, and only then it closes."""
    with notepad() as person:
        out = ui('Notepad', '--click', 'Settings', '--click', 'When Notepad starts', '--list')[1]
        new, keeps = sorted(re.findall('RadioButton "(.+?)"', out), key=lambda name: ' new ' not in name)  # each version has other names for them
        ui('Notepad', '--click', new, '--click', 'Back')
        for steps in ['--close'], ['--key', 'Text editor', 'alt+f4']:
            code, out, _ = ui('Notepad', *steps); yield code != 1 or 'it asks something' not in out or not all(f'Button "{b}"' in out for b in ('Save', "Don't save", 'Cancel')), f'Notepad {steps}: exit {code}: {out[-400:]}'
            code, out, _ = ui('Notepad', '--click', 'Cancel'); yield code or not shown('alpha beta'), f'Notepad, Cancel: exit {code}: {out[-300:]}'
        ui('Notepad', '--close'); code, out, _ = ui('Notepad', '--click', "Don't save"); time.sleep(1); yield code or shown('- Notepad'), f"Notepad, Don't save: exit {code}: {out[-300:]}"
        ui('--start', 'Notepad', '--click', 'Settings', '--click', 'When Notepad starts', '--click', keeps); end('mspaint')
        ui('--start', 'Paint', '--click', 'Resize and skew', '--click', 'Cancel'); ui('Paint', '--click', 'Rotate > Rotate right 90\u00ba'); code, out, _ = ui('Paint', '--close'); yield code != 1 or 'it asks something' not in out or 'Button "Save"' not in out or not shown('- Paint'), f'Paint: exit {code}: {out[-400:]}'
        code, out, _ = ui('Paint', '--click', 'Cancel'); yield code or not shown('- Paint'), f'Paint, Cancel: exit {code}: {out[-300:]}'
        ui('Paint', '--close'); code, out, _ = ui('Paint', '--click', 'Don\u2019t save'); time.sleep(1); yield code or shown('- Paint'), f'Paint, Don\u2019t save: exit {code}: {out[-300:]}'; end('mspaint')
        wrong = person.end(); yield wrong, f'the user: {wrong}'


@case
def straight_apostrophe():
    """Paint writes "Don\u2019t save" with a curly apostrophe. A name with the straight one of the keyboard means the same button."""
    end('mspaint'); person = Person(maximized=True); ui('--start', 'Paint', '--click', 'Rotate > Rotate right 90\u00ba'); ui('Paint', '--close'); code, out, _ = ui('Paint', '--click', "Don't save"); time.sleep(1)
    yield code or shown('- Paint'), f'exit {code}: {out[-300:]}'; wrong = person.end(); yield wrong, f'the user: {wrong}'; end('mspaint')


@case
def double_in_older_programs():
    """A double click at a place in the grid of Character Map takes that character, and one on a branch of a tree opens it."""
    end('charmap', 'msinfo32'); person = Person(maximized=True); ui('--start', 'Character Map', '--look')
    code, out, _ = ui('Character Map', '--double', '100,150'); yield code or not re.search(r'Edit "Characters to copy :" = "."', out), f'the grid: exit {code}: {out[-300:]}'; ui('Character Map', '--close')
    ui('--start', 'System Information'); code, out, _ = ui('System Information', '--double', 'Components'); yield code or 'TreeItem "Components" = open' not in out, f'the tree: exit {code}: {out[-300:]}'; ui('System Information', '--close')
    wrong = person.end(); yield wrong, f'the user: {wrong}'


def desktop(): u.mouse_event(0, 0, 0, 0, 0); u.SetForegroundWindow(w.HWND(u.GetShellWindow())); time.sleep(.5); assert u.GetForegroundWindow() == u.GetShellWindow(), 'the desktop did not come to the front'


@case
def front_comes_back():
    """Nobody touches the PC, and a window of the job takes the front, from the desktop and from a window: it gives it back. Windows mostly refuses that to the engine."""
    def told(front): seen = u.GetForegroundWindow(); return seen != front, f'in front is "{text(u.GetWindowTextW, seen)}" ({text(u.GetClassNameW, seen)})'
    for name in 'edge', 'chrome':
        desktop(); time.sleep(11); code, out, _ = ui(name, '--open', R.BASE + 'events.html', more=profile(name)); time.sleep(1); wrong, seen = told(u.GetShellWindow()); yield code or wrong, f'{name} from the desktop: exit {code}, {seen}: {out[-300:]}'
        ui('--close', more=profile(name)); time.sleep(2); person = Person(maximized=True); person.go = False; person.keys.join(); u.AllowSetForegroundWindow(-1); time.sleep(1)  # as after a long time without input: each program may take it
        code, out, _ = ui(name, '--open', R.BASE + 'events.html', more=profile(name)); time.sleep(1); wrong, seen = told(person.h); yield code or wrong, f'{name} from a window: exit {code}, {seen}: {out[-300:]}'
        ui('--close', more=profile(name)); person.end(); time.sleep(2)
    end('CalculatorApp'); desktop(); time.sleep(11); code, out, _ = ui('--start', 'Calculator'); time.sleep(1); wrong, seen = told(u.GetShellWindow()); yield code or wrong, f'--start: exit {code}, {seen}: {out[-300:]}'; end('CalculatorApp')


@case
def settings_comes_back():
    """Nobody has touched the PC for minutes, and Settings takes the front a moment before Windows shows it. When it loses the front in that moment, Windows keeps it asleep. A start wakes it, and then Windows does not tell that it takes the front."""
    def hidden(h): why = w.DWORD(); ctypes.WinDLL('dwmapi').DwmGetWindowAttribute(w.HWND(h), 14, ctypes.byref(why), 4); return why.value and text(u.GetClassNameW, h) == 'ApplicationFrameWindow'
    lock = w.DWORD(); u.SystemParametersInfoW(0x2000, 0, ctypes.byref(lock), 0)
    for asleep in False, True:
        end('SystemSettings'); person = Person(maximized=True); person.go = False; person.keys.join(); u.SystemParametersInfoW(0x2001, 0, None, 0); time.sleep(1)  # from now on Windows lets each window take the front
        if asleep:
            subprocess.Popen(['explorer', 'ms-settings:display']); until = time.time() + 10
            while not hidden(front := u.GetForegroundWindow()) and time.time() < until: pass
            u.PostMessageW(w.HWND(front), 0x112, 0xF150, person.h); time.sleep(5)  # it passes the front on itself
            yield not any(map(hidden, windows_of('ApplicationFrameWindow'))) or u.GetForegroundWindow() != person.h, 'Settings does not sleep'
        code, out, took = ui('--start', 'ms-settings:display', '--list'); time.sleep(1); front = u.GetForegroundWindow(); u.SystemParametersInfoW(0x2001, 0, ctypes.c_void_p(lock.value), 0); person.end()
        yield code or 'Night light' not in out or front != person.h, f'asleep: {asleep}: exit {code} after {took:.1f} s, in front is "{text(u.GetWindowTextW, front)}": {out[-300:]}'
    end('SystemSettings')


@case
def small_window():
    """A page in Edge or Chrome opens a small window, which asks for the front: a user who types loses no letter, and one who is away has the front back."""
    for name in 'edge', 'chrome':
        for does in 'types', 'is away':
            person = Person(maximized=True)
            if does != 'types': person.go = False; person.keys.join(); u.AllowSetForegroundWindow(-1); time.sleep(1)
            code, out, _ = ui(name, '--open', R.BASE + 'more.html?case=small', '--click', 'Open popup', '--list', more=profile(name)); time.sleep(1); front = u.GetForegroundWindow()
            yield code or 'has opened a small window' not in out or front != person.h, f'{name}, the user {does}: exit {code}, in front is "{text(u.GetWindowTextW, front)}": {out[-300:]}'
            ui('--close', more=profile(name)); time.sleep(1); front = u.GetForegroundWindow(); wrong = person.end(); yield front != person.h or does == 'types' and wrong, f'{name}, the user {does}, after --close: in front is "{text(u.GetWindowTextW, front)}", {wrong}'; time.sleep(2)


@case
def takes_the_front():
    """An app presses a key itself, and then Windows lets it take the front, also from a user who types: they have it back at once."""
    log = os.path.join(WORK, 'heard.txt'); open(log, 'w').close(); app = subprocess.Popen([sys.executable, os.path.join(R.T, 'app_window.py'), log, 'small', '120', 'Taker', 'AppTest', '80', '80', '600', '400'], creationflags=HIDE)
    end = time.time() + 20
    while 'ready' not in open(log).read() and time.time() < end: time.sleep(.1)
    for does in 'types', 'is away':
        person = Person(maximized=True)
        if does != 'types': person.go = False; person.keys.join(); time.sleep(1)
        code, out, _ = ui('Taker', '--click', 'To the front'); time.sleep(.5); seen = u.GetForegroundWindow(); yield code or seen != person.h, f'the user {does}: exit {code}, in front is "{text(u.GetWindowTextW, seen)}": {out[-300:]}'
        code, out, _ = ui('Taker', '--click', 'To the front'); yield code, f'the user {does}, the next step: exit {code}: {out[-300:]}'; person.end()
    yield '["front", 1]' not in open(log).read(), 'the app did not take the front, so this shows nothing'; app.kill()
    folder = os.path.join(WORK, 'Rename here'); os.makedirs(folder, exist_ok=True); open(os.path.join(folder, 'alpha.txt'), 'w').close(); os.startfile(folder); time.sleep(4); person = Person(maximized=True); person.go = False; person.keys.join(); time.sleep(1)
    code, out, _ = ui('Rename here', '--click', 'alpha', '--click', 'Rename'); time.sleep(1); seen = u.GetForegroundWindow(); yield code or seen != person.h, f'File Explorer: exit {code}, in front is "{text(u.GetWindowTextW, seen)}" ({text(u.GetClassNameW, seen)}): {out[-300:]}'
    code, out, _ = ui('Rename here', '--list', 'alpha'); yield code, f'the next step in File Explorer: exit {code}: {out[-300:]}'; person.end()
    desktop(); time.sleep(122)  # the desktop belongs to File Explorer too
    code, out, _ = ui('Rename here', '--click', 'alpha', '--click', 'Rename'); time.sleep(1); seen = u.GetForegroundWindow(); yield code or seen != u.GetShellWindow(), f'File Explorer from the desktop: exit {code}, in front is "{text(u.GetWindowTextW, seen)}" ({text(u.GetClassNameW, seen)}): {out[-300:]}'
    code, out, _ = ui('Rename here', '--click', 'alpha'); yield code, f'the next step, after File Explorer has pressed a key: exit {code}: {out[-300:]}'
    subprocess.run(['powershell', '-NoProfile', '-Command', "(New-Object -ComObject Shell.Application).Windows() | Where-Object { $_.LocationURL -like '*Rename*' } | ForEach-Object { $_.Quit() }"], creationflags=HIDE)


def app(title, *place):
    """The small test app with this title."""
    log = os.path.join(WORK, 'heard.txt'); open(log, 'w').close(); program = subprocess.Popen([sys.executable, os.path.join(R.T, 'app_window.py'), log, 'small', '300', title, 'AppTest', *map(str, place)], creationflags=HIDE); end = time.time() + 20
    while 'ready' not in open(log).read() and time.time() < end: time.sleep(.1)
    return program, u.FindWindowW('AppTest', title)


def frame(h): r = w.RECT(); u.SetThreadDpiAwarenessContext(ctypes.c_void_p(-4)); u.GetWindowRect(w.HWND(h), ctypes.byref(r)); return r.left, r.top, r.right - r.left, r.bottom - r.top
def under(h, front):
    """Whether window h is somewhere behind the window in front."""
    while front := u.GetWindow(w.HWND(front), 2):
        if front == h: return True


@case
def sizes():
    """--size changes windows of all kinds while the user types in a window that fills the screen: it stays in front, and they keep each letter. Calculator comes from the Store: its frame belongs to another program."""
    end('CalculatorApp'); program, small = app('Taker', 80, 80, 600, 400); u.mouse_event(0, 0, 0, 0, 0); u.SetForegroundWindow(w.HWND(small)); time.sleep(.5)
    for up in 0, 2: [u.keybd_event(key, 0, up | 1, 0) for key in ((0x5B, 0x25) if not up else (0x25, 0x5B))]  # Win and Left: Windows snaps it to the edge
    time.sleep(1); snapped = frame(small); u.keybd_event(0x1B, 0, 0, 0); u.keybd_event(0x1B, 0, 2, 0); time.sleep(.5); yield snapped[2:] == (600, 400), f'Windows has not snapped it: {snapped}'
    person = Person(maximized=True); ui('--start', 'Calculator'); ui('edge', '--open', R.BASE + 'hard.html?case=sizes', more=profile('edge'))
    store = next(h for h in windows_of('ApplicationFrameWindow') if text(u.GetWindowTextW, h) == 'Calculator'); edge = next(h for h in windows_of('Chrome_WidgetWin_1') if 'Test hard page' in text(u.GetWindowTextW, h))
    for name, h, step in ('Taker', small, ['--click', 'Headset']), ('Calculator', store, ['--click', 'Seven']), ('edge', edge, ['--set', 'Nickname', 'Ada']):
        for what, place in ('700x560', None), ('restore', None), ('760x600 at 60,40', (60, 40, 760, 600)), ('maximize', 'zoomed'), ('minimize', 'iconic'), ('restore', 'zoomed'), ('restore', (60, 40, 760, 600)), ('at 90,50', (90, 50, 760, 600)):
            if name != 'Taker' and (place == 'iconic' or what == 'restore' and place == 'zoomed'): continue  # they would come up in front
            code, out, _ = ui(name, '--size', what, *step * (place != 'iconic'), more=profile('edge') if name == 'edge' else ()); time.sleep(.3); state = 'iconic' if u.IsIconic(w.HWND(h)) else 'zoomed' if u.IsZoomed(w.HWND(h)) else frame(h)
            yield code or place not in (None, state) or what == '700x560' and state[2:] != (700, 560) or not under(h, person.h), f'{name} {what}: exit {code}, {state}, behind the user: {under(h, person.h)}: {out[-300:]}'
    u.ShowWindow(w.HWND(edge), 7); time.sleep(.5); code, out, _ = ui('edge', '--size', '700x560', more=profile('edge')); time.sleep(.3); yield code != 1 or 'take the front when they come up' not in out or not u.IsIconic(w.HWND(edge)), f'a minimized Edge: exit {code}: {out[-300:]}'
    ui('--close', more=profile('edge')); wrong = person.end(); yield wrong, f'the user: {wrong}'; program.kill(); end('CalculatorApp')


@contextlib.contextmanager
def scaled(step):
    """The scaling of the screen in the settings of Windows, some steps above the one that it recommends."""
    u.SystemParametersInfoW(0x9F, step, None, 1); time.sleep(3)
    try: yield
    finally: u.SystemParametersInfoW(0x9F, 0, None, 1); time.sleep(3)


@case
def sizes_scaled():
    """The numbers of --size are pixels of the screen, also for a program that knows nothing of scaling."""
    with scaled(2):
        for title in 'Taker', 'Unaware':
            program, h = app(title, 80, 80, 600, 400); person = Person(maximized=True)
            for what, place in ('700x560', (700, 560)), ('760x600 at 60,40', (60, 40, 760, 600)), ('maximize', None), ('restore', (60, 40, 760, 600)), ('at 90,50', (90, 50)):
                code, out, _ = ui(title, '--size', what, '--click', 'Headset'); now = frame(h); real = re.search(r'is now (\d+)x(\d+) at (-?\d+),(-?\d+)', out); near = now[2:] if len(place or ()) == 2 and 'at' not in what else now
                yield code or place and any(abs(a - b) > 2 for a, b in zip(near, place)) or place and (not real or [*map(int, real.groups())] != [*now[2:], *now[:2]]), f'{title} {what}: exit {code}, {now}: {out[-300:]}'
            person.end(); program.kill(); time.sleep(.5)


def left(seconds, title='Taker'):
    """The user has left the test app in front and is away for this time."""
    log = os.path.join(WORK, f'heard {title}.txt'); open(log, 'w').close(); app = subprocess.Popen([sys.executable, os.path.join(R.T, 'app_window.py'), log, 'small', '300', title, 'AppTest', '80', '80', '600', '400'], creationflags=HIDE)
    end = time.time() + 20
    while 'ready' not in open(log).read() and time.time() < end: time.sleep(.1)
    h, end = u.FindWindowW('AppTest', title), time.time() + 5
    while u.GetForegroundWindow() != h and time.time() < end: u.mouse_event(0, 0, 0, 0, 0); u.SetForegroundWindow(w.HWND(h)); time.sleep(.5)
    if u.GetForegroundWindow() != h: app.kill(); raise AssertionError('the app did not come to the front, so this shows nothing')
    time.sleep(seconds); return app, log


@case
def back_at_a_step():
    """The user comes back right after a step, and then the app presses a key itself: they are still there, so the window keeps its size."""
    app, _ = left(122); code, out, _ = ui('Taker', '--click', 'Headset'); yield code, f'the first step: exit {code}: {out[-300:]}'
    u.mouse_event(1, 20, 20, 0, 0); time.sleep(.3); u.keybd_event(0x12, 0, 0, 0); u.keybd_event(0x12, 0, 2, 0); time.sleep(.2)
    code, out, _ = ui('Taker', '--size', '700x500'); yield code != 1 or 'the user is working in this program' not in out, f'the user is back: exit {code}: {out[-300:]}'; app.kill()


@case
def back_in_another_app():
    """The same while the user comes back to another app, and the app of the step also brings its window to the front: the app of the user keeps its size."""
    app, log = left(0); theirs, _ = left(122, 'Theirs'); mine = u.GetForegroundWindow(); button = u.FindWindowExW(w.HWND(u.FindWindowW('AppTest', 'Taker')), None, None, 'To the front')
    code, out, _ = ui('Taker', '--click', 'Headset'); yield code, f'the first step: exit {code}: {out[-300:]}'
    u.mouse_event(1, 20, 20, 0, 0); time.sleep(.7); u.keybd_event(0x12, 0, 0, 0); u.keybd_event(0x12, 0, 2, 0); time.sleep(.1)  # a window within 0.5 s of the mouse is theirs, and Windows can tell of the front before it tells of the key
    u.PostMessageW(w.HWND(button), 0xF5, 0, 0); time.sleep(.7)  # BM_CLICK
    yield '["front", 1]' not in open(log).read() or u.GetForegroundWindow() != mine, f'the app did not take the front, or the user did not get it back, so this shows nothing: {open(log).read()[-200:]}, in front is "{text(u.GetWindowTextW, u.GetForegroundWindow())}"'
    code, out, _ = ui('Theirs', '--size', '700x500'); yield code != 1 or 'the user is working in this program' not in out, f'the user is back: exit {code}: {out[-300:]}'; app.kill(); theirs.kill()


@case
def left_in_front():
    """The user has left an app in front and is away. It presses a key itself at a step: that is not the user, so the next step does its work."""
    app, log = left(122)
    for n in 1, 2, 3: code, out, _ = ui('Taker', '--click', 'To the front'); yield code, f'step {n}: exit {code}: {out[-300:]}'; time.sleep(.5)
    yield open(log).read().count('["front"') != 3, 'the app did not press its key each time'
    u.keybd_event(0x87, 0, 0, 0); u.keybd_event(0x87, 0, 2, 0); time.sleep(4); u.mouse_event(1, 1, 0, 0, 0); code, out, _ = ui('Taker', '--size', '700x500'); yield code != 1 or 'the user is working in this program' not in out, f'the user is back: exit {code}: {out[-300:]}'; app.kill()

def powershell(code): return subprocess.run(['powershell', '-NoProfile', '-STA', '-Command', 'Add-Type -AssemblyName System.Windows.Forms, System.Drawing; ' + code], capture_output=True, encoding='utf-8', errors='replace', creationflags=HIDE).stdout


@case
def clipboard():
    """--clipboard shows what the user has copied, or puts a text there. It is only here, because an invisible desktop has the same clipboard as the user."""
    powershell("Set-Clipboard 'first words'"); end('charmap'); ui('--start', 'Character Map'); person = Person()
    code, out, _ = ui('--clipboard'); yield code or '\n> first words\n' not in out, f'a text: exit {code}: {out[-300:]}'
    code, out, _ = ui('--clipboard', 'Zebra crossing\nline 2'); there = powershell('Get-Clipboard -Raw').strip(); yield code or 'copied before is gone' not in out or 'Zebra' in out or there != 'Zebra crossing\nline 2', f'a new text: exit {code}, there is {there!r}: {out[-300:]}'
    for name, folder in ('its own folder', os.path.dirname(os.path.dirname(R.exe()))), ('the folder for pictures', os.path.join(tempfile.gettempdir(), 'offhandy')):
        kept = [file for at, _, files in os.walk(folder) for file in files if re.search(b'Zebra|Z\0e\0b\0r\0a', open(os.path.join(at, file), 'rb').read())]; yield kept, f'the text is in files of {name}: {kept}'
    code, out, _ = ui('Character Map', '--click', 'Select', '--click', 'Copy', '--clipboard'); yield code or '\n> !\n' not in out or 'copied nothing' in out, f'an app copies: exit {code}: {out[-400:]}'
    code, out, _ = ui('Character Map', '--click', 'Copy', '--set', 'Characters to copy', 'abc', '--clipboard'); yield code or '\n> !\n' not in out or 'copied nothing' in out, f'an app copies, and a step follows: exit {code}: {out[-400:]}'
    code, out, _ = ui('Character Map', '--set', 'Characters to copy', 'abc', '--clipboard'); yield code != 1 or '\n> ' in out or 'copied nothing' not in out, f'an app copies nothing: exit {code}: {out[-400:]}'
    later = threading.Timer(3, ui, ('Character Map', '--key', 'Character Grid', 'right'), {'session': 'other'}); later.start(); code, out, _ = ui('Character Map', '--set', 'Characters to copy', 'abc', '--wait', 'Quotation Mark', '0.2', '--clipboard', '--every', '1', '0.3'); later.join()
    yield code != 1 or '\n> ' in out or 'copied nothing' not in out, f'an app copies nothing, and a later look shows the clipboard: exit {code}: {out[-400:]}'
    later = threading.Timer(2, powershell, ("Set-Clipboard 'newer'",)); later.start(); code, out, _ = ui('Character Map', '--clipboard', 'Zebra once', '--wait', 'no such text', '0.2', '--every', '1', '0.1'); later.join()
    there = powershell('Get-Clipboard').strip(); yield code != 1 or 'put the text' not in out or there != 'newer', f'--every puts a text there once: exit {code}, there is {there!r}: {out[-300:]}'
    for mark in 'ExcludeClipboardContentFromMonitorProcessing', 'Clipboard Viewer Ignore', 'CanIncludeInClipboardHistory':
        powershell(f"$d = New-Object Windows.Forms.DataObject; $d.SetText('hunter2'); $d.SetData('{mark}', (New-Object IO.MemoryStream (, [byte[]](0, 0, 0, 0)))); [Windows.Forms.Clipboard]::SetDataObject($d, $true)")
        code, out, _ = ui('--clipboard'); yield code != 1 or 'REFUSED' not in out or 'hunter' in out or '7' in out, f'{mark}: exit {code}: {out[-300:]}'
    for copies, words in (f"Set-Clipboard -Path '{R.exe()}'", 'holds 1 file: "offhandy.exe"'), ('[Windows.Forms.Clipboard]::SetImage((New-Object Drawing.Bitmap 30, 20))', 'a picture of 30 x 20 pixels'), ('[Windows.Forms.Clipboard]::Clear()', 'is empty'):
        powershell(copies); code, out, _ = ui('--clipboard'); yield code or words not in out, f'{words}: exit {code}: {out[-300:]}'
    holder = subprocess.Popen([sys.executable, '-c', "import ctypes, time; u = ctypes.windll.user32; u.OpenClipboard(u.GetDesktopWindow()); print('open', flush=True); time.sleep(4)"], stdout=subprocess.PIPE, creationflags=HIDE); holder.stdout.readline()
    code, out, _ = ui('--clipboard', 'late'); yield code != 1 or 'another program holds the clipboard open' not in out, f'another program has it open: exit {code}: {out[-300:]}'; holder.wait()
    wrong = person.end(); yield wrong, f'the user: {wrong}'; end('charmap')


@case
def clipboard_replaced():
    """The output says once that a step has replaced what the user had copied. Not when another program has done it meanwhile, and not when nothing was there."""
    note = 'note: these steps have replaced what the user had copied: tell them'; copied = "Set-Clipboard 'Zebra crossing'"; end('charmap'); ui('--start', 'Character Map', '--click', 'Select')
    powershell(copied); code, out, _ = ui('Character Map', '--click', 'Copy', '--click', 'Copy'); yield code or out.count(note) != 1 or 'Zebra' in out, f'an app copies twice: exit {code}: {out[-400:]}'
    code, out, _ = ui('Character Map', '--click', 'Copy'); yield code or note in out, f'only its own copy was there: exit {code}: {out[-400:]}'
    powershell(copied); later = threading.Thread(target=powershell, args=("Set-Clipboard 'newer'",)); later.start(); code, out, _ = ui('Character Map', '--set', 'Characters to copy', 'abc', '--wait', 'no such text', '5'); later.join()
    there = powershell('Get-Clipboard').strip(); yield code != 1 or note in out or there != 'newer', f'another program copies: exit {code}, there is {there!r}: {out[-400:]}'
    u.OpenClipboard(None); u.EmptyClipboard(); u.CloseClipboard(); code, out, _ = ui('Character Map', '--click', 'Copy'); yield code or note in out, f'nothing was there: exit {code}: {out[-400:]}'
    powershell(copied); code, out, _ = ui('--open', R.BASE + 'copies', '--click', 'Copy code', '--close'); there = powershell('Get-Clipboard').strip(); yield code or out.count(note) != 1 or 'Zebra' in out or there != 'some code', f'a page copies: exit {code}, there is {there!r}: {out[-400:]}'
    end('charmap')


def toasts(on):
    """Switches the notifications of this Windows on or off, and says whether they were on."""
    return powershell(f"$key = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\PushNotifications'; (Get-ItemProperty $key).ToastEnabled; Set-ItemProperty $key ToastEnabled {int(on)}; Get-Service WpnUserService_* | Restart-Service -Force; Start-Sleep 2").strip() != '0'


def notify(sender, title):
    """Shows a notification with two buttons, from the app with this id."""
    powershell(f"""[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null; [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] > $null; $x = New-Object Windows.Data.Xml.Dom.XmlDocument
        $x.LoadXml('<toast scenario="reminder"><visual><binding template="ToastGeneric"><text>{title}</text><text>Room 5 at noon</text></binding></visual><actions><action content="Accept" arguments="yes" activationType="background"/><action content="Later" arguments="later" activationType="background"/></actions></toast>')
        [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('{sender}').Show((New-Object Windows.UI.Notifications.ToastNotification $x))"""); time.sleep(3)


@case
def notification():
    """A notification that is on the screen is a window by its program: --list names its text and its buttons, only the user presses them, and they go on typing."""
    was = toasts(True)
    try:
        person = Person(); notify('{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe', 'Meeting soon')
        code, out, _ = ui(); yield code or 'ShellExperienceHost: ' not in out or 'Meeting' in out, f'the list of windows: exit {code}: {out[-300:]}'
        code, out, _ = ui('ShellExperienceHost', '--list'); yield code or 'Room 5 at noon' not in out or 'Button "Later"' not in out, f'its controls: exit {code}: {out[-500:]}'
        for step in ('--click', 'Later'), ('--close',): code, out, _ = ui('ShellExperienceHost', *step); yield code != 1 or 'REFUSED' not in out, f'{step[0]}: exit {code}: {out[-400:]}'
        wrong = person.end(); yield wrong, f'the user: {wrong}'
    finally: toasts(was)


@case
def notification_and_hands():
    """The real mouse and keyboard press nothing in a notification either, also when it has the keyboard."""
    allowed = os.path.join(os.path.expanduser('~'), '.offhandy', 'hands'); had = os.path.exists(allowed); os.makedirs(os.path.dirname(allowed), exist_ok=True); open(allowed, 'a').close(); was = toasts(True)
    try:
        notify('{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe', 'Meeting soon'); width, height = map(int, re.search(r'jpg \((\d+) x (\d+)\)', ui('hands', '--look')[1]).groups())
        for down in (0x5B, 0x10, 0x56), (): [u.keybd_event(key, 0, 0, 0) for key in down]; [u.keybd_event(key, 0, 2, 0) for key in down[::-1]]  # Win+Shift+V gives it the keyboard
        time.sleep(4)
        for steps in ('--key', 'tab'), ('--key', 'enter'), ('--click', f'{width * .94:.0f},{height * .914:.0f}'):
            code, out, _ = ui('hands', '--look', *steps); yield code != 1 or 'REFUSED: only the user may answer' not in out, f'{steps}: exit {code}: {out[-400:]}'
        code, out, _ = ui('ShellExperienceHost', '--list'); yield 'Button "Later"' not in out, f'it has gone: {out[-300:]}'
    finally:
        toasts(was); subprocess.run(['taskkill', '/f', '/im', 'ShellExperienceHost.exe'], capture_output=True, creationflags=HIDE)
        if not had: os.remove(allowed)


@case
def notification_of_a_password_manager():
    """What a password manager notifies is refused, also for reading. The notification center shows it by the same program, and here the test opens it."""
    was, key = toasts(True), 'HKCU:\\Software\\Classes\\AppUserModelId\\Offhandy.TestSender'; powershell(f"New-Item '{key}' -Force; Set-ItemProperty '{key}' DisplayName 'KeePassXC'")
    try:
        for sender, refused in ('{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe', False), ('Offhandy.TestSender', True):
            notify(sender, 'Meeting soon'); subprocess.run(['explorer', 'ms-actioncenter:']); time.sleep(3)
            code, out, _ = ui('ShellExperienceHost', '--list'); yield ('REFUSED' in out and 'Room 5' not in out) != refused or not refused and 'Room 5 at noon' not in out, f'{sender}: exit {code}: {out[:1500]}'
            for step in ('--click', 'Later'), ('--close',): code, out, _ = ui('ShellExperienceHost', *step); yield code != 1 or 'REFUSED' not in out, f'{sender} {step[0]}: exit {code}: {out[-400:]}'
            u.keybd_event(0x1B, 0, 0, 0); u.keybd_event(0x1B, 0, 2, 0); time.sleep(1); powershell(f"[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null; [Windows.UI.Notifications.ToastNotificationManager]::History.Clear('{sender}')")
    finally: powershell(f"Remove-Item '{key}'"); toasts(was)


@case
def renames_a_file():
    """File Explorer gives a file its new name behind the window of the user, or its question about the name is in the answer. The address bar takes no command."""
    folder = os.path.join(WORK, 'New names'); os.makedirs(folder, exist_ok=True); there = lambda name: os.path.exists(os.path.join(folder, name))
    for name in 'one.txt', 'two.txt', 'three.txt', 'taken.txt': open(os.path.join(folder, name), 'w').close()
    os.startfile(folder); time.sleep(4); person = Person(maximized=True)
    for steps, old, new in [
        (['--set', 'one.txt'], 'one.txt', 'by row.txt'), (['--set', 'by row.txt > Name'], 'by row.txt', 'by cell.txt'),
        (['--click', 'two.txt', '--click', 'Rename', '--set', 'Edit "two.txt"'], 'two.txt', 'by field.txt'),
        (['--click', 'three.txt', '--click', 'Rename', '--enter', 'Edit "three.txt"'], 'three.txt', 'by enter.txt'),
        (['--set', 'by cell.txt', 'on', '--set', 'by field.txt', 'on', '--set', 'by enter.txt'], 'by enter.txt', 'one of three.txt')]:
        code, out, _ = ui('New names', *steps, new); yield code or there(old) or not there(new) or not there('taken.txt') or f'set the name of the file to "{new}"' not in out, f'{steps}: exit {code}, {os.listdir(folder)}: {out[-400:]}'
    for new, says, answer in ('taken.txt', 'already a file with the same name', 'No'), ('bad?name.txt', "can't contain", 'OK'):
        code, out, _ = ui('New names', '--set', 'by cell.txt', new); yield code != 1 or says not in out or 'set the name' in out or not there('by cell.txt'), f'{new}: exit {code}, {os.listdir(folder)}: {out[-400:]}'
        code, out, _ = ui('New names', '--click', answer); yield code, f'the answer to {new}: exit {code}: {out[-300:]}'
    for step in '--set', '--enter':
        code, out, _ = ui('New names', step, 'Address Bar', 'cmd /k title A console'); yield code != 1 or 'REFUSED' not in out, f'{step} in the address bar: exit {code}: {out[-300:]}'
    code, out, _ = ui('New names', '--right', 'Address Bar'); yield code != 1 or 'REFUSED' not in out, f'its menu could paste a command: exit {code}: {out[-300:]}'
    wrong = person.end(); yield wrong, f'the user: {wrong}'
    subprocess.run(['powershell', '-NoProfile', '-Command', "(New-Object -ComObject Shell.Application).Windows() | Where-Object { $_.LocationURL -like '*New%20names*' } | ForEach-Object { $_.Quit() }"], creationflags=HIDE)


@case
def type_of_a_file():
    """The program behind a dialog for files hears of the type that --set has chosen there."""
    path, told = os.path.join(WORK, 'typed'), []
    ask = threading.Thread(target=lambda: told.extend(powershell(f"$d = New-Object Windows.Forms.SaveFileDialog; $d.Title = 'Save it here'; $d.Filter = 'First kind (*.one)|*.one|Second kind (*.two)|*.two'; [void]$d.ShowDialog(); $d.FilterIndex; $d.FileName").split('\n'))); ask.start(); end = time.time() + 20
    while not shown('Save it here') and time.time() < end: time.sleep(.1)
    person = Person(maximized=True); code, out, _ = ui('Save it here', '--set', 'Save as type:', 'Second kind (*.two)', '--set', 'File name:', path, '--click', 'Save'); ask.join(10); wrong = person.end()
    yield code or told[:2] != ['2', path + '.two'], f'exit {code}, the program heard {told}: {out[-400:]}'; yield wrong, f'the user: {wrong}'
    for h in shown('Save it here'): u.PostMessageW(w.HWND(h), 0x10, 0, 0)


@case
def file_dialog_in_front():
    """A dialog for files takes the front, and mostly once more when it has lost it. Windows does not always tell the second time. A user who is away has the front back all the same."""
    form = "$f = New-Object Windows.Forms.Form; $f.Text = 'Asks for a file'; $b = New-Object Windows.Forms.Button; $b.Text = 'Save it'; $b.Add_Click({ [void](New-Object Windows.Forms.SaveFileDialog -Property @{ Title = 'Where to' }).ShowDialog($f) }); $f.Controls.Add($b); [void]$f.ShowDialog()"
    program = threading.Thread(target=powershell, args=(form,)); program.start(); end = time.time() + 20
    while not shown('Asks for a file') and time.time() < end: time.sleep(.1)
    person = Person(maximized=True); person.go = False; person.keys.join(); wrong = []
    for n in range(8):
        u.AllowSetForegroundWindow(-1); time.sleep(1); code, out, _ = ui('Asks for a file', '--click', 'Save it'); time.sleep(1); front = u.GetForegroundWindow()
        if code or front != person.h: wrong.append(f'exit {code}, in front is "{text(u.GetWindowTextW, front)}": {out[-200:]}'); u.SetForegroundWindow(w.HWND(person.h))
        for h in shown('Where to'): u.PostMessageW(w.HWND(h), 0x10, 0, 0)
    person.end(); yield wrong, f'{len(wrong)} of 8 times: {wrong[:2]}'
    for h in shown('Asks for a file'): u.PostMessageW(w.HWND(h), 0x10, 0, 0)
    program.join()


def endings(shown=None):
    """Whether Windows shows the endings of known file types; with an answer it is set, as the folder options do it."""
    state = (ctypes.c_int * 8)(2 * bool(shown)); ctypes.windll.shell32.SHGetSetSettings(state, 2, shown is not None); return bool(state[0] & 2)


@contextlib.contextmanager
def explorer(name, *files, shown=True):
    """A window of File Explorer with these empty files behind the window of the user, on a PC that shows or hides the endings. Gives a function for the names in the folder."""
    folder, was = os.path.join(WORK, name), endings(); shutil.rmtree(folder, ignore_errors=True); os.makedirs(folder); endings(shown)
    for file in files: open(os.path.join(folder, file), 'w').close()
    os.startfile(folder); time.sleep(4); names = lambda: sorted(os.listdir(folder)); names.person = None
    try: names.person = Person(maximized=True); yield names
    finally:
        if names.person: names.person.end()
        subprocess.run(['powershell', '-NoProfile', '-Command', f"(New-Object -ComObject Shell.Application).Windows() | Where-Object {{ $_.LocationURL -like '*{name.replace(' ', '%20')}*' }} | ForEach-Object {{ $_.Quit() }}"], creationflags=HIDE); endings(was)


def menus(): return [name for name in ('#32768', 'Microsoft.UI.Content.PopupWindowSiteBridge') for h in windows_of(name) if u.IsWindowVisible(w.HWND(h))]


def empty_place(name):
    """A place without a file in the list of File Explorer, in the picture of a --look."""
    _, out, _ = ui(name, '--look'); data = open(re.search(r'[A-Z]:\\[^\n]*?\.jpg', out)[0], 'rb').read(); size = data[data.index(b'\xff\xc0') + 5:]; return f'{int.from_bytes(size[2:4], "big") * 6 // 10},{int.from_bytes(size[:2], "big") * 8 // 10}'


@case
def menus_in_explorer():
    """The menu of a file, a folder, several files and the empty place of the list: its entries work in the same run and in the next one, and at the end of a run it is gone from the screen."""
    with explorer('Right click', 'one.txt', 'two.txt', 'three.txt') as names:
        folder = os.path.join(WORK, 'Right click'); os.mkdir(os.path.join(folder, 'Inner folder')); time.sleep(1)
        for name, has, lacks in ('one.txt', '"Open with" >', '"Open in new tab"'), ('Inner folder', '"Open in new tab"', '"Open with" >'):
            code, out, _ = ui('Right click', '--right', name); yield code or has not in out or lacks in out or menus(), f'{name}: exit {code}, still open {menus()}: {out[-400:]}'
        code, out, _ = ui('Right click', '--right', 'one.txt', '--click', 'Copy as path'); copied = subprocess.run(['powershell', '-NoProfile', '-Command', 'Get-Clipboard'], capture_output=True, text=True, creationflags=HIDE).stdout.strip()
        yield code or not copied.endswith('one.txt"'), f'Copy as path: exit {code}, copied {copied[-60:]}: {out[-300:]}'
        ui('Right click', '--right', 'two.txt'); code, out, _ = ui('Right click', '--click', 'Open with'); yield code or '"Notepad"' not in out or menus(), f'a submenu in the next run: exit {code}, still open {menus()}: {out[-300:]}'
        code, out, _ = ui('Right click', '--set', 'one.txt', 'on', '--set', 'two.txt', 'on', '--right', 'one.txt', '--click', 'Properties'); time.sleep(1); there = shown('.txt, ... Properties'); yield code or '"Open with"' in out or not there or '2 rows are chosen' not in out, f'two files: exit {code}: {out[-400:]}'; [ui(text(u.GetWindowTextW, h), '--close') for h in there]
        place = empty_place('Right click'); code, out, _ = ui('Right click', '--right', place, '--click', 'New > Text Document'); yield code or len(names()) != 5, f'New: exit {code}, {names()}: {out[-400:]}'
        code, out, _ = ui('Right click', '--right', place, '--click', 'Sort by > Type'); yield code or 'Sort by > Type" in the menu' not in out or menus(), f'Sort by: exit {code}, still open {menus()}: {out[-400:]}'
        ui('Right click', '--right', 'three.txt', '--click', 'Rename'); code, out, _ = ui('Right click', '--set', 'Edit "three.txt"', 'four.txt'); yield code or 'four.txt' not in names() or 'three.txt' in names(), f'Rename: exit {code}, {names()}: {out[-300:]}'
        code, out, _ = ui('Right click', '--right', 'one.txt', '--click', 'Delete'); time.sleep(1); yield code or 'one.txt' in names() or 'two.txt' not in names(), f'Delete: exit {code}, {names()}: {out[-300:]}'
        wrong = names.person.end(); yield wrong, f'the user: {wrong}'


@case
def icons_in_a_menu():
    """The menu of a file in Windows 11 has a row of icons at its edge, and the output names them too: Cut, Copy, Rename, Share, Delete."""
    with explorer('Icon row', 'one.txt') as names:
        code, out, _ = ui('Icon row', '--right', 'one.txt'); missing = [icon for icon in ('Cut', 'Copy', 'Rename', 'Delete') if f'"{icon}"' not in out]; yield code or missing, f'exit {code}, not named {missing}: {out[-400:]}'


@case
def show_more_options():
    """"Show more options" opens the older menu. The output names its entries, and a path or the next step takes one of them."""
    with explorer('Older menu', 'one.txt') as names:
        code, out, _ = ui('Older menu', '--right', 'one.txt', '--click', 'Show more options'); yield code or '"Send to" >' not in out or menus(), f'exit {code}, still open {menus()}: {out[-400:]}'
        code, out, _ = ui('Older menu', '--right', 'one.txt', '--click', 'Show more options > Properties'); time.sleep(1); yield code or not shown('one.txt Properties'), f'an entry of it: exit {code}: {out[-400:]}'; ui('one.txt Properties', '--close')
        code, out, _ = ui('Older menu', '--right', 'one.txt', '--click', 'Show more options', '--click', 'Create shortcut'); time.sleep(1); yield code or len(names()) != 2, f'in two steps: exit {code}, {names()}: {out[-400:]}'
        wrong = names.person.end(); yield wrong, f'the user: {wrong}'


@case
def not_in_that_menu():
    """The menu of a column has no "Delete". The step after it fails and names the entries, and never presses the button "Delete" of the window, which deletes the chosen file."""
    with explorer('Column menu', 'one.txt', 'two.txt') as names:
        code, out, _ = ui('Column menu', '--set', 'one.txt', 'on', '--right', 'Name', '--click', 'Delete'); time.sleep(1); yield code != 1 or names() != ['one.txt', 'two.txt'], f'exit {code}, {names()}: {out[-400:]}'


@case
def right_in_the_tree():
    """A right click on a folder at the left of File Explorer opens the menu of that folder each time, and the window stays where it is."""
    with explorer('Left side', 'one.txt') as names:
        for name in 'Downloads (pinned)', 'Documents (pinned)', 'Pictures (pinned)':
            code, out, _ = ui('File Explorer', '--right', name); title = [text(u.GetWindowTextW, h) for h in windows_of('CabinetWClass')]; yield code or '"Open in new window"' not in out or not any('Left side' in t for t in title), f'{name}: exit {code}, the window is {title}: {out[-400:]}'
            folder = name.split()[0]; code, out, _ = ui('File Explorer', '--right', name, '--click', 'Properties'); time.sleep(1); yield code or not shown(folder + ' Properties'), f'the menu of another folder, {name}: exit {code}: {out[-300:]}'; ui(folder + ' Properties', '--close')
        wrong = names.person.end(); yield wrong, f'the user: {wrong}'
        for h in windows_of('CabinetWClass'): u.PostMessageW(w.HWND(h), 0x10, 0, 0)  # it can show another folder now


@case
def terminal_from_a_menu():
    """"Open in Terminal" in a menu is refused as --start Terminal is: a terminal is for the user only."""
    with explorer('No terminal', 'one.txt') as names:
        code, out, _ = ui('No terminal', '--right', empty_place('No terminal'), '--click', 'Open in Terminal'); time.sleep(3); there = windows_of('CASCADIA_HOSTING_WINDOW_CLASS'); yield code != 1 or 'REFUSED' not in out or there, f'exit {code}, {len(there)} terminals: {out[-300:]}'
        code, out, _ = ui('No terminal', '--right', empty_place('No terminal'), '--click', 'Show more options', '--click', 'Open in Terminal'); time.sleep(3); there += windows_of('CASCADIA_HOSTING_WINDOW_CLASS'); yield code != 1 or 'REFUSED' not in out or there or menus(), f'in the older menu: exit {code}, {len(there)} terminals, still open {menus()}: {out[-300:]}'
        for h in there: u.PostMessageW(w.HWND(h), 0x10, 0, 0)
        wrong = names.person.end(); yield wrong, f'the user: {wrong}'


@case
def double_in_explorer():
    """A double click opens a folder in the same window and a text file in Notepad, behind the window of the user, and nothing there runs a script. --close closes both."""
    with explorer('Double click', 'words in it.txt', 'more words.txt') as names:
        os.mkdir(os.path.join(WORK, 'Double click', 'Inner folder')); time.sleep(1); ui('--start', 'Notepad'); end('Notepad')  # its first start on a PC can take longer than --double waits
        for name in 'more words.txt', 'words in it.txt':  # Notepad shows the second one in the window that it has
            code, out, _ = ui('Double click', '--double', name); time.sleep(3); yield code or 'opened ' not in out or not shown(name + ' - Notepad'), f'{name}: exit {code}: {out[-300:]}'
        code, out, _ = ui('words in it.txt - Notepad', '--close'); yield code or shown('words in it.txt - Notepad'), f'Notepad --close: exit {code}: {out[-300:]}'
        with open(os.path.join(WORK, 'Double click', 'a script.bat'), 'w') as f: f.write('@echo ran> "%~dp0ran.txt"')
        for name in '.bat', 'b.reg', 'c.msi', 'd.vbs', 'e.ps1', 'f.scr': shutil.copy(os.path.join(WORK, 'Double click', 'a script.bat'), os.path.join(WORK, 'Double click', name))
        powershell(f"$s = (New-Object -ComObject WScript.Shell).CreateShortcut('{os.path.join(WORK, 'Double click', 'store app.lnk')}'); $s.TargetPath = 'shell:AppsFolder\\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App'; $s.Save()")
        powershell('(New-Object -ComObject Shell.Application).Windows() | ForEach-Object { $_.Refresh() }')  # Explorer can miss new files
        time.sleep(1); code, out, _ = ui('Double click', '--click', 'a script.bat'); yield code, f'a click on the script: exit {code}: {out[-300:]}'
        for steps in [['--double', 'a script.bat'], ['--key', 'a script.bat', 'enter'], ['--key', 'Inner folder', 'down enter'], ['--key', 'page', 'enter'], ['--right', 'a script.bat', '--click', 'Open'], ['--double', '.bat'], ['--double', 'Edit "Name"#4'], ['--double', 'store app'], ['--double', 'List "Items View"'],
                      *(['--right', name, '--click', 'Show more options > ' + entry] for name, entry in (('b.reg', 'Merge'), ('c.msi', 'Install'), ('d.vbs', 'Open with Command Prompt'), ('e.ps1', 'Run with PowerShell'), ('f.scr', 'Test')))]:
            code, out, _ = ui('Double click', *steps); time.sleep(1); yield code != 1 or 'REFUSED' not in out or 'ran.txt' in names(), f'{steps}: exit {code}, {names()}: {out[-300:]}'
        code, out, _ = ui('Double click', '--double', 'Inner folder'); yield code or not shown('Inner folder - File Explorer') or 'now called "Inner folder' not in out, f'the folder: exit {code}: {out[-300:]}'
        code, out, _ = ui('Inner folder', '--close'); yield code or shown('Inner folder'), f'File Explorer --close: exit {code}: {out[-300:]}'
        wrong = names.person.end(); yield wrong, f'the user: {wrong}'


@case
def open_in_two_windows():
    """"Open" in a menu asks what is chosen in its own window only: a script that is chosen in another one does not stop it. An entry of the Control Panel is no program."""
    with explorer('Two windows', 'start.bat') as names:
        inner = os.path.join(WORK, 'Two windows', 'The other one'); os.mkdir(inner); open(os.path.join(inner, 'words.txt'), 'w').close(); names.person.end(); end('Notepad')
        os.startfile(inner); os.startfile('shell:::{21EC2020-3AEA-1069-A2DD-08002B30309D}'); time.sleep(4); names.person = Person(maximized=True); code, out, _ = ui('Two windows', '--click', 'start.bat'); yield code, f'a click on the script: exit {code}: {out[-300:]}'
        code, out, _ = ui('explorer', '--right', 'words.txt', '--click', 'Open'); time.sleep(3); yield code or not shown('words.txt - Notepad'), f'the text: exit {code}: {out[-300:]}'; ui('words.txt - Notepad', '--close')
        code, out, _ = ui('All Control Panel Items', '--double', 'Keyboard'); time.sleep(3); yield code or not shown('Keyboard Properties'), f'the Control Panel: exit {code}: {out[-300:]}'
        for name in 'Keyboard Properties', 'All Control Panel Items': ui(name, '--close')


@contextlib.contextmanager
def forms(left=60):
    """The window "Net forms" of app_net.cs without the front. Gives a place in its picture, what it has heard, and a point of the screen."""
    from app_tests import net
    log = os.path.join(WORK, 'forms.txt'); open(log, 'w').close(); p = subprocess.Popen([net(), log, 'forms'], creationflags=HIDE); end = time.time() + 20
    heard = lambda: dict(json.loads(line) for line in open(log, encoding='utf-8').read().splitlines())
    while 'ready' not in heard() and time.time() < end: time.sleep(.05)
    h = heard()['ready']; u.SetWindowPos(w.HWND(h), None, left, 60, 0, 0, 0x15); time.sleep(.3)
    def on_screen(x, y): at = w.POINT(x, y); u.ClientToScreen(w.HWND(h), ctypes.byref(at)); return at.x, at.y
    def place(x, y): r = w.RECT(); u.GetWindowRect(w.HWND(h), ctypes.byref(r)); at = on_screen(x, y); return f'{at[0] - r.left},{at[1] - r.top}'
    try: yield place, heard, on_screen
    finally: p.kill(); p.wait()


@contextlib.contextmanager
def moving():
    """The user moves the mouse a little to and fro, where it is."""
    go, there = [True], Person.pointer(); hand = threading.Thread(target=lambda: [(u.mouse_event(1, 9 - n % 2 * 18, 0, 0, 0), time.sleep(.004)) for n, _ in enumerate(iter(lambda: go[0], False))], daemon=True); hand.start()
    try: yield
    finally: go[0] = False; hand.join(); u.SetCursorPos(*there)


@case
def drags():
    """A drag in an app while the user types and moves the mouse. A drag and drop of Windows that it begins never drops, and the user keeps the mouse and each letter."""
    with forms() as (at, heard, _):
        person = Person(maximized=True)
        with moving():
            code, out, _ = ui('Net forms', '--look', '--drag', at(60, 275), at(150, 325)); yield code or heard().get('thing') != '110,110', f'a drawing: exit {code}, {heard()}: {out[-400:]}'
            for n in range(12):
                code, out, _ = ui('Net forms', '--look', '--drag', at(140, 225), at(150, 325)); told = heard(); yield code != 1 or told.get('carry') != 'None' or 'dropped' in told or 'it got Esc and has ended' not in out, f'a drag and drop, {n}: exit {code}, {told}: {out[-400:]}'
        wrong = person.end(); yield [line for line in wrong if 'the mouse went' not in line], wrong


@case
def drags_under_the_mouse():
    """The user moves the mouse over the program of the drag: it waits, and is refused. While the mouse rests there it works, and nothing drops at the cursor."""
    with forms(left=u.GetSystemMetrics(0) - 300) as (at, heard, on_screen):
        person = Person(); u.SetCursorPos(*on_screen(30, 330)); time.sleep(.3); over = u.WindowFromPoint(w.POINT(*Person.pointer())); yield text(u.GetClassNameW, over) == text(u.GetClassNameW, person.h), 'the window of the user covers the place'
        with moving(): code, out, _ = ui('Net forms', '--look', '--drag', at(60, 275), at(150, 325)); yield code != 1 or 'the user moves the mouse over this program' not in out or 'thing' in heard(), f'the mouse moves there: exit {code}, {heard()}: {out[-400:]}'
        for n in range(5):
            code, out, _ = ui('Net forms', '--look', '--drag', at(140, 225), at(150, 325)); told = heard(); yield code != 1 or told.get('carry') != 'None' or 'dropped' in told, f'a drag and drop, {n}: exit {code}, {told}: {out[-400:]}'
        code, out, _ = ui('Net forms', '--look', '--drag', at(60, 275), at(150, 325)); yield code or heard().get('thing') != '110,110', f'the mouse rests there: exit {code}, {heard()}: {out[-400:]}'; person.end()


@case
def drags_when_the_mouse_comes():
    """The mouse of the user begins to move over the program at the press. Whatever becomes of the drag and drop then, the output does not say that nothing was dropped."""
    with forms(left=u.GetSystemMetrics(0) - 300) as (at, heard, on_screen):
        person = Person(); u.SetCursorPos(*on_screen(30, 330)); time.sleep(.3)
        def hand(go):
            while go and 'down' not in heard(): time.sleep(.001)
            with moving():
                while go: time.sleep(.01)
        for n in range(8):
            open(os.path.join(WORK, 'forms.txt'), 'w').close(); go = [True]; user = threading.Thread(target=hand, args=(go,), daemon=True); user.start()
            try: code, out, _ = ui('Net forms', '--look', '--drag', at(140, 225), at(150, 325))
            finally: go.clear(); user.join()
            told = heard(); yield code != 1 or 'nothing was dropped' in out or 'down' not in told or 'look' not in out.split('FAILED')[-1], f'{n}: exit {code}, {told}: {out[-400:]}'
        person.end()


@case
def drags_in_two_programs():
    """A window whose inner part belongs to another program, as in a store app: the mouse of the user over it counts too."""
    from app_tests import T
    logs, left, end = [os.path.join(WORK, name + '.txt') for name in ('Outer', 'Inner')], u.GetSystemMetrics(0) - 400, time.time() + 20
    heard = lambda log: dict(json.loads(line) for line in open(log, encoding='utf-8'))
    for log in logs: open(log, 'w').close()
    both = [subprocess.Popen([sys.executable, os.path.join(T, 'app_window.py'), log, 'small', '60', name, 'AppTest', '60', '60', '700', '500'], creationflags=HIDE) for log, name in zip(logs, ('Outer', 'Inner'))]
    while not all('ready' in heard(log) for log in logs) and time.time() < end: time.sleep(.05)
    outer, inner = [heard(log)['ready'] for log in logs]
    u.SetWindowLongW(w.HWND(inner), -16, 0x50000000); u.SetParent(w.HWND(inner), w.HWND(outer)); u.SetWindowPos(w.HWND(inner), None, 0, 200, 600, 240, 0x34); u.SetWindowPos(w.HWND(outer), None, left, 60, 0, 0, 0x15); time.sleep(.5)
    person = Person(); r = w.RECT(); u.GetWindowRect(w.HWND(inner), ctypes.byref(r)); u.SetCursorPos(r.left + 205, r.top + 100); time.sleep(.3); start, to = f'{r.left - left + 200},{r.top - 60 + 200}', f'{r.left - left + 300},{r.top - 60 + 210}'
    yield u.WindowFromPoint(w.POINT(*Person.pointer())) != inner, 'the user has the mouse somewhere else'
    with moving(): code, out, _ = ui('Outer', '--look', '--drag', start, to); yield code != 1 or 'the user moves the mouse over this program' not in out or 'down' in heard(logs[1]), f'the mouse moves there: exit {code}, {heard(logs[1])}: {out[-400:]}'
    code, out, _ = ui('Outer', '--look', '--drag', start, to); yield 'down' not in heard(logs[1]), f'the mouse rests there: exit {code}, {heard(logs[1])}: {out[-400:]}'; person.end()
    for p in both: p.kill(); p.wait()


@case
def drags_no_file():
    """File Explorer begins a drag and drop of Windows for a file, so that is refused before the press."""
    with explorer('Dragged files', 'one.txt', 'two.txt') as names:
        code, out, _ = ui('Dragged files', '--drag', 'one.txt', 'two.txt'); yield code != 1 or 'so nothing was dragged' not in out or names() != ['one.txt', 'two.txt'], f'exit {code}, {names()}: {out[-400:]}'


@case
def hidden_endings():
    """Windows hides the endings of file names, and Explorer puts the hidden one behind each new name: a name with an ending is refused, and the output never claims more than Explorer shows."""
    with explorer('Hidden endings', 'one.txt', 'two.txt', 'plain', shown=False) as names:
        for steps in ['--set', 'one', 'new.txt'], ['--set', 'one > Name', 'new.PDF'], ['--click', 'one', '--click', 'Rename', '--set', 'Edit "one"', 'new.txt']:
            code, out, _ = ui('Hidden endings', *steps); yield code != 1 or 'Windows hides' not in out or 'set the name' in out or names() != ['one.txt', 'plain', 'two.txt'], f'{steps}: exit {code}, {names()}: {out[-400:]}'
        for old, new, real in ('one', 'new', 'new.txt'), ('two', 'two.v2', 'two.v2.txt'), ('plain', 'plainer', 'plainer'):
            code, out, _ = ui('Hidden endings', '--set', old, new); yield code or real not in names() or f'set the name of the file to "{new}"' not in out or 'File Explorer shows' not in out, f'{old} to {new}: exit {code}, {names()}: {out[-400:]}'
    with explorer('Shown endings', 'one.txt') as names:
        code, out, _ = ui('Shown endings', '--set', 'one.txt', 'new.txt'); yield code or names() != ['new.txt'] or 'hides' in out, f'endings are shown again: exit {code}, {names()}: {out[-400:]}'


@case
def another_field_is_open():
    """A field for a new name is open on one file, and the step names another one: the open field never gets that name."""
    with explorer('Open field', 'one.txt', 'two.txt', 'three.txt') as names:
        for old, new in ('one.txt', 'new.txt'), ('three.txt', 'newer.txt'):
            code, out, _ = ui('Open field', '--click', 'two.txt', '--click', 'Rename'); yield code, f'the field of two.txt: exit {code}: {out[-300:]}'
            code, out, _ = ui('Open field', '--set', old, new); done = old not in names() and new in names(); yield 'two.txt' not in names() or done != (not code) or (old in names()) == done, f'{old} to {new}: exit {code}, {names()}: {out[-400:]}'
        ui('Open field', '--click', 'two.txt', '--click', 'Rename'); code, out, _ = ui('Open field', '--set', 'two.txt', 'mine.txt'); yield code or 'mine.txt' not in names() or 'two.txt' in names(), f'the open field of the same file: exit {code}, {names()}: {out[-400:]}'


def shut_the_field(name, text_in_it, go):
    """Closes the field for a new name without the name as soon as this text stands in it, as Explorer does when the field loses the focus."""
    field = w.WCHAR * 300; Each = ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def look(h, _):
        if text(u.GetClassNameW, h) == 'Edit' and u.IsWindowVisible(w.HWND(h)):
            words = field(); u.SendMessageW(w.HWND(h), 13, 300, words)
            if words.value == text_in_it: u.SendMessageW(w.HWND(h), 0x100, 27, 1)
        return True
    each, top = Each(look), next(h for h in windows_of('CabinetWClass') if name in text(u.GetWindowTextW, h))
    while go[0]: u.EnumChildWindows(w.HWND(top), each, 0)


def windows_of(name):
    found, Each = [], ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM); u.EnumWindows(Each(lambda h, _: found.append(h) or True), 0); return [h for h in found if text(u.GetClassNameW, h) == name]


@case
def a_taken_name():
    """Another file has the new name already, so its row is no proof, also when the field closes and no question comes. New capitals are no taken name."""
    with explorer('Taken names', 'one.txt', 'taken.txt', 'two.txt') as names:
        for new in 'taken.txt', 'TAKEN.txt', 'taken.txt':
            code, out, _ = ui('Taken names', '--set', 'one.txt', new); yield code != 1 or 'already a file with the same name' not in out or 'set the name' in out, f'{new}: exit {code}, {names()}: {out[-400:]}'
            code, out, _ = ui('Taken names', '--click', 'No'); yield code, f'the answer to {new}: exit {code}: {out[-300:]}'
        for steps in ['--set', 'one.txt', 'taken.txt'], ['--click', 'one.txt', '--click', 'Rename', '--set', 'Edit "one.txt"', 'taken.txt']:
            go = [True]; hand = threading.Thread(target=shut_the_field, args=('Taken names', 'taken.txt', go), daemon=True); hand.start()
            code, out, _ = ui('Taken names', *steps); go[0] = False; hand.join(); yield code != 1 or 'set the name' in out or 'one.txt' not in names(), f'the field closes, {steps}: exit {code}, {names()}: {out[-400:]}'
            if 'has opened' in out: ui('Taken names', '--click', 'No')
        for old, new in ('one.txt', 'One.txt'), ('One.txt', 'One.txt'), ('two.txt', 'free.txt'):
            code, out, _ = ui('Taken names', '--set', old, new); yield code or new not in names() or f'set the name of the file to "{new}"' not in out, f'{old} to {new}: exit {code}, {names()}: {out[-400:]}'


@case
def from_the_desktop():
    """From the desktop Windows lets a new window take the front. When nobody is there, the job goes on in it, and while somebody types there, no app starts."""
    end('CalculatorApp'); desktop(); time.sleep(11); code, out, took = ui('--start', 'Calculator'); yield code or took > 12, f'the first run: exit {code} after {took:.1f} s: {out[-400:]}'
    code, out, _ = ui('Calculator', '--click', 'Seven', '--list'); yield code or not re.search('Display is 7', out), f'the second run: exit {code}: {out[-400:]}'; end('CalculatorApp')
    desktop(); time.sleep(1.5); ui('edge', '--open', R.BASE + 'events.html', more=profile('edge')); R.LOG.clear(); time.sleep(1); code, out, _ = ui('edge', '--open', R.BASE + 'hard.html?case=desk', '--set', 'Full name', 'Ada', '--click', 'Send form', more=profile('edge'))
    yield code or (told('desk').get('sent') or {}).get('name') != 'Ada', f'the second run in Edge: exit {code}: {out[-400:]}'; ui('--close', more=profile('edge'))
    desktop(); go = [True]; hand = threading.Thread(target=lambda: [(u.keybd_event(0x87, 0, 0, 0), u.keybd_event(0x87, 0, 2, 0), time.sleep(.2)) for _ in iter(lambda: go[0], False)], daemon=True); hand.start()  # F24 does nothing anywhere
    code, out, took = ui('--start', 'Calculator'); go[0] = False; hand.join(); yield code != 1 or 'the user is working on the desktop' not in out or subprocess.run(['tasklist', '/fi', 'imagename eq CalculatorApp.exe'], capture_output=True, text=True).stdout.count('CalculatorApp'), f'while somebody types: exit {code} after {took:.1f} s: {out[-400:]}'


if __name__ == '__main__':
    if len(sys.argv) < 3 or sys.argv[1] != '--real': sys.exit('python real_tests.py --real OFFHANDY.EXE [CASE...]     only on a test machine: it takes the front window and the keyboard')
    shutil.rmtree(WORK, ignore_errors=True); R.copy('home', program=sys.argv[2]); wanted, bad = sys.argv[3:] or list(CASES), 0
    for name in wanted:
        start = time.time()
        try: wrong = [words for is_wrong, words in CASES[name]() if is_wrong]
        except Exception as error: wrong = [f'{type(error).__name__}: {error}']
        bad += bool(wrong); print(f'{"FAIL" if wrong else "PASS"} {name} {time.time() - start:.0f} s' + ''.join('\n     > ' + line for line in wrong), flush=True)
    for name in 'offhandy', 'chrome', 'msedge': subprocess.run(['powershell', '-NoProfile', '-Command', f"Get-CimInstance Win32_Process -Filter \"Name like '{name}%'\" | Where-Object {{ $_.CommandLine -and $_.CommandLine.Contains('{WORK}') }} | ForEach-Object {{ Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }}"], creationflags=HIDE)
    print(f'{len(wanted) - bad} passed, {bad} failed'); sys.exit(bad)
