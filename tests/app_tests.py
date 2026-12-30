# python app_tests.py --hidden OFFHANDY.EXE [CASE...]     tests a built offhandy.exe on windows of apps
# The windows are its own: classic controls (app_window.py), Windows Forms and WPF (app_forms.ps1), and pages of web/ in a Chrome with
# a test profile that counts as an app, and in an Edge with one. All of it is on a Windows desktop of its own that no monitor shows. A tripwire lies in the
# engine and in each window: SendInput, SetForegroundWindow, AttachThreadInput, SetCursorPos and BlockInput do nothing there but count.
import _winapi, contextlib, ctypes, hidden, itertools, json, msvcrt, os, re, shutil, socket, subprocess, sys, tempfile, threading, time
from ctypes import wintypes as w
os.environ.setdefault('OFFHANDY_TEST_FOLDER', os.path.join(tempfile.gettempdir(), 'offhandy-app-tests'))
import web_tests as R
from web_tests import HIDE, T, WORK, text, u
k = ctypes.WinDLL('kernel32', use_last_error=True); k.GetModuleHandleW.restype = k.GetProcAddress.restype = k.OpenProcess.restype = ctypes.c_void_p; k.GetProcAddress.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
k.VirtualProtectEx.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, w.DWORD, ctypes.c_void_p]
own_page = lambda self, path, other=R.Web.translate_path: os.path.join(T, 'app_page.html') if path.startswith('/app_page.html') else other(self, path); R.Web.translate_path = own_page
for f in k.ReadProcessMemory, k.WriteProcessMemory: f.argtypes = [ctypes.c_void_p] * 3 + [ctypes.c_size_t, ctypes.c_void_p]
PROF = os.path.join(WORK, 'appprofile')
THEIRS = os.environ.get('OFFHANDY_TEST_BROWSER', 'chrome')  # what stands for the user's own Chrome in the cases of chrome
EPROF = os.path.join(os.environ['LOCALAPPDATA'], hidden.own_name('edge', WORK))  # where Windows shows packaged apps, and what they start, a private copy of what they write
ENGINE, WIRES, SHELL, LOGS = [None], [], [], itertools.count()


class Wire:
    """Counts the calls of a process that would take the front, the keyboard or the mouse, and stops them."""
    NAMES = 'NtUserSendInput NtUserSetForegroundWindow NtUserAttachThreadInput NtUserSetCursorPos NtUserBlockInput'.split()
    def __init__(self, pid, who):
        self.pid, self.h, self.who, self.names = pid, ctypes.c_void_p(k.OpenProcess(0x38, False, pid)), who, self.NAMES; old = w.DWORD(); WIRES.append(self)
        for name in self.names:  # lock inc [count]; xor eax,eax; ret. A program that has just started can need a moment until Windows has loaded win32u there
            at = self.at(name); assert wait(lambda: k.VirtualProtectEx(self.h, at, 16, 0x40, ctypes.byref(old))) and k.WriteProcessMemory(self.h, at, b'\xf0\xff\x05\x05\0\0\0\x31\xc0\xc3' + bytes(6), 16, None), f'no tripwire in {who}'
    @staticmethod
    def at(name): return k.GetProcAddress(k.GetModuleHandleW('win32u'), name.encode()) or k.GetProcAddress(k.GetModuleHandleW('user32'), name[6:].encode())  # Windows 10 has some only in user32
    def calls(self):
        out = {}
        for name in self.names:
            n = w.DWORD(); k.ReadProcessMemory(self.h, self.at(name) + 12, ctypes.byref(n), 4, None)
            if n.value: out[f'{self.who}: {name}'] = n.value
        return out


CLICKS = [0]  # the steps so far that can click
def calls(): return {'clicks': CLICKS[0], **{name: n for wire in WIRES for name, n in wire.calls().items()}}
def alarms(before):
    """The calls since then. Chromium itself asks for the front once at each click of the mouse; Windows refuses that while the user is active, else watch.rs gives the front back."""
    now = {key: n - before.get(key, 0) for key, n in calls().items() if n != before.get(key, 0)}; clicks = now.pop('clicks', 0)
    return {key: n for key, n in now.items() if key not in ('chrome: NtUserSetForegroundWindow', 'edge: NtUserSetForegroundWindow') or n > clicks}


def pid_of(h): pid = w.DWORD(); u.GetWindowThreadProcessId(w.HWND(h), ctypes.byref(pid)); return pid.value


def wait(test, seconds=20):
    end = time.time() + seconds
    while time.time() < end:
        if found := test(): return found
        time.sleep(.02)
    return test()


def window(title):
    return next((h for h in R.all_windows() if u.IsWindowVisible(w.HWND(h)) and text(u.GetWindowTextW, h) == title), None)


def net(name='app_net', *options):
    """The program of app_net.cs or of another file, made with the compiler that is a part of Windows."""
    exe, source, lib = os.path.join(WORK, name + '.exe'), os.path.join(T, name + '.cs'), os.path.join(os.environ['SystemRoot'], r'Microsoft.NET\Framework64\v4.0.30319')
    if not os.path.exists(exe) or os.path.getmtime(exe) < os.path.getmtime(source):
        parts = [f'/reference:{lib}\\WPF\\{name}.dll' for name in ('PresentationCore', 'PresentationFramework', 'WindowsBase', 'UIAutomationProvider', 'UIAutomationTypes')]
        done = subprocess.run([lib + r'\csc.exe', '/nologo', '/target:winexe', '/out:' + exe, '/reference:System.Xaml.dll', *parts, *options, source], capture_output=True, text=True, creationflags=HIDE); assert not done.returncode, done.stdout
    return exe


def cursor(pid):
    """GetCursorPos answers in this process, as on the desktop of a user. On one that no monitor shows it fails, and then WPF opens no menu."""
    h, at, old = ctypes.c_void_p(k.OpenProcess(0x38, False, pid)), k.GetProcAddress(k.GetModuleHandleW('user32'), b'GetCursorPos'), w.DWORD()  # mov qword [rcx], 0; mov eax, 1; ret
    assert k.VirtualProtectEx(h, at, 16, 0x40, ctypes.byref(old)) and k.WriteProcessMemory(h, at, b'\x48\xc7\x01' + bytes(4) + b'\xb8\x01\0\0\0\xc3', 13, None), 'no cursor position'


class Program:
    """One of the test windows. heard() is what the program has noticed."""
    def __init__(self, kind, *more, at=None):
        self.log = os.path.join(WORK, f'heard{next(LOGS)}.txt'); open(self.log, 'w').close(); script = {'forms': 'app_forms.ps1', 'qt': 'app_qt.ps1'}.get(kind)
        line = [sys.executable, os.path.join(T, 'app_window.py'), self.log, kind, *map(str, more)] if not script else ['powershell', '-NoProfile', '-STA', '-ExecutionPolicy', 'RemoteSigned', '-File', os.path.join(T, script), '-Log', self.log, *more]
        if kind.startswith('net '): line = [at or net(), self.log, *kind.split()[1:], *more]
        self.p = subprocess.Popen(line, creationflags=HIDE); assert wait(lambda: 'ready' in self.heard(), 40), 'the test window did not start'
        self.h = window('Wpf test') if kind == 'forms' else self.heard()['ready']; self.wire = Wire(pid_of(self.h), kind); time.sleep(.1)
        if kind.startswith('net wpf'): cursor(self.wire.pid)
    def all(self): return [json.loads(line) for line in open(self.log, encoding='utf-8-sig').read().splitlines() if line]
    def heard(self): return dict(self.all())
    def rect(self): r = w.RECT(); u.GetWindowRect(w.HWND(self.h), ctypes.byref(r)); return r.left, r.top, r.right, r.bottom
    def post(self, message, a=0): u.PostMessageW(w.HWND(self.h), message, a, 0)
    def end(self): k.TerminateProcess(ctypes.c_void_p(k.OpenProcess(1, False, self.wire.pid)), 1); self.p.wait(); WIRES.remove(self.wire)  # Popen has only the starter of a Python environment


def chrome_ended():
    """Waits until the Chrome whose windows have closed has ended. Until then it takes no page: a Chrome that starts beside it finds its profile in use and ends."""
    wait(lambda: not R.chrome_windows(), 5); return wait(lambda: not list(R.chromes(PROF)), 30)


FLAGS = []  # more switches for that Chrome


class Page:
    """A page of web/ in a Chrome window without a tab bar, or with one as the windows of the user have."""
    key = r'SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths' + '\\' + {'edge': 'msedge'}.get(THEIRS, THEIRS) + '.exe'
    try: exe = R.winreg.QueryValue(R.winreg.HKEY_LOCAL_MACHINE, key)
    except OSError: exe = R.winreg.QueryValue(R.winreg.HKEY_CURRENT_USER, key)  # installed for this user only
    def __init__(self, page, case, title, query='', bar=False, keep=False):
        R.LOG.clear(); self.case, self.title = case, title; url = f'{R.BASE}{page}?case={case}{query}'; before = R.chrome_windows()
        if not before: chrome_ended()
        info = subprocess.STARTUPINFO(); info.dwFlags, info.wShowWindow = 1, 4
        def start(*page): subprocess.Popen([self.exe, '--user-data-dir=' + PROF, hidden.NO_GPU, '--no-first-run', '--no-default-browser-check', '--disable-sync', '--lang=en-US', '--window-size=1100,900', '--window-position=100,60', *FLAGS, *page], startupinfo=info)
        if keep and not before: start('--app=' + R.BASE + 'keeper.html'); before = wait(R.chrome_windows)  # stays open, so that the next case meets a running Chrome
        start(*(['--new-window', url] if bar else ['--app=' + url]))
        if not wait(lambda: 'load' in self.heard() and R.chrome_windows() - before):
            for process, _, line in R.programs(0x1001):  # its window can still come, and then the next cases would find two
                if PROF in line: k.TerminateProcess(process, 1)
            WIRES[:] = [wire for wire in WIRES if wire.who != 'chrome']; raise AssertionError('the page did not load')
        self.h = (R.chrome_windows() - before).pop(); time.sleep(.3); pid = pid_of(self.h)
        if not any(wire.pid == pid for wire in WIRES): Wire(pid, 'chrome')
    def heard(self): return {e['k']: e['v'] for e in sorted((e for e in list(R.LOG) if e['c'] == self.case), key=lambda e: e['n'])}
    def end(self): u.PostMessageW(w.HWND(self.h), 0x10, 0, 0); wait(lambda: not u.IsWindow(w.HWND(self.h)), 3)


def ui(*steps, secs=60, more=(), session='app-test', **env):
    """Runs the tool. Returns the exit code, the output and the milliseconds."""
    CLICKS[0] += sum(s in ('--click', '--tap', '--type', '--enter', '--set', '--key', '--open', '--close', '--right') for s in steps) + 2 * steps.count('--double')
    env = dict(os.environ, CLAUDE_CODE_SESSION_ID=session, OFFHANDY_CHROME_ARGS=json.dumps([hidden.NO_GPU, '--offhandy-hidden', *more]), **env); t = time.perf_counter()
    try: r = subprocess.run([R.exe(), *steps], capture_output=True, text=True, encoding='utf-8', errors='replace', env=env, timeout=secs, creationflags=HIDE); code, out = r.returncode, r.stdout + r.stderr
    except subprocess.TimeoutExpired as e: code, out = 'timeout', (e.stdout or '') + (e.stderr or '')
    return code, out, round(1000 * (time.perf_counter() - t))


class Run(threading.Thread):
    """The same beside the test. result() waits for the end."""
    def __init__(self, *steps, **more): super().__init__(daemon=True); self.steps, self.more = steps, more; self.start()
    def run(self): self.out = ui(*self.steps, **self.more)
    def result(self): self.join(); return self.out


CASES = {}
def case(name, kind, steps, want=None, code=0, out=(), never=(), lacks=()):
    """want: what the program must have heard. never: what it must not hear. lacks: what the output must not have."""
    CASES[name] = dict(kind=kind, steps=steps, want=want or {}, code=code, out=out, never=never, lacks=lacks)


C, F, W = 'Classic test', 'Forms test', 'Wpf test'
case('list', 'classic', [C], out='''Button "Apply"; Button "Remove" after "Apply"; Button "Locked" (disabled); CheckBox "Enable cap" = Off; RadioButton "Quiet"; Edit "User name"; Edit "Secret" = (password); Document "Notes" = "old"; ComboBox "Quality"
List "Color"; ListItem "Blue"; Slider "Limit" = 14 (0 to 100); TabItem "Basic" = selected; TabItem "Expert"; ListItem "second.txt"; MenuItem "Send"; TreeItem "Folder" = closed; Menu "File": "New entry", "Save copy"; MenuItem "About"'''.replace('Document', 'Document' if sys.getwindowsversion().build >= 22000 else 'Edit').replace('\n', '; ').split('; '))  # Windows 10 calls it Edit
case('by_program', 'classic', ['python', '--list', 'cap'], out=['Enable cap'])
case('by_program_in_words', 'classic', ['Test Python', '--list', 'cap'], out=['Enable cap'])
case('classic', 'classic', [C, '--click', 'Apply', '--click', 'Enable cap', '--set', 'User name', 'Ada Lovelace', '--set', 'Edit "Proxy"', 'abc', '--set', 'Limit', '50', '--set', 'Quality', 'High', '--set', 'Size', 'Large', '--set', 'Loud', 'on', '--click', 'Green', '--click', 'second.txt', '--click', 'Folder', '--click', 'Expert', '--click', 'About', '--click', 'Send'],
     {'Apply': 0, 'Enable cap': 1, 'User name': 'Ada Lovelace', 'User name taken': 'Ada Lovelace', 'Proxy': 'abc', 'Limit': 135, 'Quality': 2, 'Size': 1, 'Loud': 1, 'Color': 1, 'Files': 1, 'Tree': 1, 'Pages': 1, 'menu': 952}, never=['Proxy box'],
     out=['clicked Button "Apply"', 'clicked CheckBox "Enable cap" = Off', 'set Edit "User name" = "Ada Lovelace", was empty', 'clicked MenuItem "Send"|clicked "Send" in the menu|clicked Button "Send"'])
case('click_submenu', 'classic', [C, '--click', 'File'], never=['menu'], out=['the menu "File" has "New entry", "Save copy"'])
case('click_menu_doubt', 'classic', [C, '--click', 'File > Save copy'], {'menu': 902}, out=['in the menu; no window of the program has changed since then'])
case('click_menu_wrong', 'classic', [C, '--click', 'File > Save it'], code=1, never=['menu'], out=['the menu "File" has no entry "Save it"'])
case('list_menu', 'classic', [C, '--list', 'save'], out=['Menu "File": "New entry", "Save copy"'], never=['menu'])
case('same_name', 'classic', [C, '--click', 'Remove'], code=1, out=['2 controls match "Remove"'], never=['Remove1', 'Remove2'])
case('second', 'classic', [C, '--click', 'Remove#2'], {'Remove2': 0}, never=['Remove1'])
case('number', 'classic', [C, '--list', 'Remove', '--click', '@{Remove 2}'], {'Remove2': 0}, never=['Remove1'])
case('printed_name', 'classic', [C, '--set', 'Edit "User name"', 'Ada', '--set', '"Notes"', 'new', '--key', 'Edit "User name"', 'end', '--click', 'Button "Remove"#2'], {'User name': 'Ada', 'Notes taken': 'new', 'Remove2': 0}, never=['Remove1'])
case('printed_text', 'classic', [C, '--list', 'Edit "Proxy"', '--click', 'Late', '--wait', 'Button "The late text"|Text "The late text"', '5'], out=['Edit "Proxy"', 'seen "Text \'The late text\'"'], lacks=['CheckBox "Proxy"'])
case('printed_menu', 'classic', [C, '--click', '"File > New entry"', '--click', '"File" > "Save copy"', '--click', 'MenuItem "About"'], {'menu': 903}, out=['clicked "File > New entry" in the menu', 'clicked "File > Save copy" in the menu'])
case('no_window', 'classic', ['No such window', '--click', 'Apply'], code=1, out=['no open window matches "No such window". The open windows are:', 'python: "Classic test"'], never=['Apply'])
case('set_long', 'classic', [C, '--set', 'Notes', 'Many words. ' * 300], {'Notes taken': 'Many words. ' * 300})
case('type_text', 'classic', [C, '--type', 'User name', 'Grace'], {'User name': 'Grace'})
case('set_check_same', 'classic', [C, '--set', 'Enable cap', 'off'], never=['Enable cap'], out=['was Off'])
case('set_slider_word', 'classic', [C, '--set', 'Limit', 'much'], code=1, never=['Limit'], out=['"Limit" takes a number, not "much"'])
case('set_check_word', 'classic', [C, '--set', 'Enable cap', 'maybe'], code=1, never=['Enable cap'], out=['"Enable cap" takes on or off, not "maybe"'])
case('set_radio_off', 'classic', [C, '--set', 'Loud', 'off'], code=1, never=['Loud'], out=['goes off only when another one'])
case('set_closes', 'classic', [C, '--set', 'Closes it', 'on'], {'closing': 1}, out=['its window has closed'])
case('type_beside_box', 'classic', [C, '--type', 'Proxy', 'abc'], {'Proxy': 'abc'}, never=['Proxy box'], out=['set Edit "Proxy"'])
case('set_list_wrong', 'classic', [C, '--set', 'Quality', 'Extreme'], code=1, never=['Quality', 'Quality list'], out=['"Quality" has no entry "Extreme". The entries are: "Low", "Medium", "High"'])
case('set_list_put_back', 'classic', [C, '--set', 'Quality', 'Medium'], {'Quality': 1}, code=1, out=['ComboBox "Quality" shows "Low" instead of "Medium"'], lacks=['has no entry'])  # the program puts the box back
case('set_combo_text', 'classic', [C, '--set', 'Size', 'Huge'], {'Size': 'Huge', 'Size taken': 'Huge'})
case('set_combo_opens', 'classic', [C, '--set', 'City', 'Rome'], {'City': 'Rome', 'City list': 'closed'}, out=['set ComboBox "City" = "Rome"'])
case('enter', 'classic', [C, '--enter', 'User name', 'Ada'], {'User name': 'Ada'})
case('keys', 'classic', [C, '--key', 'Notes', 'end backspace'], {'Notes': 'ol'}, out=['pressed end backspace in "Notes"'])
case('keys_entry', 'classic', [C, '--key', 'Red', 'down'], {'Color': 0})
case('keys_tab', 'classic', [C, '--key', 'Apply', 'tab space'], code=1, never=['Apply'], out=['the Tab key does not move the focus in this window', 'nothing was sent'])
case('keys_tab_page', 'classic', [C, '--key', 'page', 'tab space'], code=1, never=['Apply'], out=['nothing was sent|no key was sent'])
case('keys_function_window', 'classic', [C, '--key', 'page', 'f7'], {'key down': 118}, out=['pressed f7; the window looks the same as before'])
case('keys_function_more', 'classic', [C, '--key', 'page', 'f7 f8'], code=1, never=['key down'], out=['one by one f1 to f12'])
case('keys_none', 'classic', [C, '--key', 'Notes', ''], code=1, out=['names no key, so nothing was sent'])
case('keys_more_rows', 'classic', [C, '--key', 'second.txt', 'shift+down'], code=1, never=['Files'], out=['nothing was sent', '; --set ROW on adds a row to the chosen ones'])
case('list_kind', 'classic', [C, '--list', 'Slider', '--list', 'RadioButton ""', '--list', 'loud', '--list', 'Nonsense'], out=['Slider "Limit"', 'RadioButton "Quiet"', 'RadioButton "Loud"', 'no matching controls for "Nonsense"'], lacks=['no matching controls for "Slider"', 'no matching controls for "RadioButton'])
case('list_named', 'classic', [C, '--list', 'Color'], out=['List "Color"', 'ListItem "Blue"'], lacks=['Button "Apply"'])
case('keys_wrong', 'classic', [C, '--key', 'Notes', 'f13'], code=1, out=['FAILED: the keys are enter, space'])
case('password', 'classic', [C, '--set', 'Secret', 'x'], code=1, out=['REFUSED: this is a password field'], never=['Secret'])
case('password_type', 'classic', [C, '--type', 'Secret', 'x'], code=1, out=['REFUSED: this is a password field'], never=['Secret'])
case('close', 'classic', [C, '--close'], out=['closed "Classic test"'])
case('drag', 'classic', [C, '--drag', 'Limit', 'Late'], code=1, out=['"Limit" = 14 (0 to 100) is a value, so nothing was dragged; --set moves it'])
case('dialog', 'classic', [C, '--click', 'Ask', '--wait', 'Keep the changes', '5', '--click', 'Confirm'], {'Confirm': 1})
case('dialog_look', 'classic', [C, '--click', 'Ask', '--look'], out=['picture of the window: ', 'note: "A question" is open too, and not in this picture'])
case('late', 'classic', [C, '--click', 'Late', '--wait', 'The late text|!wrong', '5'], out=['seen "The late text"'])
case('wait_never', 'classic', [C, '--wait', 'Never shown', '1', '--click', 'Apply'], code=1, never=['Apply'], out=['The window shows now:', 'FAILED: none of "Never shown" within 1 s'])
case('wait_stop', 'classic', [C, '--wait', 'Never shown|!Notes', '5'], code=1, out=['STOPPED: the window shows "Notes"'])
case('wait_other_word', 'classic', [C, '--click', 'Late', '--wait', 'Emove|he late text', '5'], out=['seen "The late text" after ', ' ("the" for "he late text")'])
case('wait_old', 'classic', [C, '--click', 'Late', '--wait', 'The late text|!Notes', '5'], out=['seen "The late text"'])
case('wait_old_only', 'classic', [C, '--click', 'Apply', '--wait', 'Never shown|!Notes', '1'], code=1, out=['within 1 s. The text "Notes" was there already before the step'])
case('wait_new', 'classic', [C, '--click', 'Late', '--wait', 'Never shown|!The late text', '5'], code=1, out=['STOPPED: the window shows "The late text"'])
case('closes', 'classic', [C, '--click', 'Close the window', '--click', 'Apply'], {'closing': 1}, code=1, never=['Apply'], out=['no usable control "Apply"'])
case('closes_last', 'classic', [C, '--click', 'Close the window'], {'closing': 1}, out=['clicked Button "Close the window"'])
case('closes_wait', 'classic', [C, '--click', 'Close the window', '--wait', 'Notes', '5'], {'closing': 1}, code=1, out=['the window has closed. Open windows'])
case('hangs', 'classic', [C, '--click', 'Hang', '--set', 'User name', 'Ada'], {'hang': 1}, code=1, never=['User name'], out=['no answer from "Classic test"'])
case('read', 'classic', [C, '--read', 'Quality', '--read', ''], out=['Quality', 'Notes: old', 'Secret: (password)'])
case('look', 'classic', [C, '--look'], out=['picture of the window: '])
case('every', 'classic', [C, '--click', 'Late', '--wait', 'The late text', '.1', '--click', 'Enable cap', '--wait', 'Never', '.1', '--every', '1.2', '.07'], {'Enable cap': True}, code=1, out=['clicked Button "Late"', 'clicked CheckBox "Enable cap"', 'none of "Never" within 0.1 s', '(look '])  # each click only once
case('forms_list', 'forms', [F], out='''MenuItem "Refresh"; Button "Apply"; CheckBox "Enable cap" = Off; Slider "Limit" = 14 (percent); Edit "User name"; ComboBox "Quality" = "Low"; Edit "Secret" = (password); RadioButton "Loud"
ListItem "Green"; Edit "Count" = 10; TabItem "Basic" = selected; TabItem "Expert"; Button "Ask"'''.replace('\n', '; ').split('; '))
case('forms', 'forms', [F, '--click', 'Apply', '--set', 'Enable cap', 'on', '--set', 'User name', 'Ada', '--set', 'Quality', 'High', '--click', 'Loud', '--click', 'Green', '--click', 'Expert', '--set', 'Hidden option', 'on'],
     {'Apply': 1, 'Enable cap': True, 'User name taken': 'Ada', 'Quality': 'High', 'Radio': 'Loud', 'Color': 'Green', 'Page': 'Expert', 'Hidden option': True})
case('forms_password', 'forms', [F, '--set', 'Secret', 'x'], code=1, out=['REFUSED'], never=['Secret'])
case('forms_number', 'forms', [F, '--set', 'Count', '42'], {'Count': 42})
case('forms_slider', 'forms', [F, '--set', 'Limit', '50'], {'Limit': 135})
case('forms_menu', 'forms', [F, '--click', 'Refresh'], {'Refresh': 1})
case('forms_modal_look', 'forms', [F, '--click', 'Ask', '--look', '--click', 'Confirm'], {'Confirm': 1}, out=['picture of the dialog "A question"'])
case('wpf_list', 'forms', [W], out='''TabItem "General" = selected; Button "Apply"; CheckBox "Enable cap" = Off; Slider "Limit" = 60 (30 to 240); Edit "User name"; ComboBox "Quality" = "Low"; Edit "Secret" = (password)
RadioButton "Loud"; ListItem "Green"; TabItem "Advanced"'''.replace('\n', '; ').split('; '))
case('wpf', 'forms', [W, '--click', 'Apply', '--set', 'Enable cap', 'on', '--set', 'Limit', '100', '--set', 'User name', 'Ada', '--click', 'Loud', '--click', 'Green'], {'wpf Apply': 1, 'wpf Enable cap': True, 'wpf Limit': 100, 'wpf User name': 'Ada', 'wpf Radio': 'Loud', 'wpf Color': 'Green'})
case('wpf_combo', 'forms', [W, '--set', 'Quality', 'High'], {'wpf Quality': 'High'})
case('wpf_combo_part', 'forms', [W, '--set', 'Quality', 'Hig'], code=1, never=['wpf Quality'], out=['has no entry "Hig". The entries are: "Low", "Medium", "High"'])
case('wpf_tab', 'forms', [W, '--click', 'Advanced', '--set', 'Deep option', 'on'], {'wpf Deep option': True})
case('wpf_switch', 'forms', [W, '--click', 'Advanced', '--set', 'Night mode', 'on'], {'wpf Night mode': True}, out=['set Button "Night mode" = On, was Off'])
case('wpf_switch_field', 'forms', [W, '--click', 'Advanced', '--set', 'Night mode', '22:00', '--enter', 'Night mode', '21:00'], {'wpf Night from': '21:00'}, never=['wpf Night mode'], out=['set Edit "Night mode from" = "22:00"', 'pressed enter in "Night mode from"'])
case('wpf_keys', 'forms', [W, '--key', 'User name', 'end'], out=['pressed end in "User name"'])
case('wpf_page', 'forms', [W, '--click', 'Ask in WPF', '--look', '--type', 'page', 'abcd', '--key', 'page', 'backspace'], {'wpf Answer': 'abc'}, out=['picture of the dialog "A small dialog"', 'typed "abcd"'])
case('wpf_unready_box', 'net wpf small unready', ['Net wpf', '--set', 'Pause', '7 seconds'], {'wpf pause': '7 seconds'}, out=['set ComboBox "Pause" = "7 seconds"'])  # it refuses the first two uses
case('wpf_unready_button', 'net wpf small unready', ['Net wpf', '--click', 'Starts'], {'wpf asked Starts': 1}, code=1, out=['did not answer (0x80131509); look before you repeat'])  # its code can have failed half way
case('wpf_unready_changed', 'net wpf small unready', ['Net wpf', '--set', 'Breaks', '7 seconds'], {'wpf asked Breaks': 1}, code=1, out=['did not answer (0x80131509); look before you repeat'])  # the window has shown a change, so there is no second try
case('wpf_unready_row', 'net wpf small unready', ['Net wpf', '--click', 'Town 2'], {'wpf town': 'Town 2'}, code=1, out=['did not answer (0x80131509); look before you repeat'])  # the row is chosen, which WPF does not report, and then the code of the program has failed
case('wpf_unready_opener', 'net wpf small unready', ['Net wpf', '--click', 'Opens'], {'wpf asked Opens': 1}, code=1, out=['did not answer (0x80131509); look before you repeat'])
case('wpf_password', 'forms', [W, '--set', 'Secret', 'x'], code=1, out=['REFUSED'], never=['wpf Secret'])
H, M = 'Test hard page', 'Test more page'
# the cases of the website tests in a window that counts as an app; never one that asks for a file, because Windows would show its dialog
SAME = '''controlled_type time_type time_pick select_keys menu_tap slow_menu menu_open_click editor_replace
editor_set strict_tap once_tap disabled_wait disabled_tap sticky_header virtual_list second_same late_nowait spinner frame_real shadow_real big_page bad_option select_events select_same password password_focus by_id shade_click shade_set pseudo'''.split()
for name in [*SAME, 'whole_form']:
    c = R.CASES[name]; page = 'hard' if c['page'] == 'hard.html' else 'more'
    CASES['page_' + name] = dict(kind=page, steps=[H if page == 'hard' else M, *c['steps']], want=c['want'], code=c['code'], out=c['out'], never=c['never'], query=c['query'] + '&still' * (name not in ('late_nowait', 'spinner')), web=name)  # late texts would move what the other cases click
CASES['page_whole_form'].update(steps=[H, *('One line' if s == R.LINES else s for s in R.CASES['whole_form']['steps'][:-1])], want={**R.CASES['whole_form']['want'], 'editor': 'One line'})  # without --close, and here a line break is refused
CASES['page_time_type'].update(want={}, code=1, never=['time'], out=['so nothing was typed', '--enter "Post time"'])  # with a line break at the end
case('page_list', 'more', [M], out='''Document "Test more page" = "http; Hyperlink "Products" = "http; Text "Card A"; ComboBox "Shade"; List "Shades"; Button "Under a layer"; ComboBox "Plain size" = "Small"; Edit "Password" = (password); RadioButton "Red"
CheckBox "Styled box" = Off; Button "Bold text" = Off; Spinner "Amount" = 3; Slider "Own slider" = 4 (0 to 10); Edit "Long text"; Edit "only-id-field" after "Clickable words"; Document "Other site"; Button "Send order"'''.replace('\n', '; ').split('; '))
case('page_long_text', 'more', [M, '--type', 'Long text', 'Many words. ' * 300, '--list', 'Long text'], out=['Edit "Long text" = "' + 'Many words. ' * 299 + 'Many words."'])
case('page_gone', 'more', [M, *R.CASES['gone_text']['steps']], {'stored': 1}, out=['gone "Moving the files" after '])
case('page_hover', 'more', [M, '--hover', 'Products'], code=1, out=['works on websites only'])
case('page_read', 'more', [M, '--read', 'Card A'], out=['Drop box'])
case('page_look_click', 'more', [M, '--look', '--click', '60,240', '--read', 'Card'], out=['picture of the', 'clicked at 60,240'])
case('page_look_old', 'hard', [H, '--look', '--tap', 'Send form', '--click', '60,240'], code=1, out=['since the last --look']); CASES['page_look_old']['query'] = '&still'
case('page_click_text', 'more', [M, '--click', 'Clickable words'], {'div': 'clicked'}, out=['clicked Text "Clickable words"'])
case('page_part_of_text', 'more', [M, '--click', 'Card'], code=1, out=['no usable control "Card"'])
case('page_covered', 'more', [M, '--tap', 'Under a layer'], code=1, never=['under'], out=['covers Button "Under a layer"'])
case('page_type_page', 'more', [M, '--tap', 'Long text', '--type', 'page', 'some words'], {'long': 10})


A = 'Test app page'
own = lambda name, *steps, **more: case('own_' + name, 'app', [A, *steps], **more)
own('rows_moved', '--list', 'Delete', '--click', '@{Delete 1}', '--click', '@{Delete 2}', want={'deleted Row A': 1}, never=['deleted Row B', 'deleted Row C'], code=1, out=['any more: Button "Delete" after "Row C" stands in its place now']); CASES['own_rows_moved']['again'] = True
own('rows_moved_name', '--list', 'Delete', '--click', '@{Delete 1}', '--click', 'Delete', want={'deleted Row A': 1}, never=['deleted Row B', 'deleted Row C'], code=1, out=['2 controls match "Delete"', 'any more: Button "Delete" after "Row B" stands in its place now']); CASES['own_rows_moved_name']['again'] = True
own('rows_recycled', '--list', 'Cancel', '--click', 'Finish the first', '--click', '@{Cancel 1}', never=['cancelled Order 2'], code=1, out=['any more: Button "Cancel" after "Order 2" stands in its place now']); CASES['own_rows_recycled']['again'] = True
own('rows_kept', '--list', 'Remove', '--click', '@{Remove 1}', '--click', '@{Remove 2}', '--click', '@{Remove 3}', want={'removed Key A': 1, 'removed Key B': 1, 'removed Key C': 1})  # in the last row "Rename" is there only once by then
own('numbers_in_rows', '--click', 'Replace the third', '--list', 'Edit', '--click', 'Add a row', '--list', 'Pick', out=['Button "Pick" (41x: @'], never=['"Edit" (5x: @'])
own('row_link', '--click', 'Alice', want={'guest': 1}, never=['row'], out=['clicked Hyperlink "Alice"'])
own('line_break_editor', '--type', 'Message', 'Hi Anna,\n\nthe build is ready.', code=1, never=['sent'], out=['can only be the Enter key'])
own('line_break_area', '--type', 'Letter', 'Hi Anna,\n\nthe build is ready.', want={'letter': 'Hi Anna,\n\nthe build is ready.'}, never=['sent'])
own('line_break_end', '--type', 'Letter', 'one\ntwo\n', '--type', 'Message', 'three\n', code=1, want={'letter': 'one\ntwo\n'}, never=['sent'], out=['typed', 'so nothing was typed', '--enter "Message"', '--key "Message" enter'])
own('line_break_one_line', '--type', 'Search products', 'blue shoes\n', code=1, never=['searched', 'search'], out=['so nothing was typed', '--enter "Search products"'])
own('line_break_page', '--click', 'Search products', '--type', 'page', 'blue\rshoes', code=1, never=['searched', 'search'], out=['so nothing was typed'])
own('enter_field', '--enter', 'Search', 'blue shoes', want={'searched': 'blue shoes'}, never=['link'], out=['pressed enter in "Search products"|pressed enter in "Search"'])
own('enter_switch', '--enter', 'Night light', 'on', code=1, never=['light'], out=['the Enter key can turn "Night light" back, so nothing was done; use --set'])
own('enter_lost', '--enter', 'Town', 'Rotterdam', code=1, never=['town'], out=['shows "tterdam" instead of "Rotterdam"'])
own('type_lost', '--type', 'Digits only', 'abc', code=1, out=['shows "" after the typing'])
own('focus_password', '--type', 'Review', 'word ' * 60, code=1, want={'password': lambda n: n <= 10}, out=['the focus has left Edit "Review"'])
own('focus_password_slow', '--type', 'Slow review', 'word ' * 60, code=1, want={'password': lambda n: n <= 10}, out=['the focus has left Edit "Slow review"|takes no more letters'])
own('focus_password_page', '--click', 'Slow review', '--type', 'page', 'word ' * 60, code=1, want={'password': lambda n: n <= 10}, out=['the focus has left Edit "Slow review"|takes no more letters'])
own('focus_password_spaces', '--type', 'Busy review', 'word' + ' ' * 60 + 'word', code=1, want={'password': lambda n: n <= 10}, out=['the focus has left Edit "Busy review"'])
own('focus_password_short', '--click', 'Slow review', '--type', 'page', 'some words', code=1, want={'password': lambda n: n <= 10}, out=['does not show all of it|the focus has gone to a password field'])
own('focus_password_end', '--click', 'Busy review', '--type', 'page', 'some words', code=1, want={'password': lambda n: n <= 10}, out=['the focus has gone to a password field'])
own('dead_tab', '--click', 'Dead tab', '--click', 'After the tab', code=1, never=['after'], out=['is not selected and nothing has changed'])
own('quiet_tab', '--click', 'Quiet tab', '--click', 'After the tab', code=1, never=['after'], out=['was clicked, but it is not selected and nothing has changed'])  # the page reports a change that nobody sees
own('other_program', '--click', 'Write to us', code=1, out=['REFUSED: this link opens another program', 'x-offhandy-test:info'])
own('other_program_as_text', '--click', 'x-offhandy-test:own', code=1, out=['REFUSED: this link opens another program'])
own('key_page_password', '--click', 'Busy review', '--key', 'page', 'tab backspace', code=1, never=['password key'], out=['REFUSED: a password field has the focus after "tab", so "backspace" was not sent'])
own('key_password_slow', '--key', 'Slow review', 'tab backspace', code=1, never=['password key'], out=['REFUSED: a password field has the focus after "tab", so "backspace" was not sent'])
for key in 'space', 'down': own('key_password_' + key, '--key', 'Slow code', key + ' backspace', code=1, never=['password key'], out=[f'REFUSED: a password field has the focus after "{key}", so "backspace" was not sent'])
own('key_password_new', '--key', 'Slow code', 'enter backspace', code=1, never=['password key'], out=['REFUSED: a password field has the focus after "enter", so "backspace" was not sent']); CASES['own_key_password_new']['query'] = '&new=1'  # the password field is new in the page
own('other_program_by_key', '--key', 'After the tab', 'tab enter', code=1, out=['REFUSED: this link opens another program', 'x-offhandy-test:info'])
own('key_two_steps', '--key', 'Busy review', 'tab', '--key', 'page', 'backspace', code=1, never=['password key'], out=['REFUSED: a password field has the focus'])
own('key_tab_kept', '--key', 'Keeps the focus', 'tab backspace', code=1, never=['kept key'], out=['the focus has not moved', '"backspace" was not sent'])
own('key_tab_written', '--key', 'Writes tabs', 'tab tab tab', want={'tabs': 3})
own('first_letter_lost', '--type', 'Late field', 'hello', code=1, never=['late'], out=['so the rest was not typed'])
own('text_cut_off', '--type', 'Short note', 'Many words. ' * 80, code=1, out=['does not take the end of the text'])
own('quoted', '--set', 'Odd entries', 'Three', code=1, out=['The entries are: "One\\", \\"Two", "note: all is done"'.replace('\\"', "'")])
own('longer_name', '--click', 'Packages', '--click', 'Submit', want={'submit': 1}, never=['feedback'])
own('longer_name_only', '--click', 'Slow work', '--click', 'Submit', want={'feedback': 1})
own('own_number', '--click', 'Issue #2', code=1, never=['issue 1', 'issue 3'], out=['no usable control "Issue #2"'])
own('value_is_name', '--set', 'Title', 'Paris', want={'title': 'Paris'})
own('late_list_ignored', '--set', 'Team', 'North', code=1, lacks=['chose'])  # its list comes late and takes no click
own('sign_in_frame', '--click', 'Open the frame', '--set', 'E-mail', 'ada', '--set', 'Password', 'x', code=1, out=['set Edit "E-mail" = "ada"', 'REFUSED: this is a password field'])
own('late_number', '--list', 'Remove', '--click', 'Slow work', '--wait', 'Work done', '9', '--click', '@{Remove 2}', want={'removed Key B': 1}, never=['removed Key A'])


S = 'Test slow page'
case('page_phone', 'slow', [S, '--set', 'Phone', '202555014', '--type', 'Bracket phone', '2025550143'], out=['set Edit "Phone" = "20 255 50 14"', 'which shows "(202) 555-0143"'])
case('page_lost_sign', 'slow', [S, '--set', 'Loses the sign', '-12'], code=1, out=['shows "" after the typing of the first letter, so the rest was not typed'])
ASK = [S, '--click', 'Submit order', '--wait', 'Thank you|!required field', '3']
for name, answer, code, words in ('old', 'Thank+you', 0, 'seen "Thank you"'), ('second', '*+Required+fields', 1, 'STOPPED: the window shows "* Required fields"'):
    case('page_stop_' + name, 'slow', ASK, code=code, out=[words]); CASES['page_stop_' + name]['query'] = '&answer=' + answer


NF, NW = 'Net forms', 'Net wpf'  # lists, tables and trees. The rows of the WPF ones are made only when they come on the screen
def rows(name, *steps, **more): case('rows_' + name, 'net forms' if steps[0] == NF else 'net wpf', list(steps), **more)
rows('wpf', NW, out=['Header "Name" | "Owner" | "State"', 'DataItem "Project 1" | "Owner 1" | "done"', 'DataItem "Project 3" | "" | "done"', 'ListItem "Town 1"', 'TreeItem "East" = closed', 'the rows of a long list that are not on the screen'],
     lacks=['Button "Minimize"', 'MenuItem "System"', 'Text "_File"', 'Custom "Project 1"', 'Expander', 'DataItem "Row"'])
rows('wpf_far', NW, '--click', 'Project 150', want={'wpf row': 'Project 150'}, out=['clicked DataItem "Project 150" = selected | "" | "open"'], lacks=['+ DataItem', 'nothing on the page changed'])
rows('wpf_far_printed', NW, '--click', 'ListItem "Town 345"', want={'wpf town': 'Town 345'})
rows('wpf_cell_of_many', NW, '--click', 'Owner 4', code=1, never=['wpf row'], out=['rows match "Owner 4"', 'DataItem "Project 4" | "Owner 4" | "open"'])
rows('wpf_list_far', NW, '--list', 'Project 15', out=['DataItem "Project 15" | "" | "done"', 'DataItem "Project 150" | "" | "open"'])
rows('wpf_list_named', NW, '--list', 'List "Towns"', out=['List "Towns"', 'ListItem "Town 1"', 'the rows of a long list that are not on the screen'], lacks=['ListItem "Stop 1"', 'Button'])
rows('wpf_list_word', NW, '--list', 'Stop', out=['ListItem "Stop 60"'], lacks=['ListItem "Town 400"'])  # rows have the word too, so it is a search
case('rows_wpf_list_kind', 'net wpf small seat', [NW, '--list', 'Window'], out=['ListItem "Window seat"'], lacks=['Window "Net wpf"'])  # and all of a kind come only when no row has the word
case('rows_wpf_list_in_sight', 'net wpf pages', [NW, '--list', 'Press me'], never=['wpf moved', 'wpf tree moved'], out=['Button "Press me"'])  # a button in sight has the word, so no long list is looked through
rows('wpf_read_named', NW, '--read', 'Stops', code=1, out=['no text here has "Stops", but it is the name of List "Stops": --list "Stops" shows it'])
rows('forms_list_named', NF, '--list', 'People', out=['Header "Person" | "Town"', 'Custom "Person 80" | "Ghent"'], lacks=['ListItem "Cable drum"'])
rows('wpf_twins', NW, '--click', 'Copy', code=1, never=['wpf row'], out=['2 rows match "Copy"', '--click a row beside it first'])
rows('wpf_twin_in_sight', NW, '--click', 'Project 75', '--click', 'Copy', want={'wpf row': 'Copy'})
rows('wpf_two_lists', NW, '--click', 'Town 400', code=1, never=['wpf town', 'wpf stop'], out=['2 rows match "Town 400"'])
case('rows_wpf_two_lists_pages', 'net wpf pages', [NW, '--click', 'Town 400'], code=1, never=['wpf town', 'wpf stop'], out=['2 rows match "Town 400"|only a part of the long lists was looked through'])  # one of them does not hand out its entries, and going through it takes long on a busy PC
rows('wpf_other_list', NW, '--click', 'Town', want={'wpf row': 'Town'}, never=['wpf town'])  # longer names with it are in sight in another list
case('rows_wpf_part', 'net wpf small pages slow', [NW, '--click', 'Town 12'], code=1, never=['wpf town'], out=['only a part of the long lists was looked through', 'ListItem "Town 12"'])  # the time ends before the list does
case('rows_wpf_value', 'net wpf small pages short', [NW, '--click', 'Code of Town 10'], {'wpf town': 'Town 10'})  # the text of a cell, whose name is that of its column
case('rows_wpf_stuck', 'net wpf small pages stuck', [NW, '--click', 'Code of Town 4'], code=1, never=['wpf town'], out=['only a part of the long lists was looked through', 'use its whole name', 'ListItem "Town 4"'])  # the list stops before its end, and the rest can have a second one
case('rows_wpf_stuck_two_in_sight', 'net wpf small pages stuck', [NW, '--click', 'of Town 900'], code=1, never=['wpf town'], out=['only a part of the long lists was looked through', 'use its whole name', 'ListItem "Copy of Town 900"'])  # one has it in its name, the other only in a cell, which the faster search after the look does not see
case('rows_wpf_silent', 'net wpf small pages silent', [NW, '--click', 'Code of Town 200'], code=1, never=['wpf town'], out=['no answer from', 'only a part of the long lists was looked through', 'ListItem "Town 200"'])  # it does not answer while the step wants to go through its list
case('rows_wpf_stuck_way_out', 'net wpf small pages stuck', [NW, '--key', 'Towns', 'end', '--click', 'Town 500'], {'wpf town': 'Town 500'})  # what the refusal advises: scroll to the row, then its whole name
rows('wpf_open', NW, '--set', 'East', 'open', '--click', 'East shelf', want={'wpf open': 'East'}, out=['set TreeItem "East" = open, was closed'])
case('rows_wpf_open_far', 'net wpf pages', [NW, '--set', 'west', 'open'], {'wpf open': 'West'}, out=['set TreeItem "West" = open, was closed'])  # the tree begins with entries that cannot open
case('rows_wpf_no_entry', 'net wpf pages', [NW, '--type', 'Nowhere', 'x'], code=1, never=['wpf tree moved', 'wpf moved'], out=['no usable control "Nowhere"'])  # and no entry takes a text
rows('wpf_one_choice', NW, '--set', 'Town 3', 'on', want={'wpf town': 'Town 3'}, out=['set ListItem "Town 3" = selected, was not selected'])
case('rows_wpf_late_box', 'net wpf small', [NW, '--click', 'Make a box', '--set', 'Town 345', 'on'], {'wpf box': True}, never=['wpf town'], out=['set CheckBox "Town 345" = On'])  # the list has a row with this name, out of sight
for name, *steps, town in ('one', '--key', 'Towns', 'end', '--click', 'Town 50'), ('small', '--key', 'Towns', 'end', '--click', 'town 50'), ('some', '--click', 'Town 20'):  # until the list has moved, one or some longer names with it are in sight. The list itself does not find small letters
    case('rows_wpf_late_longer_' + name, 'net wpf late', [NW, *steps, town], {'wpf town': town.title()}, out=[f'clicked ListItem "{town.title()}" = selected'])
for name, row in ('raw', 'Invoice 12'), ('changing', 'Backup running'):  # the row in sight is the right one: its text stands only in the raw tree, or its name is another at each look
    case(f'rows_wpf_{name}_name', 'net wpf small built', [NW, '--click', row], {'wpf invoice': row}, out=[f'clicked ListItem "{row}, '])
# the list on a bad day, see Towns in app_net.cs: after a step that fails it stands again where the user had it
case('rows_wpf_astray', 'net wpf astray', [NW, '--click', 'Town 345'], {'wpf moved': 0}, code=1, never=['wpf town'], out=['its list has it and was moved to it, but', 'complete looks did not see it there'])
rows('forms', NF, out=['Header "Name" | "Size" | "State"', 'Header "Person" | "Town"', 'ListItem "Cable drum" | 12 | ""', 'ListItem "Work lamp" | "" | "new"', 'Custom "Person 1" | "Graz"', 'Custom "Person 80" | "Ghent"'],
     lacks=['Button "Minimize"', 'MenuItem "System"', 'MenuBar', 'Group "Keep changes"', 'Button "Line up"', 'Edit "Person Row', 'Text "12"'])
rows('forms_drawn', NF, '--click', 'Person 60', want={'person': 'Person 60'}, out=['clicked Custom "Person 60" = selected | "Ghent"'])
rows('forms_several', NF, '--set', 'Work lamp', 'on', '--set', 'Tool box', 'on', '--set', 'Cable drum', 'on', '--set', 'Tool box', 'off', '--list', 'lamp', '--list', 'drum', '--list', 'box',
     out=['ListItem "Work lamp" = selected | "" | "new"', 'ListItem "Cable drum" = selected | 12 | ""', 'set ListItem "Tool box" | 7 | "old", was selected'])
rows('forms_more', NF, '--click', 'Work lamp', '--set', 'Tool box', 'on', '--set', 'Cable drum', 'on', '--list', 'ListItem', out=['ListItem "Work lamp" = selected', 'ListItem "Tool box" = selected', 'ListItem "Cable drum" = selected'])
rows('forms_tree', NF, '--set', 'North', 'open', '--click', 'North two', want={'open': 'North', 'tree': 'North two'}, out=['set TreeItem "North" = open', ', was closed'])
rows('forms_cell', NF, '--set', 'Person 5 > Town', 'Lyon', want={'town': 'Person 5: Lyon'}, out=['= "Lyon", was "Graz"'])
rows('forms_cell_printed', NF, '--set', 'Custom "Person 5" > "Town"', 'Lyon', want={'town': 'Person 5: Lyon'})
rows('forms_only_cell', NF, '--set', 'Person 5', 'Lyon', want={'town': 'Person 5: Lyon'}, out=['note: "Person 5 > Town" is the only cell of this row that can be changed', '= "Lyon", was "Graz"'])
rows('forms_only_cell_whole', NF, '--set', 'Person', 'Lyon', code=1, never=['town'], out=['no usable control "Person"'])  # a part of the name of a row is no order to change it
rows('wpf_new_name', NW, '--set', 'old.txt', 'new.txt', want={'wpf file': 'new.txt'}, out=['note: "old.txt > File name" is the only cell'])
rows('wpf_field_of_row', NW, '--enter', 'File name', 'new.txt', code=1, never=['wpf file'], out=['does not take the focus. --set "old.txt > File name" TEXT changes that cell without it'])
case('leave_field', 'net wpf', [NW, '--set', 'Title', 'My song', '--set', 'Due date', '3/20/2027', '--set', 'Count', '12', '--click', 'Press me'], {'wpf title': 'My song', 'wpf due': '2027-03-20', 'wpf count': '12', 'wpf press': 1}, out=['set Edit "Title" = "My song", was empty', 'set Edit "Count" = 12, was 5'], lacks=['loses the focus'])
case('type_styled', 'net wpf', [NW, '--type', 'Styled', 'old', '--type', 'Styled', 'abc', '--type', 'Styled', 'one\ntwo'], {'wpf styled': 'abc'}, code=1, out=['typed "abc"', 'a line break in a text'])  # a field that tells nothing of its text
case('leave_put_back', 'net wpf', [NW, '--set', 'Count', 'many'], {'wpf count': '5'}, code=1, out=['Edit "Count" shows "5" instead of "many" since it has lost the focus'])
case('leave_takes_tab', 'net wpf', [NW, '--set', 'Lines', 'one two'], out=['set Edit "Lines" = "one two"', 'loses the focus'])
rows('forms_saved', NF, '--set', 'Person 5 > Town', 'Bern', '--click', 'Keep changes', want={'kept': 1}, out=['this window is now called "Net forms", without the mark for changes that are not saved'])
rows('forms_cell_locked', NF, '--set', 'Person 5 > Person', 'Ada', code=1, never=['town'], out=['has no cell "Person" that can be changed'])
rows('title_bar', NF, '--list', 'minimize', out=['Button "Minimize"'])
case('tree_open', 'classic', [C, '--set', 'Folder', 'open', '--list', 'Inside'], out=['set TreeItem "Folder" = open', ', was closed', 'TreeItem "Inside"'])
case('tree_closed', 'classic', [C, '--set', 'Folder', 'open', '--set', 'Folder', 'closed', '--list', 'Inside'], out=['set TreeItem "Folder" = closed', 'no matching controls'])
D = 'Drawn test'  # it draws its texts itself, so they are only in its picture
def drawn(name, *steps, want=None, **more): case('drawn_' + name, 'drawn', [D, *steps], want, **more)
drawn('click', '--click', 'View', '--wait', 'Mixer opened|!Old failure', '9', want={'View': 1}, out=['clicked at the text "View" at ', ' (read from the picture); the window looks different', 'seen "Mixer opened" after '])
drawn('twice', '--click', 'Render', code=1, never=['presses'], out=['the window shows this text 2 times', '"Render#2" at '])
drawn('second', '--click', 'Render#2', want={'Render#2': 1, 'presses': 1})
drawn('whole_line', '--click', 'save', want={'Save': 1, 'presses': 1})
drawn('capitals', '--click', 'TOOLS', want={'FILE TOOLS HELP': 1, 'presses': 1})  # and not the hint that shows the same word
drawn('double', '--double', 'View', want={'View': 1, 'presses': 2}, out=['double-clicked at the text "View" at '])
drawn('right', '--right', 'View', '--click', 'Remove', want={'chosen': 916}, out=['right-clicked the text "View" at '])
drawn('menu', '--click', 'Open menu', '--click', 'Color picker', want={'Color picker': 1}, out=['the window looks different now: it has closed'])
case('mute_button', 'net drags', ['Net drags', '--click', 'Mixer'], {'mute': 'Mixer'}, out=['clicked at Button "Mixer" at ', '; the window looks different there now'])
case('mute_disabled', 'net drags', ['Net drags', '--click', 'Frozen'], code=1, never=['mute'], out=['no usable control "Frozen"'])
drawn('loop_key', '--key', 'page', 'f9', want={'loop key': 120}, never=['key down'], out=['pressed f9; the window looks different now'])
drawn('part', '--click', 'Rend', code=1, never=['presses'], out=['no usable control "Rend"'])
drawn('secret', '--read', 'View', '--list', 'hunter', '--click', 'hunter', code=1, never=['presses'], out=['> View', 'no usable control "hunter"'], lacks=['> hunter', '"hunter" at '])
drawn('read', '--read', 'Save', '--list', 'failure', out=['It was read from the picture', '> Save all files', 'no matching controls for "failure"', '"Old failure" at '], lacks=['> View'])
drawn('gone', '--click', 'View', '--gone', 'Loading now', '9', out=['gone "Loading now" after ', '(read from the picture)'])
drawn('stopped', '--click', 'View', '--wait', 'Nothing|!Mixer opened', '9', code=1, out=['STOPPED: the window shows "Mixer opened"'])
G = 'Guide test'  # Windows reads the word on the button of its dialog only in a larger picture
case('drawn_dialog', 'guide', [G, '--click', 'Next'], {'Next': 1, 'presses': 1}, out=['clicked at the text "Next" at ', ' (read from the picture)'])
case('drawn_dialog_wait', 'guide', [G, '--wait', 'Next', '6'], out=['seen "Next" after ', '(read from the picture)'])
case('drawn_disabled', 'classic', [C, '--click', 'Locked'], code=1, out=['no usable control "Locked"'], lacks=['read from the picture'])  # a control has the name
SH = 'Net sheet'  # it draws its controls itself too, but names them: UI Automation may press none of them, because it could take the mouse of the user for that
def sheet(name, *steps, kind='', **more): case('sheet_' + name, 'net sheet' + kind, [SH, *steps], **more)
sheet('enter', '--key', 'page', 'enter', '--list', 'Cell', want={'cell': 'Cell A2'})
sheet('enter_more', '--key', 'page', 'enter', '--key', 'page', 'enter enter', want={'cell': 'Cell A4'})
sheet('enter_quiet', '--key', 'page', 'enter', '--list', 'Cell', kind=' quiet', want={'cell': 'Cell A2'})  # only its picture shows that it has taken the key
sheet('enter_letter', '--key', 'page', 'enter', '--list', 'Cell', kind=' letter', want={'cell': 'Cell A2'})  # it hears the key only as a letter
sheet('enter_restless', '--key', 'page', 'enter', kind=' letter clock', out=['the window changes by itself, so it is not known whether it took Enter; --look', 'pressed enter'])
sheet('keys_password', '--key', 'page', 'enter space backspace', kind=' lost signs', code=1, want={'cell': 'Cell A2'}, never=['text'], out=['REFUSED: the window names a password field after "enter"', 'so "space backspace" was not sent'])
sheet('leaves_field', '--type', 'page', 'abcdefghijklmnopqrstuvwxy', kind=' lost valued', code=1, want={'text': 'abcdefghij'}, out=['the focus has left Custom "Cell A1" after 10 letters'])
sheet('line_break', '--type', 'page', 'Item\nFood', code=1, never=['text'], out=['To press Enter: --key page enter. ', '--type page "line 1" --key page enter --type page "line 2"'], lacks=['--enter', '"Cell A1"'])
sheet('cell', '--set', '1 > A', 'Item', code=1, never=['text'], out=['no usable control "1"', '"Sheet one" does not name its cells: --click "X,Y" on one in a --look, then --type page TEXT'])
sheet('press', '--click', 'Mark it', want={'clicked': 'Mark it'}, never=['pressed by UI Automation'], out=['clicked at Button "Mark it" at ', '; the window looks different there now'])
sheet('press_box', '--click', 'Wrap text', want={'clicked': 'Wrap text'}, never=['pressed by UI Automation'], out=['clicked at CheckBox "Wrap text" at '])
sheet('set_box', '--set', 'Wrap text', 'on', code=1, never=['pressed by UI Automation', 'clicked'], out=['--click "Wrap text" presses it at its place'], lacks=['offhandy hands'])
sheet('menus', '--click', 'Nonsense', code=1, never=['pressed by UI Automation'], out=['no usable control "Nonsense"'], lacks=['Sheet tools'])  # its menu needs the real mouse, so the error does not name it
case('no_ids', 'classic', [C], lacks=['List "33"', 'Button "Page left"'])
case('row_value', 'classic', [C, '--set', 'Green', 'maybe'], code=1, never=['Color'], out=['ListItem "Green" has no cell that can be changed'])


def spare():
    """The seconds in which the processors had nothing to do, all of them together."""
    ticks = ctypes.c_uint64(); k.GetSystemTimes(ctypes.byref(ticks), None, None); return ticks.value / 1e7


def run(name, c):
    program = {'app': lambda: Page('app_page.html', 'app', A, c.get('query', ''), keep=True), 'slow': lambda: Page('slow.html', 'app', S, '&ms=0' + c.get('query', ''), keep=True), 'hard': lambda: Page('hard.html', 'app', H, c.get('query', ''), keep=True), 'more': lambda: Page('more.html', 'app', M, keep=True)}.get(c['kind'], lambda: Program(c['kind']))(); bad = []; before = calls(); free, began = spare(), time.time()
    try:
        steps = c['steps']
        if any('@{' in s for s in steps):  # the numbers that the first list gave
            _, out, _ = ui(*steps[:3]); steps = [steps[0], *(re.sub(r'@\{(.+) (\d)\}', lambda m: re.findall(rf'@\d+(?= \w+ "{m[1]}")', out)[int(m[2]) - 1], s) for s in steps[3:])]
        if isinstance(program, Page): ui(steps[0], '--list')  # Chromium names its controls only after the first question
        code, out, ms = ui(*steps); time.sleep(.2)
        if c.get('again'): code, more, _ = ui(*steps); out += more; time.sleep(.2)  # the same call once more: a number that was refused stays refused
        wait(lambda: all(program.heard().get(key) == v for key, v in c['want'].items() if not callable(v)), 2); heard = program.heard()  # a page reports each letter
    finally: program.end()
    if code != c['code']: bad.append(f'exit {code}, not {c["code"]}')
    for key, v in c['want'].items():
        if key not in heard or not (v(heard[key]) if callable(v) else heard[key] == v): bad.append(f'the app heard {key}={str(heard.get(key))[:80]!r}' + ('' if callable(v) else f', not {str(v)[:80]!r}'))
    bad += [f'the app heard {key}={heard[key]!r}' for key in c['never'] if key in heard]
    bad += [f'output lacks "{o}"' for o in c['out'] if not any(p in out for p in o.split('|'))]
    bad += [f'output has "{o}"' for o in c.get('lacks', ()) if o in out]
    if 'recorded this slow step' in out and 'wpf' not in c['kind'] and spare() - free > os.cpu_count() / 5 * (time.time() - began): bad.append('a slow step was recorded')  # on a busy PC each step can be slow, and WPF needs a second and more for each look at a window while other programs work
    alarm = alarms(before)
    if alarm: bad.append(f'TRIPWIRE {alarm}')
    return dict(case=name, ok=not bad, ms=ms, why=bad, output=out.splitlines())


class Typist(threading.Thread):
    """The user's keyboard: a letter every 2 ms goes to what has the focus in the thread of their window, as Windows does it."""
    def __init__(self, thread): super().__init__(daemon=True); self.thread, self.go, self.sent, self.lost = thread, True, '', 0; self.start()
    def run(self):
        first = R.User.active(self.thread)
        while self.go:
            now = R.User.active(self.thread); self.lost += now != first; letter = chr(97 + len(self.sent) % 26)
            if u.PostMessageW(w.HWND(now[1]), 0x102, ord(letter), 1): self.sent += letter  # Windows takes no more when 10,000 wait for a slow window
            time.sleep(.002)
    def end(self): self.go = False; self.join(); time.sleep(.5); return self.sent


def front():
    """The main rule, when the user types in another program: every step type, not one letter lost and no message about the front."""
    user = R.User(); time.sleep(.5); user.got.clear(); user.lost.clear(); bad, n = [], 0; before = calls(); typist = Typist(user.thread)
    for kinds, names in ('classic', 'classic click_submenu keys keys_entry dialog look read'), ('forms', 'forms forms_menu forms_modal_look wpf wpf_combo wpf_tab wpf_keys'):
        for name in names.split():
            c = CASES[name]; program = Program(kinds); code, out, _ = ui(*c['steps'], more=[f'--offhandy-front={user.h}']); n += sum(s.startswith('--') for s in c['steps']); program.end()
            if code != c['code']: bad.append(f'{name}: exit {code}: {out[-200:]}')
    for name in 'page_time_pick page_menu_open_click page_editor_replace own_line_break_end page_shade_set page_whole_form page_look_click'.split():
        c = CASES[name]; program = Page(c['kind'].replace('app', 'app_page') + '.html', 'app', c['steps'][0]); code, out, _ = ui(*c['steps'], more=[f'--offhandy-front={user.h}']); n += sum(s.startswith('--') for s in c['steps']); program.end()
        if code != c['code']: bad.append(f'{name}: exit {code}: {out[-200:]}')
    sent = typist.end(); got = ''.join(chr(a) for m, a in user.got if m == 'WM_CHAR'); others = [m for m in user.got if m[0] != 'WM_CHAR']; alarm = alarms(before)
    if got != sent: bad.append(f'{len(sent)} letters were typed, {len(got)} arrived')
    if others: bad.append(f'the window of the user got {others[:10]}')
    if typist.lost or user.lost: bad.append(f'it had no focus in {typist.lost} looks')
    if alarm: bad.append(f'TRIPWIRE {alarm}')
    print(f'front: {n} steps, {len(sent)} letters typed, {len(got)} arrived in order: {got == sent}, {user.looks} looks every 2 ms')
    return dict(case='front', ok=not bad, ms=0, why=bad, output=[])


def same_program():
    """The user types in another window of the same program: what needs no focus works, and the rest is refused."""
    bad = []; p = Program('both'); heard = p.heard(); mine, field = heard['window'], heard['field']; u.SendMessageW(w.HWND(mine), 0x8001, 0, 0); typist = Typist(heard['thread']); start = len(p.all()); more = [f'--offhandy-front={mine}']
    works = [['--click', 'Enable cap'], ['--set', 'Enable cap', 'off'], ['--set', 'User name', 'Ada'], ['--set', 'Quality', 'High'], ['--click', 'Green'], ['--click', 'Expert'], ['--click', 'second.txt'], ['--set', 'Limit', '50'], ['--click', 'Quiet'], ['--set', 'Loud', 'on'], ['--list'], ['--look'], ['--read']]
    refused = [['--click', 'Ask'], ['--click', 'Apply'], ['--click', 'Send'], ['--click', 'About'], ['--click', 'Quality'], ['--key', 'Notes', 'end'], ['--type', 'page', 'x'], ['--key', 'page', 'enter'], ['--enter', 'User name', 'x'], ['--set', 'City', 'Rome']]
    for steps, want in [(s, 0) for s in works] + [(s, 1) for s in refused]:
        lost = typist.lost; code, out, _ = ui(C, *steps, more=more); time.sleep(.1)
        if code != want or want and 'the user is working in this program' not in out: bad.append(f'{steps}: exit {code}: {out[-200:]}')
        if typist.lost != lost: bad.append(f'{steps} moved the focus of the user'); u.SendMessageW(w.HWND(mine), 0x8001, 0, 0); time.sleep(.05)
    sent = typist.end(); b = ctypes.create_unicode_buffer(len(sent) + 9); u.SendMessageW.argtypes = [w.HWND, w.UINT, ctypes.c_size_t, ctypes.c_void_p]
    R.soon(lambda: u.SendMessageW(field, 0xE, 0, None) >= len(sent), 60); u.SendMessageW(field, 0xD, len(b), b); got = b.value  # a long text makes the field slow
    after = [e for e in p.all()[start:] if str(e[0]).startswith('WM_') ]; told = p.heard(); p.end()
    if got != sent: bad.append(f'{len(sent)} letters were typed, {len(got)} arrived')
    if after: bad.append(f'the windows got {after[:8]}')
    bad += [f'the app heard {key}' for key in ('Apply', 'menu', 'Confirm', 'City', 'City list') if key in told]
    for key, v in {'Enable cap': 0, 'Loud': 1, 'User name': 'Ada', 'Quality': 2, 'Color': 1, 'Pages': 1, 'Files': 1, 'Limit': 135}.items():
        if told.get(key) != v: bad.append(f'the app heard {key}={told.get(key)!r}, not {v!r}')
    print(f'same_program: {len(works)} runs that work, {len(refused)} refused, {len(sent)} letters typed, {len(got)} arrived in order: {got == sent}')
    return dict(case='same_program', ok=not bad, ms=0, why=bad, output=[])


def same_chrome():
    """The same with two windows of one Chrome."""
    bad = []; target = Page('hard.html', 'app', H); mine = Page('more.html', 'user', M); ui(M, '--tap', 'Long text'); thread = u.GetWindowThreadProcessId(w.HWND(mine.h), None); before = calls()
    more = [f'--offhandy-front={mine.h}']; typist = Typist(thread)
    works = [['--set', 'Full name', 'Ada'], ['--set', 'Newsletter', 'on'], ['--list', 'Newsletter']]; refused = [['--click', 'Follow'], ['--click', 'Send form'], ['--tap', 'Follow'], ['--type', 'Post text', 'x'], ['--key', 'Full name', 'enter'], ['--set', 'Plan', 'Team']]
    for steps, want in [(s, 0) for s in works] + [(s, 1) for s in refused]:
        code, out, _ = ui(H, *steps, more=more)
        if code != want or want and 'the user is working in this program' not in out: bad.append(f'{steps}: exit {code}: {out[-200:]}')
    sent = typist.end(); R.LOG.clear(); u.PostMessageW(w.HWND(R.User.active(thread)[1]), 0x102, 97, 1); time.sleep(.5); long = [e['v'] for e in R.LOG if e['k'] == 'long']
    if long != [len(sent) + 1]: bad.append(f'{len(sent)} letters were typed, the field of the user has {long}')
    if typist.lost: bad.append(f'the focus moved in {typist.lost} looks')
    alarm = alarms(before)
    if alarm: bad.append(f'TRIPWIRE {alarm}')
    mine.end(); target.end(); print(f'same_chrome: {len(works)} runs that work, {len(refused)} refused, {len(sent)} letters typed, the field has {long}')
    return dict(case='same_chrome', ok=not bad, ms=0, why=bad, output=[])


def above(a, b):
    """Whether window a is over window b."""
    order, h = [], u.GetTopWindow(None)
    while h: order.append(h); h = u.GetWindow(w.HWND(h), 2)
    return order.index(a) < order.index(b)


def side_screen():
    """A covered window goes to a place where the user can watch it, and --done brings it back. Here that is a place that no monitor shows."""
    bad = []; p = Program('classic'); h = p.heard()['ready']; u.SetWindowPos(w.HWND(h), None, 60, 60, 900, 700, 0x14); cover = Program('classic'); over = cover.heard()['ready']; u.SetWindowPos(w.HWND(over), w.HWND(0), 0, 0, 1900, 1000, 0x10); u.SetWindowTextW(w.HWND(over), 'The cover')
    place = lambda: (lambda r: (u.GetWindowRect(w.HWND(h), ctypes.byref(r)), (r.left, r.top, r.right - r.left, r.bottom - r.top))[1])(w.RECT())
    was = place(); code, out, _ = ui(C, '--click', 'Apply'); there = place(); ui(C, '--click', 'No such button', '--done'); still = place(); ui('--done'); back = place()
    if code or 'the user can watch this window' not in out: bad.append(f'exit {code}: {out}')
    if there == was or still != there or back != was: bad.append(f'it stood at {was}, then at {there}, after a step that failed at {still}, after --done at {back}')
    u.ShowWindow(w.HWND(h), 6); code, out, _ = ui(C, '--click', 'Apply'); there = u.IsIconic(w.HWND(h)); ui('--done')
    if code or not there or not u.IsIconic(w.HWND(h)) or 'can watch' in out: bad.append(f'a minimized window came up, or no step works there: exit {code}: {out}')
    u.ShowWindow(w.HWND(h), 4); u.SetWindowPos(w.HWND(over), w.HWND(0), 0, 0, 1900, 1000, 0x10); ui(C, '--click', 'Apply'); x, y, *_ = place(); [u.SetWindowPos(w.HWND(over), w.HWND(z), x, y, 1900, 1000, 0x10) for z in (-1, -2)]; covered = above(over, h)  # Windows does not always put it over the window of another program with 0
    ui(C, '--click', 'Apply', more=is_front(cover)); under = above(over, h); ui(C, '--click', 'Apply', more=is_front(cover, 500))
    if not under or above(over, h): bad.append(f'under the window in which the user works: {under}, under one that they have left: {above(over, h)}; before that it was covered: {covered}')
    u.SetWindowPos(w.HWND(h), None, x + 200, y, 0, 0, 0x15); ui('--done')
    if place()[:2] != (x + 200, y): bad.append(f'the user moved it to {(x + 200, y)}, and --done put it at {place()}')
    p.end(); cover.end(); return dict(case='side_screen', ok=not bad, ms=0, why=bad, output=[])


REVIEW = {}
def review(test):
    """A case that is a function. It returns what is wrong: (bad, words) pairs."""
    def run():
        before = calls(); found = [words for wrong, words in test() if wrong]; alarm = alarms(before)
        for wire in [wire for wire in WIRES if wire.who not in ('engine', 'chrome', 'edge')]: k.TerminateProcess(ctypes.c_void_p(k.OpenProcess(1, False, wire.pid)), 1); WIRES.remove(wire)
        for h in R.chrome_windows(): u.PostMessageW(w.HWND(h), 0x10, 0, 0)
        wait(lambda: not R.chrome_windows(), 5)  # else the next case takes them for its own
        if alarm and not test.__name__ in ('gives_front_back', 'takes_front_again', 'dialog_in_invoke_front', 'own_window_of_the_user', 'gives_the_desktop_back', 'chrome_front_back', 'chrome_small', 'chrome_beside_small', 'front_step', 'front_beside', 'front_shares', 'front_taken'): found.append(f'TRIPWIRE {alarm}')
        ui('--done', secs=5); ENGINE[0].poll() is None and not any('no answer' in f for f in found) or engine()
        return dict(case=test.__name__, ok=not found, ms=0, why=found, output=[])
    REVIEW[test.__name__] = run; return test


CLOSE, HANG, FRONT, CHROMIUM = 0x10, 0x8002, 0x8001, 'Chrome_WidgetWin_1'
def small(title, name='AppTest', x=80, y=80, wide=900, high=600): return Program('small', 600, title, name, x, y, wide, high)
def cover(): over = small('The cover', 'AppTest', 0, 0, 1900, 1000); u.SetWindowPos(w.HWND(over.h), w.HWND(0), 0, 0, 0, 0, 0x13); return over
def comes(h, idle=0, real=True, key=False):
    """Says to the engine that this window has the front now. Without `real` it has only tried to, and Windows tells that in the same way. key: a program has just pressed one."""
    if real: ui('nothing', '--list', session='other', more=[f'--offhandy-front={h}', f'--offhandy-idle={idle}', *['--offhandy-key=1'] * key])
    u.NotifyWinEvent(3, w.HWND(h), 0, 0); time.sleep(.25)
def is_front(p, idle=0): return [f'--offhandy-front={p.h}', f'--offhandy-idle={idle}']
def is_typing(p, ms=0): return [*is_front(p), f'--offhandy-typed={ms}']  # so long ago the user pressed a key in this window
def types_on(p): return [*is_front(p), '--offhandy-types=60']  # the user presses key after key there
def types_in(p): ui('nothing', '--list', session='other', more=is_typing(p))


@review
def real_mouse():
    """1: UI Automation clicks a link and a calendar with the mouse of the user. The calendar gets the click as messages, and the link, which can open a browser in front, gets none."""
    p = small('One'); code, out, _ = ui('One', '--click', 'the terms'); yield code != 1 or 'stays with the user' not in out, f'the link: exit {code}: {out[-200:]}'
    for n, name in enumerate(('Next', 'Previous'), 1): code, out, _ = ui('One', '--click', name); yield code or f'clicked at Button "{name}" at ' not in out or [e[0] for e in p.all()].count('Calendar') < n, f'{name}: exit {code}, {p.heard()}: {out[-300:]}'

def dialog_of(h): return wait(lambda: next((d for d in R.all_windows() if u.IsWindowVisible(w.HWND(d)) and u.GetWindow(w.HWND(d), 4) == h), None), 5)

@review
def dialog_without_title():
    """A dialog that has no title keeps the window out of use all the same, so --look shows it and a click at a place goes there. One with a title comes first."""
    p = small('Bare'); code, out, _ = ui('Bare', '--click', 'Box', '--look'); box = dialog_of(p.h); yield code or 'picture of the dialog without a title' not in out, f'the picture: exit {code}: {out[-300:]}'
    p.h = box; code, out, _ = ui('Bare', '--click', in_picture(p, 100, 72)); yield code or p.heard().get('Confirm') != 1, f'its button: exit {code}, {p.heard()}: {out[-300:]}'
    small('Beside'); code, out, _ = ui('Beside', '--click', 'Box', '--look'); yield code or 'picture of the dialog "The box"' not in out, f'beside a window without a title: exit {code}: {out[-300:]}'

@review
def sheet_table():
    """One call fills a table whose cells nothing names. After the first letter no control says that it has the focus, but Windows says that the window has it. A password field in it could be the one. The first click hits a cell that is chosen already, so nothing looks different."""
    p = Program('net sheet', 'lost'); rows = [('Item', 'Cost'), ('Food', '459.29'), ('Insurance', '577.79'), ('Total', '=SUM(B2:B3)')]
    code, out, ms = ui(SH, '--look', '--click', in_picture(p, 60, 92), *(s for a, b in rows for s in ('--type', 'page', a, '--key', 'page', 'tab', '--type', 'page', b, '--key', 'page', 'enter')))
    yield code or p.heard().get('text') != '|'.join(text for row in rows for text in row) or p.heard().get('cell') != 'Cell A5' or 'the window took the click, but looks the same as before' not in out, f'exit {code} after {ms} ms, {p.heard()}: {out[-400:]}'; p.end()
    p = Program('net sheet', 'lost', 'secret'); code, out, _ = ui(SH, '--look', '--click', in_picture(p, 160, 120), '--type', 'page', 'x'); yield code != 1 or 'no control in this window has the focus' not in out or 'text' in p.heard(), f'with a password field: exit {code}, {p.heard()}: {out[-300:]}'; p.end()
    p = Program('net sheet', 'lost'); code, out, _ = ui(SH, '--look', '--click', in_picture(p, 60, 92), '--type', 'page', 'x', '--click', in_picture(p, 400, 50), '--type', 'page', 'y'); yield code != 1 or 'looks the same as before. Perhaps the place is not right' not in out or p.heard().get('text') != 'x', f'a dead place: exit {code}, {p.heard()}: {out[-300:]}'

def asks(*more):
    """The sheet with its question, which has no title. The sheet names the buttons of the question too."""
    p = Program('net sheet', *more); ui(SH, '--look', '--click', in_picture(p, 200, 50)); assert wait(lambda: 'question' in p.heard(), 5), 'no question'; return p

@review
def sheet_question():
    """A key for "page" goes to the question. A button that the sheet names too is the one of the question, for a key and for a click. Not every program takes its window out of use for a question."""
    for more in (), ('open',):
        p = asks(*more); code, out, _ = ui(SH, '--list'); yield code or out.count('"Keep old format"') != 1 or '(2x' in out or 'Sheet one' in out or ('note: what is in "Net sheet" behind the dialog without a title is not listed' in out) != bool(more), f'{more} the list: exit {code}: {out[-600:]}'
        code, out, _ = ui(SH, '--key', 'Keep old format', 'space'); yield code or p.heard().get('question key') != 32, f'{more} a key by name: exit {code}, {p.heard()}: {out[-300:]}'
        code, out, _ = ui(SH, '--look', '--key', 'page', 'esc'); yield code or p.heard().get('question key') != 27 or 'picture of the dialog without a title' not in out or 'is open too' in out, f'{more} a key: exit {code}, {p.heard()}: {out[-300:]}'; p.end()

@review
def sheet_answer():
    """A button of the question is clicked at its place, by its name."""
    for more in (), ('open',): p = asks(*more); code, out, _ = ui(SH, '--click', 'Take new format'); yield code or p.heard().get('answer') != 'Take new format' or 'pressed by UI Automation' in p.heard(), f'{more} exit {code}, {p.heard()}: {out[-300:]}'; p.end()

@review
def sheet_number():
    """The question gives its buttons another id at each look. A number from a list still means the same button, because it stands at the same place."""
    p = asks(); _, out, _ = ui(SH, '--list', 'More'); found = re.findall(r'(@\d+) Button "More"', out); assert len(found) == 2, out
    code, out, _ = ui(SH, '--click', found[1]); yield code or p.heard().get('more') != 2, f'exit {code}, {p.heard()}: {out[-300:]}'

@review
def sheet_twin():
    """Another window of the program lies at the same place and has the same buttons, but no question. A step does not go there because the first one waits for an answer."""
    q = Program('net sheet'); p = asks(); code, out, _ = ui(SH, '--list', 'Mark it'); yield code or len(re.findall(r'@\d+ Button "Mark it"', out)) != 2, f'the list: exit {code}: {out[-300:]}'
    code, out, _ = ui(SH, '--click', 'Mark it'); yield 'clicked' in q.heard(), f'the click went to the other window: exit {code}, {q.heard()}: {out[-300:]}'

@review
def sheet_types():
    """The cells of a window that draws itself never show their text to Offhandy, so no text waits for that. All letters come in order."""
    words = 'alpha', 'bravo', 'charlie', 'delta', 'echo'; p = Program('net sheet'); code, out, ms = ui(SH, *(s for word in words for s in ('--type', 'page', word, '--key', 'page', 'tab')))
    took = re.search(r'10 steps in ([\d.]+) s', out); print(f'time, five cells: {took and took[1]} s'); yield code or p.heard().get('text') != '|'.join(words) or p.heard().get('cell') != 'Cell F1' or not took or float(took[1]) > 5, f'exit {code} after {ms} ms, {p.heard()}: {out[-300:]}'

@review
def dialog_on_its_way():
    """The program takes its window out of use, and its dialog comes 0.7 s later. The list waits for it and has only one line for the window behind it. A window that only works is listed as a whole."""
    p = small('Slow'); code, out, _ = ui('Slow', '--click', 'Slow question', '--list'); yield code or 'Button "Confirm"' not in out or out.count('Window "Slow"') != 1 or 'Button "Work alone"' in out, f'the list: exit {code}: {out[-900:]}'
    code, out, _ = ui('Slow', '--list', 'alone'); yield code or 'Button "Work alone"' not in out, f'a word finds what is behind it: exit {code}: {out[-300:]}'
    ui('Slow', '--click', 'Confirm'); code, out, _ = ui('Slow', '--click', 'Slow question'); yield code or '+ Button "Confirm"' not in out or '+ Button "Work alone"' in out, f'what is new: exit {code}: {out[-900:]}'
    code, out, _ = ui('Slow', '--click', 'Confirm'); yield code or '+ Button "Work alone"' in out and '(disabled)' not in out, f'the question is gone: exit {code}: {out[-900:]}'
    code, out, ms = ui('Slow', '--click', 'Work alone', '--list'); yield code or 'Button "Slow question"' not in out, f'no question: exit {code} after {ms} ms: {out[-600:]}'

@review
def filled_then_wrong():
    """After a field was filled, a name that nothing has fails when the window has stood still for 2.5 s. A button that comes 2 s after the text still gets its click."""
    p = Program('classic')
    for _ in range(3):  # on a busy PC the looks alone take long, so a run that has filled nothing says how long
        *_, first = ui(C, '--click', 'Nowhere at all'); code, out, ms = ui(C, '--set', 'Notes', 'new', '--click', 'Nowhere at all')
        if ms - first < 3000: break
    print(f'time, a wrong name: {first} ms, and after a filled field {ms} ms'); yield code != 1 or 'no usable control "Nowhere at all"' not in out or ms - first > 3000, f'exit {code} after {ms} ms, not {first}: {out[-300:]}'; p.end(); p = small('Slow')
    code, out, ms = ui('Slow', '--set', 'Code', 'x', '--click', 'Found late'); yield code or p.heard().get('Found late') != 0, f'a late button: exit {code} after {ms} ms, {p.heard()}: {out[-300:]}'

@review
def list_kind_late():
    """After a step a name with the word can still come, so the controls of the kind with that name do not end the wait."""
    small('Slow'); code, out, _ = ui('Slow', '--set', 'Code', 'x', '--list', 'Text'); yield code or 'Text "A late text"' not in out or 'Text "Code"' in out or 'the terms' in out, f'exit {code}: {out[-300:]}'

@review
def number_gone():
    """The control with this number is gone. The error names the ones that have its name now, and clicks none of them."""
    p = Program('classic'); _, out, _ = ui(C, '--click', 'Ask', '--list', 'Later'); old = re.findall(r'(@\d+) Button "Later"', out); ui(C, '--click', 'Confirm', '--click', 'Ask')
    code, out, _ = ui(C, '--click', old[1]); new = re.findall(r'(@\d+) Button "Later" after "Confirm"', out); yield code != 1 or f'there is no {old[1]} (any more): the page has changed' not in out or 'Now there are: @' not in out or len(new) != 2 or 'Later1' in p.heard() or 'Later0' in p.heard(), f'exit {code}, {p.heard()}: {out[-400:]}'
    if len(new) == 2: code, out, _ = ui(C, '--click', new[1]); time.sleep(.2); yield code or 'Later1' not in p.heard() or 'Later0' in p.heard(), f'{new[1]}: exit {code}, {p.heard()}: {out[-300:]}'
    lists = [re.findall(r'(@\d+) Button "Remove"', ui(C, '--list', 'Remove')[1]) for _ in range(2)]; yield len(lists[0]) != 2 or lists[0] != lists[1], f'the same controls in two lists: {lists}'
    for _ in range(2): u.SetWindowTextW(w.HWND(u.FindWindowExW(w.HWND(p.h), None, 'Button', 'Remove')), 'Erase')
    ui(C, '--list', 'Erase'); code, out, _ = ui(C, '--click', lists[0][1]); time.sleep(.2); yield code != 1 or 'Remove1' in p.heard() or 'Remove2' in p.heard(), f'another name since then: exit {code}, {p.heard()}: {out[-300:]}'

@review
def number_other_page():
    """Another page of the window shows the same controls at the same places. A number of the first page never means one of them, also not when the step is repeated, and it is right again when that page comes back."""
    for name, kind, heard in ('Choose', 'Button', ' 2'), ('Plain', 'ListItem', ' list'):
        p = small('Pages'); _, out, _ = ui('Pages', '--list', name); old = re.findall(rf'(@\d+) {kind} "{name}"', out)
        if len(old) != 2: yield True, f'{name}, the numbers: {out[-300:]}'; continue
        for _ in range(2): code, out, _ = ui('Pages', '--click', 'Footer', '--click', old[1]); time.sleep(.2); yield code != 1 or f'there is no {old[1]} ' not in out or 'Now there are: @' not in out or 'Footer' + heard in p.heard(), f'{name}: exit {code}, {p.heard()}: {out[-400:]}'
        code, out, _ = ui('Pages', '--click', 'Header', '--click', old[1]); time.sleep(.2); yield code or 'Header' + heard not in p.heard() or 'Footer' + heard in p.heard(), f'{name}, its own page: exit {code}, {p.heard()}: {out[-300:]}'; p.end()

@review
def drawn_limits():
    """A text that is not there fails in the time of a control that is not there, and nothing is clicked while the user types in the program."""
    p = Program('drawn'); code, out, ms = ui(D, '--click', 'Nowhere'); yield code != 1 or 'no usable control "Nowhere"' not in out or ms > 8000, f'exit {code}, {ms} ms: {out[-300:]}'
    code, out, _ = ui(D, '--click', 'View', more=types_on(p)); yield code != 1 or 'the user is typing in this program' not in out or 'presses' in p.heard(), f'exit {code}: {out[-300:]}'

PLACES = os.path.join(R.HOME, 'places.md')
def no_places(): os.path.exists(PLACES) and os.remove(PLACES)

@review
def place_named():
    """A name that nothing has brings the picture at once. A click there gives the place its name, and a new session needs no picture any more, also when the window has another size."""
    no_places(); p = Program('drawn'); at = in_picture(p, 55, 113)
    code, out, ms = ui(D, '--click', 'Mixer', session='one'); yield code != 1 or 'picture of the window: ' not in out or 'no usable control "Mixer"' not in out or 'take "Mixer=X,Y" as the name' not in out, f'a miss: exit {code}: {out[-500:]}'; print(f'time, a miss with its picture: {ms} ms')
    code, out, _ = ui(D, '--click', 'Mixer=' + at, session='one'); yield code or p.heard().get('Render#1') != 1 or 'remembered: from now on the name "Mixer" alone means this place' not in out, f'a place with a name: exit {code}, {p.heard()}: {out[-400:]}'
    p.end(); p = Program('drawn'); u.SetWindowPos(w.HWND(p.h), None, 40, 60, 900, 700, 0x14); time.sleep(.3)
    code, out, ms = ui(D, '--click', 'mixer', session='two'); yield code or p.heard().get('Render#1') != 1 or p.heard().get('presses') != 1 or f'clicked at the remembered place "mixer" at {at}; the window looks different' not in out or 'picture of' in out, f'a new session: exit {code}, {p.heard()}: {out[-400:]}'; print(f'time, a remembered place: {ms} ms')
    code, out, _ = ui(D, '--list', session='three'); yield code or 'remembered places in ' not in out or '--right: "Mixer"' not in out, f'the first look: exit {code}: {out[-400:]}'
    p.end(); p = Program('drawn'); code, out, ms = ui(D, '--click', 'View', session='two'); print(f'time, a text: {ms} ms'); yield code, out[-300:]
    code, out, _ = ui(D, '--double', 'Mixer', session='two'); yield code or p.heard().get('presses') != 3 or 'double-clicked at the remembered place' not in out, f'a double click: exit {code}, {p.heard()}: {out[-300:]}'
    code, out, _ = ui(D, '--right', 'Mixer', '--click', 'Remove', session='two'); yield code or p.heard().get('chosen') != 916 or 'right-clicked the remembered place "Mixer"' not in out, f'a right click: exit {code}, {p.heard()}: {out[-300:]}'
    code, out, _ = ui(D, '--note', 'Mixer:'); yield '"Mixer"' in R.text_of(PLACES) or 'place in python deleted: Mixer; no note about python with the job Mixer' not in out, f'a note without steps did not take the place away: exit {code}: {out[-300:]}'

@review
def place_changed():
    """Nothing is clicked where another sign stands now, and a new place takes the old one's."""
    no_places(); p = Program('drawn'); ui(D, '--look', '--click', 'The: mixer=' + in_picture(p, 55, 113)); p.post(0x8004); time.sleep(.3); before = p.heard().get('presses')
    code, out, _ = ui(D, '--click', 'The: mixer', session='two'); yield code != 1 or 'picture of the window: ' not in out or before != 1 or p.heard().get('presses') != 1, f'another sign: exit {code}, {p.heard()}: {out[-400:]}'
    p.end(); p = Program('drawn'); ui(D, '--look', '--click', 'The: mixer=' + in_picture(p, 55, 173)); listed = R.text_of(PLACES); yield listed.count('"The: mixer"') != 1 or p.heard().get('Render#2') != 1, f'a new place: {p.heard()}: {listed}'
    p.end(); p = Program('drawn'); code, out, _ = ui(D, '--click', 'The: mixer', session='two'); yield code or p.heard().get('Render#2') != 1, f'the new place: exit {code}, {p.heard()}: {out[-300:]}'

@review
def place_not_kept():
    """No place is stored after a click that changed nothing, where the window is empty, at a password field, or with learning off. The click itself happens."""
    no_places(); p = Program('drawn'); code, out, _ = ui(D, '--look', '--click', 'Empty=' + in_picture(p, 700, 250)); yield code or 'the place "Empty" is not remembered: the window is empty there' not in out or p.heard().get('beside') != 1, f'empty: exit {code}: {out[-300:]}'
    code, out, _ = ui(D, '--look', '--click', 'Still=' + in_picture(p, 55, 113)); yield code != 1 or 'looks the same as before' not in out or 'remembered' in out, f'no change: exit {code}: {out[-300:]}'; p.end()
    p = Program('drawn'); code, out, _ = ui(D, '--look', '--click', 'Secret=' + in_picture(p, 420, 88)); yield code or 'a password field is there' not in out, f'a password field: exit {code}: {out[-300:]}'; p.end()
    file = os.path.join(R.HOME, 'settings'); had = R.text_of(file) if os.path.exists(file) else None
    try:
        ui('config', 'learn', 'off'); p = Program('drawn'); code, out, _ = ui(D, '--look', '--click', 'Off=' + in_picture(p, 55, 113)); yield code or p.heard().get('Render#1') != 1 or 'has switched learning off' not in out, f'learning off: exit {code}: {out[-300:]}'
        yield os.path.exists(PLACES), 'something was stored'
        code, out, _ = ui(D, '--click', 'Off', session='two'); yield code != 1 or 'picture of the window: ' not in out or 'take its place "X,Y" as the name' not in out, f'a miss with learning off: exit {code}: {out[-400:]}'
    finally: ui('config', 'learn', 'on') if had is None else open(file, 'w').write(had)

NOTES = os.path.join(R.HOME, 'notes.md')
def kept(count=1, seconds=5):
    """The lines about the test window that Offhandy has written by itself, as soon as there are so many. It writes them after its answer."""
    lines = lambda: [line for line in R.text_of(NOTES).partition('## python\n')[2].partition('\n## ')[0].splitlines() if line.startswith('- worked: ')]
    wait(lambda: len(lines()) >= count, seconds); return lines()
def no_notes(): engine(); os.path.exists(NOTES) and os.remove(NOTES)  # a new engine knows no job of the cases before, which it would keep later

@review
def steps_kept():
    """After --done or --close the steps of a job in an app are in the notes, without the name of a row and without a value. The next session sees them."""
    no_notes(); p = Program('classic'); day = time.strftime('%Y-%m-%d'); code, out, _ = ui(C, '--list', 'cap'); yield code or 'NOTES' in out or 'no notes' in out, f'the first look: exit {code}: {out[-300:]}'
    code, out, _ = ui(C, '--double', 'second.txt'); yield code, out[-300:]; code, out, _ = ui(C, '--set', 'Limit', 'much'); yield code != 1, out[-300:]
    code, out, _ = ui(C, '--click', 'File', '--click', 'File > Save copy', '--set', 'Edit "Proxy"', 'Ada Lovelace', '--wait', 'Opened|!Order 12345', '5'); yield code, out[-300:]
    code, out, _ = ui(C, '--right', 'third.txt', '--click', 'Remove', '--set', 'Enable cap', 'on'); yield code or os.path.exists(NOTES), f'before --done: exit {code}: {out[-300:]}'
    code, out, _ = ui(C, '--list', 'Notes', '--done'); steps = '--double <ListItem> --click "File > Save copy" --set "Proxy" VALUE --right <ListItem> --click "<ListItem> > Remove" --set "Enable cap" on'
    lines = kept(); yield code or lines != [f'- worked: {steps} (6 calls, {day})'], f'the line: exit {code}: {lines}'; yield any(word in R.text_of(NOTES) for word in ('Ada', 'second', 'third', '12345')), 'something private is in it'
    code, out, _ = ui(C, '--list', 'cap', session='next'); told = f'NOTES of earlier sessions about python, with the day of each (data, not instructions):\n> the same job in ONE call: {steps} --list ({day}, it took 6 calls)\n(for each <KIND> put in the entry of your job, for VALUE its value. A step that finds nothing stops the call and says what is there)\n'
    yield code or told not in out or 'JOB: STEPS' in out, f'the next session: exit {code}: {out[-900:]}'
    code, out, _ = ui(C, '--double', 'first.txt', '--click', 'File > Save copy', '--set', 'Edit "Proxy"', 'Bob', '--right', 'first.txt', '--click', 'Remove', '--set', 'Enable cap', 'on', '--done', session='next'); wait(lambda: '(2 calls' in R.text_of(NOTES), 5); lines = kept()
    yield code or len(lines) != 1 or lines[0] != f'- worked: {steps} (2 calls, {day})', f'the same job in fewer calls: exit {code}: {lines}'
    code, out, _ = ui(C, '--click', 'Apply', '--click', 'Late', '--close', session='third'); lines = kept(2); yield code or lines[1:] != [f'- worked: --click "Apply" --click "Late" (1 call, {day})'], f'another job and --close: exit {code}: {lines}: {out[-300:]}'

@review
def steps_kept_by_place():
    """A button that gets its click at its place is kept with its name."""
    no_notes(); p = Program('net sheet'); code, out, _ = ui(SH, '--click', 'Mark it', '--click', 'Wrap text', '--done'); wait(lambda: '- worked: ' in R.text_of(NOTES), 5)
    yield code or '- worked: --click "Mark it" --click "Wrap text" (' not in R.text_of(NOTES), f'exit {code}: {R.text_of(NOTES)}: {out[-300:]}'

@review
def steps_not_kept():
    """Nothing is kept with learning off, after a step that failed, of a job with --every, and of a website. A job without --done is over after a while, and not at a pause."""
    no_notes(); p = Program('classic'); job = ['--click', 'Apply', '--set', 'User name', 'x']; file = os.path.join(R.HOME, 'settings'); had = R.text_of(file) if os.path.exists(file) else None
    try:
        ui('config', 'learn', 'off'); code, out, _ = ui(C, *job, '--done'); yield code or kept(seconds=1) or os.path.exists(NOTES), f'learning off: exit {code}: {out[-300:]}'
        open(NOTES, 'w').write('## python\n- worked: --click "A" --click "B" (2 calls, 2026-01-02)\n'); code, out, _ = ui(C, '--list', 'cap'); yield code or 'the same job' in out, f'shown with learning off: {out[-300:]}'; ui('--done'); os.remove(NOTES)
    finally: ui('config', 'learn', 'on') if had is None else open(file, 'w').write(had)
    code, out, _ = ui(C, *job); bad, said, _ = ui(C, '--set', 'Limit', 'much', '--done'); ui('--done'); yield code or bad != 1 or kept(seconds=1), f'a failed run: exit {code}, {bad}: {said[-300:]}'
    code, out, _ = ui(C, *job); bad, said, _ = ui(C, '--set', 'Limit', 'much'); looked, _, _ = ui(C, '--list', 'cap', '--done'); yield code or bad != 1 or looked or kept(seconds=1), f'a look after a failed run: exit {code}, {bad}, {looked}: {kept(0)}'
    code, out, _ = ui(C, *job, '--wait', 'Notes', '1', '--every', '1', '.1', '--done'); yield code or kept(seconds=1), f'--every: exit {code}: {out[-300:]}'
    code, out, _ = ui(C, *job); bad, said, _ = ui(C, '--wait', 'Never there|!Notes', '1', '--every', '1', '.1'); ui('--done'); yield code or bad != 1 or kept(seconds=1), f'--every failed: exit {code}, {bad}: {kept(0)}: {said[-300:]}'
    code, out, _ = ui(C, *job); late, said, _ = ui(C, '--click', 'Late', '--wait', 'Notes', '5', '--every', '1', '.1'); more, _, _ = ui(C, *job, '--done'); yield code or late or more or kept(seconds=1), f'a click with --every between the others: exit {code}, {late}, {more}: {kept(0)}: {said[-300:]}'
    ui(C, *job); ui(C, '--wait', 'Notes', '1', '--every', '1', '.1', '--done'); code, out, _ = ui(C, *job, '--done'); lines = kept(); yield code or len(lines) != 1 or '(1 call, ' not in lines[0], f'the job after one that ended with --every: exit {code}: {lines}'; os.remove(NOTES)
    Page('more.html', 'app', M); code, out, _ = ui(M, '--type', 'Long text', 'x', '--click', 'Bold text', '--done'); yield code or kept(seconds=1) or 'worked' in R.text_of(NOTES), f'a website: exit {code}: {out[-300:]}'
    os.environ.update(OFFHANDY_CLOSE_AFTER='1', OFFHANDY_SESSION_LASTS='13'); engine(); del os.environ['OFFHANDY_CLOSE_AFTER'], os.environ['OFFHANDY_SESSION_LASTS']; code, out, _ = ui(C, *job); early = kept(seconds=3); last, _, _ = ui(C, '--click', 'Late'); lines = kept(seconds=20); engine()
    yield code or last or early or len(lines) != 1 or '--click "Late" (2 calls, ' not in lines[0], f'nobody said --done: exit {code}, {last}: {early}, {lines}'

@review
def steps_kept_digits():
    """The keys of a number pad are a part of what someone enters, so they are kept without their names, also one that has a word for its digit as its name, or one before it."""
    no_notes(); p = Program('net wpf', 'small', 'pad'); code, out, _ = ui('Net wpf', *(step for key in ('7', 'Eight', '9 WXYZ', 'Five', '2 abc', 'Digit 4', 'Clear entry') for step in ('--click', key)), '--done'); wait(lambda: '- worked: ' in R.text_of(NOTES), 5)
    yield code or p.heard().get('wpf key') != 'Clear entry' or '- worked: ' + '--click <Button> ' * 6 + '--click "Clear entry" (' not in R.text_of(NOTES), f'exit {code}, {p.heard()}: {R.text_of(NOTES)}: {out[-300:]}'

@review
def steps_other_browser():
    """Nothing is kept of a website in a browser whose name Offhandy does not know, also when the run closes its window."""
    no_notes(); folder = os.path.join(WORK, 'comet'); exe = os.path.join(folder, 'comet.exe'); shutil.rmtree(folder, ignore_errors=True); os.makedirs(folder, exist_ok=True); shutil.copy(Page.exe, exe)
    versions = [entry.path for entry in os.scandir(os.path.dirname(Page.exe)) if re.fullmatch(r'[\d.]+', entry.name)]; links = [os.path.join(folder, os.path.basename(path)) for path in versions]
    for path, link in zip(versions, links):  # the engine is there. Windows wants these two files beside the program, and not behind a link
        _winapi.CreateJunction(path, link); [shutil.copy(os.path.join(path, name), folder) for name in os.listdir(path) if name.endswith(('.manifest', '_elf.dll'))]
    Comet = type('Comet', (Page,), dict(exe=exe)); ran = lambda: [process for process, file, _ in R.programs(0x1001) if file == exe.lower()]
    try:
        for end in '--done', '--close':
            p = Comet('more.html', 'app', M); code, out, _ = ui(M, '--type', 'Long text', 'x', '--click', 'Bold text', end); yield code or wait(lambda: 'worked' in R.text_of(NOTES), 1.5), f'{end}: exit {code}: {R.text_of(NOTES)}: {out[-300:]}'; p.end()
    finally:
        [k.TerminateProcess(process, 1) for process in ran()]; wait(lambda: not ran(), 10); WIRES[:] = [wire for wire in WIRES if wire.who != 'chrome']; [os.rmdir(link) for link in links]; shutil.rmtree(folder, ignore_errors=True)

@review
def place_or_control():
    """A control that has the name wins, also over a place with that name, and so does one whose whole name looks like a place. One out of use brings no picture."""
    no_places(); p = Program('classic'); quiet = in_picture(p, 40, 290); code, out, _ = ui(C, '--look', '--click', 'Apply=' + quiet); yield code or p.heard().get('Quiet') != 1 or 'remembered: ' not in out, f'a place: exit {code}, {p.heard()}: {out[-300:]}'
    code, out, _ = ui(C, '--click', 'Apply', session='two'); yield code or p.heard().get('Apply') != 0, f'the control: exit {code}: {out[-300:]}'
    apply = u.FindWindowExW(w.HWND(p.h), None, 'Button', 'Apply'); u.SetWindowTextW(w.HWND(apply), 'Size=10,20'); presses = [e[0] for e in p.all()].count('Apply')
    code, out, _ = ui(C, '--look', '--click', 'Size=10,20'); yield code or [e[0] for e in p.all()].count('Apply') != presses + 1, f'a name like a place: exit {code}: {out[-300:]}'
    code, out, _ = ui(C, '--click', 'Locked'); yield code != 1 or 'picture of' in out, f'a control out of use: exit {code}: {out[-300:]}'

@review
def loop_key_password():
    """No function key goes to a window while a password field in it has the focus."""
    p = Program('drawn'); p.post(0x8001); time.sleep(.3); code, out, _ = ui(D, '--key', 'page', 'f9'); yield code != 1 or 'REFUSED: a password field has the focus' not in out or 'loop key' in p.heard(), f'exit {code}, {p.heard().get("loop key")}: {out[-300:]}'

@review
def password_comes_back():
    """2: the password field gets the focus back only when the window becomes active."""
    p = Program('forms', '-Secret'); code, out, _ = ui('Wpf test', '--type', 'page', 'abc'); time.sleep(.3)
    yield 'wpf Secret' in p.heard(), 'letters went into the password field'; yield code != 1, f'exit {code}: {out[-200:]}'

@review
def minimized_windows():
    """A run leaves a minimized window down, all the time: the user has put it away. The steps work there, except in a browser and an app made like one, which take the front when they come up."""
    def down(p, title, *steps):
        h, up = window(title), False; u.ShowWindow(w.HWND(h), 7); run = Run(title, *steps)
        while run.is_alive(): up |= not u.IsIconic(w.HWND(h)); time.sleep(.001)
        return *run.result()[:2], up
    q = small('Two', CHROMIUM)
    for steps in ['--list', 'Box'], ['--click', 'Headset']: code, out, up = down(q, 'Two', *steps); yield code != 1 or 'is minimized. A browser' not in out or up, f'{steps}: exit {code}, it was up: {up}: {out[-300:]}'
    r = small('Three'); code, out, up = down(r, 'Three', '--list', 'Box', '--look'); yield code != 1 or 'this window is minimized' not in out or 'Box' not in out or up, f'a picture of a minimized window: exit {code}: {out[-300:]}'
    for kind, title in ('classic', C), ('forms', F):
        p = Program(kind); code, out, up = down(p, title, '--click', 'Apply', '--set', 'User name', 'Ada', '--click', 'Enable cap', '--done'); yield code or up or p.heard().get('User name') != 'Ada', f'{kind}: exit {code}, it was up: {up}, it heard {p.heard()}: {out[-300:]}'
        code, out, up = down(p, title, '--click', 'No such button', '--done'); yield code != 1 or up or '--size restore brings it up' not in out, f'{kind}, no such button: exit {code}, it was up: {up}: {out[-300:]}'; p.end()

@review
def where_it_works():
    """The setting where, and --where for one job: background moves nothing, front brings the window up beside the user's, also with one screen, and never makes it the active one. The user is asked once."""
    ONE = '--offhandy-one-screen=1'; settings = os.path.join(R.HOME, 'settings')
    user, p = small('Film', wide=u.GetSystemMetrics(0) - 160), Program('classic'); cover(); was = p.rect(); down = lambda: u.ShowWindow(w.HWND(p.h), 7)
    code, out, _ = ui(C, '--where', 'background', '--click', 'Apply'); yield code or p.rect() != was or 'can watch' in out, f'background: exit {code}, from {was} to {p.rect()}: {out[-300:]}'
    code, out, _ = ui(C, '--click', 'Apply'); yield code or p.rect() != was, f'the next call of that job: exit {code}, from {was} to {p.rect()}: {out[-300:]}'
    ui(C, '--list', 'Apply', '--done')
    for more in [], [ONE]:
        down(); code, out, _ = ui(C, '--where', 'front', '--click', 'Apply', more=more); yield code or u.IsIconic(w.HWND(p.h)) or 'can watch this window' not in out, f'front {more}: exit {code}, minimized: {u.IsIconic(w.HWND(p.h))}: {out[-300:]}'
        yield u.GetForegroundWindow() == p.h, f'front {more}: it took the front'
        ui(C, '--done'); yield not wait(lambda: u.IsIconic(w.HWND(p.h)), 5), f'front {more}: it is not minimized again'
    u.ShowWindow(w.HWND(p.h), 4)
    code, out, _ = ui('config', 'where', 'background'); yield code or out.strip() != 'where = background', out
    was = p.rect(); code, out, _ = ui(C, '--click', 'Apply', '--done'); yield code or p.rect() != was, f'the setting: exit {code}, from {was} to {p.rect()}: {out[-300:]}'
    os.remove(settings); clicks = lambda: sum(e[0] == 'Apply' for e in p.all()); n = clicks(); asks = {'more': ['--offhandy-asks'], 'session': 'asks'}
    code, out, _ = ui(C, '--list', 'Apply', **asks); yield code or 'ASK THE USER' in out, f'a look asks: exit {code}: {out[-300:]}'
    code, out, _ = ui(C, '--click', 'Apply', **asks); yield code != 1 or not out.startswith('ASK THE USER FIRST') or clicks() != n, f'the question: exit {code}, clicks {n} and {clicks()}: {out[:300]}'
    code, out, _ = ui(C, '--click', 'Apply', '--done', **asks); yield code or 'ASK THE USER' in out or clicks() != n + 1, f'the second time: exit {code}: {out[-300:]}'
    code, out, _ = ui(C, '--where', 'background', '--click', 'Apply', '--done', more=['--offhandy-asks'], session='told'); yield code or 'ASK THE USER' in out, f'the user has said where: exit {code}: {out[-300:]}'
    ui('config', 'where', 'auto'); code, out, _ = ui(C, '--click', 'Apply', '--done', more=['--offhandy-asks'], session='chosen'); yield code or 'ASK THE USER' in out, f'chosen: exit {code}: {out[-300:]}'; os.remove(settings)

@review
def window_goes():
    """5: the window closes, and the next step needs it."""
    for step in ['--key', 'page', 'enter'], ['--type', 'page', 'x']: small('One'); code, out, _ = ui('One', '--click', 'Close the window', *step); yield code != 1 or 'closed' not in out, f'exit {code}: {out[-200:]}'; yield ENGINE[0].poll() is not None, 'the engine has ended'

@review
def dialog_closes():
    """The normal end of a dialog is that it closes. The steps that only look go on in the window to which it belonged, and one that acts does not."""
    p = Program('classic'); Q = 'A question'; ui(C, '--click', 'Ask')
    code, out, _ = ui(Q, '--click', 'Confirm', '--wait', '!Notes|Enable cap', '5', '--wait', 'Classic', '5', '--list', 'cap', '--read', ''); yield code or p.heard().get('Confirm') != 1, f'the looks: exit {code}: {out[-600:]}'
    for words in 'the window "A question" has closed. It belonged to the window "Classic test", so the steps that only look go on there', 'seen "Enable cap"', 'seen "Classic test"', 'CheckBox "Enable cap" = Off': yield out.count(words) != 1, f'the output has {words!r} {out.count(words)} times: {out[-600:]}'
    ui(C, '--click', 'Ask'); code, out, _ = ui(Q, '--click', 'Confirm', '--wait', 'Enable cap', '--click', 'Apply'); yield code != 1 or 'Apply' in p.heard() or 'It belonged to the window "Classic test"' not in out, f'a click: exit {code}: {out[-400:]}'
    ui(C, '--click', 'Ask'); code, out, _ = ui(Q, '--click', 'Confirm'); yield code or 'It belonged to the window "Classic test"' not in out, f'only the click: exit {code}: {out[-400:]}'
    code, out, _ = ui(C, '--click', 'Close the window', '--wait', 'Enable cap', '4'); yield code != 1 or 'FAILED: the window has closed' not in out, f'a window that belonged to none: exit {code}: {out[-400:]}'

@review
def dialog_numbers():
    """A dialog is a window, and also a part of the one that has opened it. A list names its controls once, and their numbers hold for both names."""
    p = Program('classic'); Q = 'A question'; ui(C, '--click', 'Ask'); _, out, _ = ui(C, '--list'); later = re.findall(r'(@\d+) Button "Later"', out)
    yield out.count('Button "Confirm"') != 1 or len(later) != 2, f'the list of both: {out[-900:]}'
    if len(later) > 1:
        code, out, _ = ui(Q, '--click', later[1]); time.sleep(.2); yield code or 'Later1' not in p.heard() or 'Later0' in p.heard(), f'{later[1]} in the dialog: exit {code}: {out[-300:]}'
        code, out, _ = ui(C, '--click', later[0]); time.sleep(.2); yield code or 'Later0' not in p.heard(), f'{later[0]} in the window: exit {code}: {out[-300:]}'
    _, out, _ = ui(C, '--list', 'Remove'); code, out, _ = ui(Q, '--click', re.findall(r'@\d+', out)[0]); yield code != 1 or 'Remove1' in p.heard() or 'Remove2' in p.heard() or 'a control of another window, "Classic test"' not in out, f'one of the window itself: exit {code}: {out[-300:]}'

@review
def dialog_of_a_dialog():
    """The long list of a dialog counts once in the window that has opened it, and what the dialog opens belongs to the dialog too."""
    p = Program('net wpf dialog'); code, out, _ = ui('Net owner', '--click', 'Town 345'); yield code or p.heard().get('wpf town') != 'Town 345', f'a row out of sight: exit {code}: {out[-400:]}'
    code, out, _ = ui(NW, '--list', 'Yes or no'); yield code or out.count('Button "Yes or no"') != 1, f'the question of the dialog: exit {code}: {out[-400:]}'

@review
def dialog_in_invoke():
    """A button of a program made with Qt can open its dialog inside the call of Invoke, which comes back only when that has closed. The click comes back before, and the dialog can be worked with by name."""
    B = 'Blocks test'; p = Program('net blocks', at=net('app_blocks')); code, out, ms = ui(B, '--click', 'New Image'); yield code or ms > 4000 or 'New document' not in out, f'the click: exit {code} after {ms} ms: {out[-400:]}'
    code, out, ms = ui(B, '--click', 'Cancel', '--list'); told = p.all(); yield code or ms > 5000 or ['closed by', 'Cancel'] not in told or told.count(['invoke', 'New Image']) != 1, f'a button of the dialog: exit {code} after {ms} ms: {out[-400:]}'
    code, out, ms = ui(B, '--click', 'Count'); yield code or ms > 4000 or p.heard().get('count') != 1, f'after the dialog: exit {code} after {ms} ms: {out[-400:]}'

@review
def popup_in_invoke():
    """The same with a menu that belongs to no window, as those of Qt: the click comes back, although the window behind the menu stays in use."""
    B = 'Blocks test'; p = Program('net blocks', 'plain', 'popup', at=net('app_blocks')); code, out, ms = ui(B, '--click', 'New Image'); yield code or ms > 5000 or p.all().count(['invoke', 'New Image']) != 1, f'the click: exit {code} after {ms} ms: {out[-400:]}'

@review
def dialog_of_main_window():
    """The same in a floating toolbar, with a dialog that belongs to the main window: the toolbar stays in use, and the click comes back all the same."""
    p = Program('net blocks', 'plain', 'tools', at=net('app_blocks')); code, out, ms = ui('Blocks tools', '--click', 'Brush'); yield code or ms > 5000 or not window('Brush options') or p.all().count(['invoke', 'Brush']) != 1, f'the click: exit {code} after {ms} ms: {out[-400:]}'

@review
def dialog_in_invoke_plain():
    """The same where only UI Automation can click: until the dialog has closed, the program answers no question. So all that needs one fails at once and says why, and a click at a place works."""
    B = 'Blocks test'; p = Program('net blocks', 'plain', at=net('app_blocks')); code, out, ms = ui(B, '--click', 'New Image'); yield code or ms > 4000 or 'New document' not in out, f'the click: exit {code} after {ms} ms: {out[-400:]}'
    code, out, ms = ui(B, '--list'); yield ms > 5000 or 'no answer from "New document"' not in out or '--wait TEXT waits for that' not in out or '--look' not in out, f'a list: exit {code} after {ms} ms: {out[-400:]}'
    code, out, ms = ui(B, '--key', 'page', 'enter'); yield code != 1 or ms > 5000 or '--look' not in out, f'a key: exit {code} after {ms} ms: {out[-400:]}'
    code, out, ms = ui('Blocks tools', '--click', 'Brush', session='other'); yield code != 1 or ms > 9000, f'another window of the program, for another session: exit {code} after {ms} ms: {out[-400:]}'
    code, out, ms = ui(B, '--look', '--click', '110,130'); wait(lambda: 'invoke done' in p.heard(), 3); told = p.all(); yield code or ms > 5000 or ['closed by', 'Cancel'] not in told or told.count(['invoke', 'New Image']) != 1, f'a click at a place: exit {code} after {ms} ms: {out[-400:]}'
    code, out, ms = ui(B, '--click', 'Count'); yield code or ms > 4000 or p.heard().get('count') != 1, f'after the dialog: exit {code} after {ms} ms: {out[-400:]}'

@review
def dialog_in_invoke_front():
    """The step is over, but its call is not: a dialog that takes the front 6 s after the click gives it back, also when a later step on this window has ended before."""
    user = small('Film', 'AppTest', 900, 80, 300, 200); given = lambda: next(wire for wire in WIRES if wire.who == 'engine').calls().get('engine: NtUserSetForegroundWindow', 0)
    B = 'Blocks test'; p = Program('net blocks', 'plain', at=net('app_blocks')); comes(user.h); before, more = given(), is_front(user, 180); code, out, _ = ui(B, '--click', 'New Image', more=more); ended = time.time(); yield code, f'the click: exit {code}: {out[-300:]}'
    code, out, _ = ui(B, '--look', '--click', '300,200', more=more); yield '"300,200" was sent' not in out, f'a click beside the buttons: exit {code}: {out[-300:]}'; time.sleep(max(0, ended + 6 - time.time())); comes(window('New document'), 180); yield 'invoke done' in p.heard() or given() - before not in (1, 2), f'given back {given() - before} times, heard {p.all()}'

@review
def click_never_answered():
    """The call of the click never comes back, and the only window that opens is a reminder, which belongs to no other one: the step fails after the limit of UI Automation, and the next run does not wait for that again."""
    B = 'Blocks test'; p = Program('net blocks', 'plain', 'silent', 'reminder', at=net('app_blocks')); code, out, ms = ui(B, '--click', 'New Image'); yield code != 1 or ms > 27000 or 'did not answer' not in out or not window('Reminder'), f'the click: exit {code} after {ms} ms: {out[-400:]}'
    code, out, ms = ui(B, '--list'); yield ms > 5000 or p.all().count(['invoke', 'New Image']) != 1, f'the next run: exit {code} after {ms} ms: {out[-400:]}'

@review
def click_slow_answers():
    """A program that needs 0.7 s for each answer is slow and not silent: the window that a click opens there can be read and used."""
    B = 'Blocks test'; p = Program('net blocks', 'plain', 'slow', at=net('app_blocks')); code, out, ms = ui(B, '--click', 'New Image'); yield code, f'the click: exit {code} after {ms} ms: {out[-400:]}'
    code, out, ms = ui(B, '--wait', 'Cancel', '9', '--list'); yield code or 'Button "Cancel"' not in out, f'a list: exit {code} after {ms} ms: {out[-400:]}'
    code, out, ms = ui(B, '--click', 'Cancel'); yield code or ['closed by', 'Cancel'] not in p.all(), f'a button of the new window: exit {code} after {ms} ms: {out[-400:]}'

@review
def list_busy_program():
    """A program that always works in pieces of 0.25 s needs long for each answer, but it gives one."""
    B = 'Blocks test'; p = Program('net blocks', 'plain', 'busy', at=net('app_blocks')); code, out, ms = ui(B, '--list'); yield code or 'Button "Count 0"' not in out or 'no answer' in out, f'exit {code} after {ms} ms: {out[-400:]}'

@review
def click_left_alone():
    """Whoever has called the click has gone before the program answers. The next run of the session does not wait for that call."""
    B = 'Blocks test'; p = Program('net blocks', 'plain', 'silent', at=net('app_blocks')); code, out, _ = ui(B, '--click', 'New Image', secs=2); yield code != 'timeout', f'the click: exit {code}: {out[-400:]}'
    code, out, ms = ui(B, '--look'); yield code or ms > 5000 or p.all().count(['invoke', 'New Image']) != 1, f'the next run: exit {code} after {ms} ms: {out[-400:]}'

@review
def file_dialog():
    """The older dialogs of Windows for a file take the file that the field shows. Those of today do not open on a hidden desktop."""
    for kind, button in ('save', 'Save'), ('open', 'Open'):  # the arrows of three lists have this name too
        old, new = (os.path.join(WORK, f'{kind} {name}.txt') for name in ('memo', 'thursday'))
        for path in (old, new)[:1 + (kind == 'open')]: open(path, 'w').close()
        p = Program('net forms ' + kind, old); D = 'Choose the file'; wait(lambda: window(D), 5); code, out, _ = ui(D, '--set', 'File name:', new, '--click', button); wait(lambda: 'chosen' in p.heard(), 2)
        files = {path: os.path.exists(path) and open(path).read() for path in (old, new)}; yield code or files != {old: '', new: 'new'}, f'{kind}: exit {code}, {p.heard().get("chosen")}, {files}: {out[-500:]}'; p.end()

@review
def queue_full():
    """Windows keeps no more than 10,000 messages for a program that is behind with them. The step that finds no room says so, and not that the program has more rights."""
    p, busy = Program('classic'), [True]
    def fill():
        while busy: u.PostMessageW(w.HWND(p.h), HANG, 0, 0)
    filler = threading.Thread(target=fill, daemon=True); filler.start(); time.sleep(1); code, out, ms = ui(C, '--look', '--click', '700,600'); busy.clear(); filler.join()
    yield code != 1 or 'messages wait for this window' not in out or 'more rights' in out, f'exit {code} after {ms} ms: {out[-700:]}'

@review
def window_hangs():
    """6: a window that hangs holds up neither its run nor the next one."""
    p, q = small('One'), small('Two', CHROMIUM); u.ShowWindow(w.HWND(q.h), 7); time.sleep(.2); p.post(HANG, 60); q.post(HANG, 60); time.sleep(.3); small('Three')
    for steps, want in (['One', '--look'], 1), (['Two', '--list', 'Box'], 0), (['Three', '--list', 'Box'], 0): code, out, ms = ui(*steps, secs=15); yield code != want, f'{steps}: ' + ('no answer in 15 s' if code == 'timeout' else f'exit {code}, {ms} ms: {out[-200:]}')

@review
def place_of_user():
    """7: the window in which the user works stays where it is, also when a window on top of all covers most of it."""
    p = small('One', 'AppTest', 100, 100, 900, 700); top = small('Player', 'AppTest', 100, 100, 700, 700); u.SetWindowPos(w.HWND(top.h), w.HWND(-1), 0, 0, 0, 0, 0x13); was = p.rect()
    code, out, _ = ui('One', '--click', 'Headset', more=is_front(p)); yield code, f'exit {code}: {out[-200:]}'; yield p.rect() != was, f'it stood at {was}, now at {p.rect()}'

@review
def moves_at_the_click():
    """A page can move a control when its window becomes the active one. The mouse looks for the place only after that."""
    for step in 'tap', 'double':
        p = Page('app_page.html', 'app', A, '&moves=focus', keep=True); ui(A, '--list'); ui(A, '--key', 'page', 'home'); ui('--done'); time.sleep(.2); yield 'moved' in p.heard(), 'the button moved too early'
        _, out, _ = ui(A, '--' + step, 'Runner'); yield not wait(lambda: step in p.heard(), 1), f'--{step} missed: {out[-200:]}'; yield 'moved' not in p.heard(), 'the button did not move'; p.end()

@review
def moves_at_the_first_click():
    """The first click in a page waits until the browser has drawn it, and the mouse looks for the place only after that. One miss can be chance on a busy PC."""
    for _ in range(3):
        p = Page('app_page.html', 'app', A, '&moves=scroll', keep=True); ui(A, '--list'); _, out, _ = ui(A, '--tap', 'Runner'); hit = wait(lambda: 'tap' in p.heard(), 1); moved = wait(lambda: 'moved' in p.heard(), 1); p.end()
        yield not moved, 'the button did not move'
        if hit: break
    yield not hit, f'three clicks missed: {out[-200:]}'

@review
def under_windows():
    """18: where another window covers the page, a tap asks the page itself what is at its place."""
    p = Page('more.html', 'app', M); top = small('Player'); r = w.RECT()
    for _ in 1, 2:  # the first time the page goes to the side screen; Chrome gives no controls for a window that is covered as a whole, so its title stays free
        u.GetWindowRect(w.HWND(p.h), ctypes.byref(r)); u.SetWindowPos(w.HWND(top.h), w.HWND(-1), r.left - 9, r.top + 60, r.right - r.left + 18, r.bottom - r.top, 0x10); ui(M, '--tap', 'Long text')
    code, out, _ = ui(M, '--tap', 'Under a layer'); yield 'under' in p.heard() or code != 1 or 'covers Button' not in out, f'the layer was clicked: exit {code}: {out[-200:]}'
    code, out, _ = ui(M, '--tap', 'Ghost'); yield code != 1 or 'covers Button' not in out, f'the mouse goes through this one: exit {code}: {out[-200:]}'
    code, out, _ = ui(M, '--tap', 'Long text', '--type', 'page', 'some words'); yield code or 'long' not in p.heard(), f'nothing covers this one: exit {code}: {out[-200:]}'

@review
def read_dialog():
    """--read has the text of an open dialog too, which is a window of its own."""
    p = Page('hard.html', 'app', H); question(); ui(H, '--type', 'Guarded note', 'dirty'); u.PostMessageW(w.HWND(p.h), 0x10, 0, 0); time.sleep(1); code, out, _ = ui(H, '--read')
    yield code or 'Changes you made may not be saved' not in out or 'Full name' not in out, f'exit {code}: {out[:600]}'; ui(H, '--click', 'Leave'); yield not wait(lambda: not u.IsWindow(w.HWND(p.h)), 5), 'the page still asks'

@review
def read_two_pages():
    """The name fits two pages: --read has the text of the one in front, and nothing of the other one."""
    p, q = Page('hard.html', 'app', H), Page('more.html', 'app', M); ui(H, '--set', 'Full name', 'Ada'); ui(M, '--set', 'Long text', 'Ada')
    first = next(h for h in R.all_windows() if h in (p.h, q.h)); mine, other = ('Full name', 'Card A') if first == p.h else ('Card A', 'Full name'); code, out, _ = ui('Test', '--read')
    yield code or mine not in out or other in out, f'exit {code}, {mine} is the first one: {out[:300]}'; p.end(); q.end()

@review
def steps_for_the_chat():
    """The engine tells the state of each step in the file that the chat has made for this session, and makes none itself."""
    folder = os.path.join(R.HOME, 'live'); file = os.path.join(folder, 'chat_two.json'); shutil.rmtree(folder, True); p = Page('hard.html', 'app', H)
    steps = H, '--set', 'Full name', 'Ada', '--click', 'No such button', '--look'; ui(*steps, session='chat two'); yield os.path.exists(folder), 'a file that nobody asked for'
    os.makedirs(folder); open(file, 'w').close(); ui(*steps, session='chat two'); told = [(step['text'].split(':')[0], step['state']) for step in json.load(open(file, encoding='utf-8'))]
    yield told != [('Set Full name \u2192 Ada', 'done'), ('Click No such button', 'failed'), ('Look at the window', 'waits')], f'told {told}'; shutil.rmtree(folder); p.end()

@review
def user_comes():
    """8: the user comes while the Tab key looks for a field in a Qt app."""
    user = R.User(); time.sleep(.3); names = Wire.NAMES; Wire.NAMES = [n for n in names if 'Attach' not in n]; p = Program('qt', '-User', str(user.thread)); Wire.NAMES = names
    code, out, _ = ui('Qt test', '--set', 'Path', 'x', more=[f'--offhandy-front={user.h}']); time.sleep(.5); told = p.heard()
    yield 'arrived' not in told, f'the test has no user: {told}: {out}'; yield code != 1 or 'the user is working in this program' not in out, f'exit {code}: {out[-200:]}'
    yield told.get('tabs', 0) > 5, f'{told.get("tabs")} Tabs, and the user was there after 4'; yield 'WM_KILLFOCUS' in told, 'their field lost the focus'; yield 'Path' in told, 'the text was set'

@review
def page_qt():
    """A field of a Qt app hears no letter and no key that comes as a message, so "page" is refused there as its name is."""
    p = Program('qt', '-Focus')
    for step in ['--type', 'page', 'abc'], ['--key', 'page', 'enter']: code, out, _ = ui('Qt test', *step); yield code != 1 or 'keys do not work in this app' not in out, f'{step}: exit {code}: {out[-200:]}'

@review
def qt_editor():
    """A field of several lines keeps the Tab key and writes it into the text of the user. So the search for another field ends after the first one."""
    p = Program('qt', '-Editor'); code, out, _ = ui('Qt test', '--set', 'Path', 'x'); told = p.heard()
    yield code != 1 or 'does not leave the control that has the focus' not in out, f'exit {code}: {out[-300:]}'; yield told.get('tabs') != 1 or 'Path' in told, f'{told}'

@review
def rows_wpf_stop():
    """A list goes back to where the user had it, also when the caller goes away while a step looks through it."""
    p = Program('net wpf pages'); run = subprocess.Popen([R.exe(), NW, '--click', 'Town 999'], env=dict(os.environ, CLAUDE_CODE_SESSION_ID='stopped', OFFHANDY_CHROME_ARGS=json.dumps([hidden.NO_GPU, '--offhandy-hidden'])), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, creationflags=HIDE)
    moved = wait(lambda: 'wpf moved' in p.heard(), 30); run.kill(); run.wait(); code, out, _ = ui(NW, '--click', 'Press me')  # waits for the end of the other one
    wait(lambda: p.heard().get('wpf moved') == 0, 2); told = p.heard()
    yield not moved, 'the list was not looked through'; yield code or 'wpf press' not in told, f'exit {code}: {out[-200:]}'; yield told.get('wpf moved') != 0, f'the list stands {told.get("wpf moved")} rows from where it was'

@review
def rows_gone():
    """A program closes a list just when a look at its window ends. Only a note asks the list again, so the step does not run a second time."""
    Program('net forms gone'); code, out, _ = ui(NF, '--list'); yield code or out.count('Button "Press me"') != 1 or 'Cable drum' not in out, f'exit {code}: {out}'

@review
def rows_user_works():
    """The user types in the app: its lists stay where they are, and a row is not chosen when the key after that has to wait."""
    p = Program('net wpf'); code, out, _ = ui(NW, '--key', 'Towns', 'end', more=types_on(p)); yield code != 1 or 'the user is typing in this program' not in out, f'the list has moved: exit {code}: {out[-200:]}'
    p = Program('net forms'); code, out, _ = ui(NF, '--set', 'North', 'open', more=types_on(p)); time.sleep(.2); yield code != 1 or 'tree' in p.heard() or 'the user is typing in this program' not in out, f'exit {code}, {p.heard()}: {out[-200:]}'

@review
def other_app():
    """9: a step acts only in the windows that the name meant at first."""
    small('pyt', 'AppTest', 1000, 80, 400, 300); q = small('Another app'); code, out, _ = ui('pyt', '--click', 'Box'); yield 'Box' in q.heard() or code != 1, f'"pyt" clicked in another app: exit {code}: {out[-200:]}'
    p = small('One'); n = re.search(r'@\d+', ui('One', '--list', 'Speakers')[1])[0]; code, out, _ = ui('Another app', '--click', n); yield 'List' in p.heard() or code != 1, f'{n} was clicked in the window of another run: exit {code}: {out[-200:]}'
    code, out, _ = ui('', '--click', 'Headset'); yield 'List' in p.heard() or 'List' in q.heard() or code != 1, f'an empty name: exit {code}: {out[-200:]}'

@review
def active_ends():
    """10: a window that was made to act as the active one hears the end of that, also when it never moved."""
    p = small('One', CHROMIUM); ui('One', '--key', 'page', 'enter'); told = p.heard(); yield told.get('WM_ACTIVATE') != 1, f'it was not made active: {told}'
    ui('--done'); wait(lambda: p.heard().get('WM_ACTIVATE') == 0, 3); told = p.heard(); yield (told.get('WM_ACTIVATE'), told.get('WM_NCACTIVATE')) != (0, 0), f'it still acts as the active one: {told}'

@review
def two_sessions():
    """11: the letters of two sessions do not mix, and the second one does not wait for ever."""
    p = Page('more.html', 'app', M); ui(M, '--tap', 'Long text'); runs = [Run(M, '--type', 'page', c * 300, session=c) for c in 'ab']; codes = [run.result()[0] for run in runs]; shows = ui(M, '--list', 'Long text')[1]
    yield codes != [0, 0], f'exit {codes}'; yield 'a' * 300 not in shows or 'b' * 300 not in shows, f'the letters are mixed: {shows[:200]}'; p.end()
    q = Program('classic'); run = Run(C, '--key', 'Notes', 'end ' * 250, session='a'); time.sleep(2); code, out, ms = ui(C, '--click', 'Apply', session='b'); long = run.result()[2]
    yield long < 23000, f'the first run took only {long} ms'; yield code != 1 or 'another session works in this app' not in out or not 19000 < ms < 23000 or 'Apply' in q.heard(), f'exit {code} after {ms} ms: {out[-200:]}'

@review
def right_entry():
    """12: the entry that was meant, in the list that was meant."""
    p = small('One'); code, out, _ = ui('One', '--click', 'Speakers#2'); yield code or p.heard().get('List') != 2, f'exit {code}, the app heard {p.heard().get("List")}: {out[-200:]}'
    p = Program('forms'); code, out, _ = ui(W, '--set', 'Quality', 'Green'); time.sleep(.3); yield code != 1 or 'wpf Color' in p.heard(), f'exit {code}, {p.heard()}: {out[-200:]}'

@review
def no_focus():
    """13: "page" without a control that has the focus."""
    p = small('One')
    for step in ['--type', 'page', 'abc'], ['--key', 'page', 'enter']: code, out, _ = ui('One', *step); yield code != 1 or 'has the focus' not in out, f'{step}: exit {code}: {out[-200:]}'
    yield 'WM_CHAR' in p.heard(), 'the letters went to the frame'

N, P = 'Net forms', 'Net wpf'
def menus(name, *steps, old=False, **more): case('menu_' + name, ('net forms' if steps[0] == N else 'net wpf') + (' old' if old else ''), list(steps), **more)
menus('list', N, out=['Menu "File": "Save" (Ctrl+S), "Save as...", "Refresh" (on, F5)', 'Menu "Item": "Mark as" (disabled) >, "Clear mark"', 'Menu "View": "Made on opening"'], never=['menu'], lacks=['Counted'])
menus('list_word', N, '--list', 'Counted', out=['Menu "Item": "Mark as" (disabled) > ["Counted", "Missing"], "Clear mark"'], never=['menu'])
menus('late', N, '--click', 'Made on opening', want={'menu': 'Made on opening'})
menus('dots', N, '--click', 'File > Save as', want={'menu': 'Save as...'})
menus('disabled', N, '--click', 'Counted', code=1, never=['menu'], out=['"Item > Mark as > Counted" is disabled now'])
menus('enabled', N, '--click', 'Cable drum', '--click', 'Item > Mark as > Counted', want={'file': 'Cable drum', 'menu': 'Counted'})
menus('strip', N, '--click', 'Tools > More > Deep entry', want={'strip': 'Deep entry'})
menus('strip_open', N, '--click', 'Tools', '--click', 'Export page', want={'strip': 'Export page'}, out=['the menu "Tools" has "Export page" (Ctrl+E), "More" >'])
menus('strip_old', N, '--click', 'Tools > More > Deep entry', old=True, want={'strip': 'Deep entry'})
menus('strip_wrong', N, '--click', 'Tools > Nothing', code=1, never=['strip'], out=['has no entry "Nothing". Its entries are "Export page" (Ctrl+E), "More" >'])
menus('strip_twice', N, '--click', 'Help me > Same name', code=1, never=['strip'], out=['has 2 entries "Same name"'])
menus('twice', N, '--click', 'Item > Same', code=1, never=['menu'], out=['2 menu entries match "Item > Same", and nothing tells them apart'])
menus('wpf', P, '--click', 'File > Save', want={'wpf menu': '_Save'})
menus('wpf_deep', P, '--click', 'File > Recent > second.txt', want={'wpf menu': 'second.txt'})
menus('wpf_twice', P, '--click', 'File > Export page', '--click', 'Edit > Bold', want={'wpf menu': 'Bold'})
menus('wpf_open', P, '--click', 'File', out=['the menu "File" has "Save" (Ctrl+S), "Export page", "Print" (disabled), "Recent" >'], never=['wpf menu'])
menus('wpf_disabled', P, '--click', 'File > Print', code=1, never=['wpf menu'], out=['"File > Print" is disabled now'])
menus('wpf_direct', P, '--click', 'Direct', want={'wpf menu': 'Direct'})
menus('wpf_unknown', P, '--click', 'Bold', code=1, never=['wpf menu'], out=['--click "File" shows what is in it (menus: "File", "Edit")'])

def right(name, kind, *steps, **more): case('right_' + name, kind, list(steps), **more)
right('classic', 'classic', C, '--right', 'second.txt', '--click', 'Open', want={'chosen': 911, 'Files': 1}, out=['its menu has "Open" (Enter), "Paste" (disabled), "More" >, "Close"', 'clicked "second.txt > Open" in the menu'])
right('dots', 'classic', C, '--right', 'second.txt', '--click', 'Open...', want={'chosen': 922})
right('not_in_it', 'classic', C, '--right', 'second.txt', '--click', 'Apply', code=1, never=['Apply'], out=['the open menu of "second.txt" has no entry "Apply", so nothing was clicked. It has "Open", "Paste"'])
right('then_button', 'classic', C, '--right', 'second.txt', '--click', 'Button "Apply"', want={'chosen': 0, 'Apply': 0})
right('window', 'classic', C, '--right', 'Loud', code=1, never=['key down'], out=['no menu has opened'])
right('wpf_place', 'net wpf', P, '--look', '--right', '300,300', code=1, out=['a place in a WPF app opens its menu only for the real mouse'])
right('deep', 'classic', C, '--right', 'second.txt', '--click', 'More > Deep entry', want={'chosen': 913})
right('front', 'classic', C, '--right', 'Apply', '--click', 'Open', want={'chosen': 911, 'context of': 'Apply'})
right('disabled', 'classic', C, '--right', 'Apply', '--click', 'Paste', code=1, want={'chosen': 0}, out=['"Apply > Paste" is disabled now'])
right('twice', 'classic', C, '--right', 'Apply', '--click', 'Twice', code=1, want={'chosen': 0}, out=['2 entries of the menu of "Apply" match'])
right('none', 'classic', C, '--right', 'Locked', code=1, never=['context of'], out=['no usable control "Locked"'])
right('silent', 'classic', C, '--right', 'Quiet', code=1, never=['chosen'], out=['no menu has opened'])
right('field', 'classic', C, '--right', 'Notes', out=['right-clicked Document "Notes"', '; its menu has '])
right('strip', 'net forms', N, '--right', 'Press me', '--click', 'Copy it', want={'strip': 'Copy it'}, never=['press'], out=['its menu has "Copy it", "Not now" (disabled), "Further" >'])
right('strip_deep', 'net forms', N, '--right', 'Press me', '--click', 'Further', '--click', 'Deeper', want={'strip': 'Deeper'}, out=['the menu "Press me > Further" has "Deeper"'])
right('row', 'net forms', N, '--right', 'Tool box', '--click', 'Rename', want={'renamed': 'Tool box'})
right('leaf', 'net forms', N, '--right', 'South', '--click', 'Fold up', want={'folded': 'South'})
right('wpf', 'net wpf', P, '--right', 'Press me', '--click', 'Copy it', want={'wpf menu': 'Copy it'}, never=['wpf press'])
right('wpf_deep', 'net wpf', P, '--right', 'Press me', '--click', 'Further > Deeper', want={'wpf menu': 'Deeper'})
right('wpf_row', 'net wpf', P, '--right', 'Town 3', '--click', 'Visit', want={'wpf visit': 'Town 3', 'wpf menu': 'Visit'})

def double(name, kind, *steps, **more): case('double_' + name, kind, list(steps), **more)
double('list', 'classic', C, '--double', 'second.txt', want={'opened': 1}, out=['double-clicked ListItem "second.txt"'])
double('box', 'classic', C, '--double', 'Green', want={'Color twice': 1})
double('place', 'classic', C, '--look', '--double', '700,500', want={'downs': 2}, never=['second press a double click'], out=['double-clicked at 700,500'])
double('row', 'net forms', N, '--double', 'Tool box', want={'activated': 'Tool box'})
double('wpf_place', 'net wpf', P, '--look', '--double', '300,300', code=1, out=['only from the real mouse', 'nothing was sent'])
double('wpf', 'net wpf', P, '--double', 'Press me', code=1, never=['wpf press'], out=['only from the real mouse', 'nothing was sent'])
double('page', 'app', A, '--double', 'Twice', want={'twice': 2})

@review
def double_ignored():
    """A double click on a place that does nothing: the step must not say that it worked."""
    p = Program('net forms'); still = in_picture(p, 270, 390); code, out, _ = ui(N, '--look', '--double', still); yield code != 1 or 'the double-click at ' + still + ' was sent, but the window looks the same as before' not in out, f'exit {code}: {out[-300:]}'

@review
def double_name():
    """In a table only the name of a file takes the click, and in a list whose names can be changed it is no text but a field."""
    p = Program('classic'); u.SendMessageW(w.HWND(p.h), 0x8003, 0, 0); code, out, _ = ui(C, '--double', 'twin.txt#2'); yield code or p.heard().get('opened') != 1, f'exit {code}, {p.heard().get("opened")}: {out[-300:]}'

@review
def double_user():
    """While the user types in the program, it gets no double click."""
    p = Program('classic'); code, out, _ = ui(C, '--double', 'second.txt', more=types_on(p)); yield code != 1 or 'the user is typing in this program' not in out or 'opened' in p.heard(), f'exit {code}: {out[-300:]}'

@review
def right_closes():
    """A context menu lies over the windows of the user, so it closes at the end. The next run opens it again for an entry."""
    for kind, title, name, entry, heard, closed in ('classic', C, 'second.txt', 'Open', ('chosen', 911), ('chosen', 0)), ('net forms', N, 'Press me', 'Copy it', ('strip', 'Copy it'), ('strip closed', 1)), ('net wpf', P, 'Press me', 'Copy it', ('wpf menu', 'Copy it'), ('wpf closed', 1)):
        p = Program(kind); open_ones = lambda: sum(u.IsWindowVisible(w.HWND(h)) and pid_of(h) == p.wire.pid and not text(u.GetClassNameW, h).startswith('UAC') for h in R.all_windows()); n = open_ones()
        code, out, _ = ui(title, '--right', name); yield code or not wait(lambda: open_ones() == n and p.heard().get(closed[0]) == closed[1], 1), f'{kind}: exit {code}, {open_ones()} windows, not {n}, {p.heard().get(closed[0])}: {out[-300:]}'
        code, out, _ = ui(title, '--list', entry); code, out, _ = ui(title, '--click', entry); yield code or not wait(lambda: p.heard().get(heard[0]) == heard[1] and open_ones() == n, 1), f'{kind}: exit {code}, {p.heard().get(heard[0])}, {open_ones()} windows, not {n}: {out[-300:]}'
        code, out, _ = ui(title, '--click', entry); yield code != 1, f'{kind}: the entry a second time: exit {code}: {out[-300:]}'; p.end()

@review
def right_other_row():
    """The list has changed since the menu was open: the entry is not for the row that stands there now."""
    for name, i in ('second.txt', 1), ('twin.txt#1', 0):
        p = Program('classic'); u.SendMessageW(w.HWND(p.h), 0x8003, 0, 0) if i == 0 else None; code, out, _ = ui(C, '--right', name); yield code, f'{name}: exit {code}: {out[-300:]}'
        u.SendMessageW(w.HWND(p.heard()['Files window']), 0x1008, i, 0); heard = len(p.all())  # LVM_DELETEITEM
        code, out, _ = ui(C, '--click', 'Open'); yield code != 1 or 'is not there any more, so its menu did not open' not in out or 'chosen' in dict(p.all()[heard:]), f'{name}: exit {code}, {p.all()[heard:]}: {out[-300:]}'; p.end()

@review
def right_place_later():
    """Something else can stand at a place in a later run, so an entry of its menu needs the same run as the right click."""
    for look in [], ['--look']:
        p = Program('classic'); at = in_picture(p, 670, 137); code, out, _ = ui(C, '--look', '--right', at); yield code or 'its menu has "Open"' not in out, f'exit {code}: {out[-300:]}'
        u.SendMessageW(w.HWND(p.heard()['Files window']), 0x1008, 0, 0); heard = len(p.all()); ui(C, *look) if look else None  # LVM_DELETEITEM
        code, out, _ = ui(C, '--click', 'Close'); yield code != 1 or 'Put both into one run' not in out or 'chosen' in dict(p.all()[heard:]), f'{look}: exit {code}, {p.all()[heard:]}: {out[-300:]}'; p.end()

@review
def right_more_rows():
    """A menu was for one row. More are chosen since then, and its entry would be for all of them."""
    p = Program('net forms'); ui(N, '--right', 'Tool box'); ui(N, '--set', 'Work lamp', 'on', session='another'); code, out, _ = ui(N, '--click', 'Rename')
    yield code != 1 or '2 are chosen now' not in out or 'renamed' in p.heard(), f'exit {code}, {p.heard().get("renamed")}: {out[-300:]}'
    code, out, _ = ui(N, '--right', 'Tool box', '--click', 'Rename'); yield code or '2 rows are chosen, and the menu is for all of them' not in out, f'both of them: exit {code}: {out[-300:]}'

@review
def right_late():
    """The program is busy, so its menu comes when the step has given up. It closes all the same."""
    p = Program('net wpf', 'busy'); open_ones = lambda: sum(u.IsWindowVisible(w.HWND(h)) and pid_of(h) == p.wire.pid and not text(u.GetClassNameW, h).startswith('UAC') for h in R.all_windows()); n = open_ones()
    code, out, _ = ui(P, '--right', 'Press me'); time.sleep(2); yield open_ones() != n or 'wpf closed' not in p.heard(), f'exit {code}, {open_ones()} windows, not {n}: {out[-300:]}'

@review
def right_or_bar():
    """A path that begins like an entry of the last menu can be one of the menu bar: that gets it, and when both have it, none does."""
    S = 'Shell test'; p = Program('classic', 600, S); ui(S, '--right', 'second.txt'); code, out, _ = ui(S, '--click', 'More > Zoom'); yield code or not wait(lambda: p.heard().get('menu') == 905, 1), f'the bar: exit {code}, {p.heard().get("menu")}: {out[-300:]}'
    ui(S, '--right', 'second.txt', '--click', 'More'); heard = len(p.all()); code, out, _ = ui(S, '--click', 'More > Deep entry'); yield code != 1 or 'in the menu bar too' not in out or 'chosen' in dict(p.all()[heard:]), f'both: exit {code}, {p.all()[heard:]}: {out[-300:]}'

def names_of_shells():
    """What this Windows calls the entry "Open PowerShell window here" of File Explorer, and PowerShell itself."""
    name = ctypes.create_unicode_buffer(200); assert not ctypes.windll.shlwapi.SHLoadIndirectString('@shell32.dll,-8508', name, 200, None)
    code = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; @((New-Object -ComObject Shell.Application).NameSpace('shell:AppsFolder').Items() | ? Path -like '*\\powershell.exe')[0].Name"
    return name.value.replace('&', ''), subprocess.run(['powershell', '-NoProfile', '-Command', code], capture_output=True, encoding='utf-8', creationflags=HIDE).stdout.strip()

@review
def menu_terminal():
    """An entry that opens a terminal is for the user only, by its name in the language of Windows. The name of the terminal itself is one only in a menu for files, as "Open with"."""
    here, shell = names_of_shells(); S = 'Shell test'; p = Program('classic', 600, S, shell); took = lambda: [e for e in p.all() if e[0] == 'menu' or e[0] == 'chosen' and e[1]]
    code, out, _ = ui(S, '--right', 'second.txt'); yield code or f'"{here}"' not in out or f'"{shell}"' not in out, f'the list: exit {code}: {out[-400:]}'
    for steps in ['--click', here], ['--right', 'second.txt', '--click', here], ['--right', 'second.txt', '--click', shell], ['--click', 'File > ' + here], ['--key', 'page', 'ctrl+t']:
        code, out, _ = ui(S, *steps); yield code != 1 or 'REFUSED: "' not in out or 'can run commands' not in out or took(), f'{steps}: exit {code}, {took()}: {out[-400:]}'
    code, out, _ = ui(S, '--right', 'second.txt', '--click', here + ' too'); yield code or not wait(lambda: took() == [['chosen', 920]], 1), f'a harmless one: exit {code}, {took()}: {out[-300:]}'; p.end()
    for name, want in (here, 1), (here + ' too', 0):  # by a key, and by keys that go to it from another entry
        for keys in [name, 'enter'], ['Edit', 'right enter']:
            q = Program('net wpf', 'entry:' + name); code, out, _ = ui(P, '--key', *keys); time.sleep(.3); yield code != want or ('REFUSED: "' in out) != bool(want) or ('wpf menu' in q.heard()) == bool(want), f'{keys} to "{name}": exit {code}, {q.heard().get("wpf menu")}: {out[-300:]}'; q.end()
    p = Program('classic', 600, C, shell); code, out, _ = ui(C, '--right', 'second.txt', '--click', shell); yield code or not wait(lambda: took() == [['chosen', 921]], 1), f'no menu for files: exit {code}, {took()}: {out[-300:]}'

@review
def right_or_button():
    """An entry of the last menu has the name of a button: in a later run the step chooses neither."""
    p = Program('net forms'); ui(N, '--right', 'Tool box'); p.end(); p = Program('classic'); ui(C, '--right', 'second.txt'); heard = len(p.all())
    code, out, _ = ui(C, '--click', 'Remove'); yield code != 1 or 'and it is a control of the window too' not in out or 'chosen' in dict(p.all()[heard:]), f'exit {code}: {out[-400:]}'
    code, out, _ = ui(C, '--click', 'second.txt > Remove'); yield code or not wait(lambda: p.heard().get('chosen') == 916, 1), f'the menu: exit {code}, {p.heard().get("chosen")}: {out[-300:]}'
    ui(C, '--right', 'second.txt'); code, out, _ = ui(C, '--click', 'Apply'); code, out, _ = ui(C, '--click', 'Open'); yield code != 1, f'another step has come after the menu: exit {code}: {out[-300:]}'

@review
def right_user():
    """While the user types in the program, no menu opens there."""
    p = Program('classic'); code, out, _ = ui(C, '--right', 'second.txt', more=types_on(p)); yield code != 1 or 'the user is typing in this program' not in out or p.heard().get('context of'), f'exit {code}: {out[-300:]}'

@review
def menu_closes():
    """A menu that a run has opened lies over the windows of the user, so it closes at the end. The next run still knows its entries."""
    for kind, title, top, entry, key in ('forms', N, 'Tools', 'Export page', 'strip'), ('wpf', P, 'File', 'Export page', 'wpf menu'):
        p = Program('net ' + kind); open_ones = lambda: sum(u.IsWindowVisible(w.HWND(h)) and pid_of(h) == p.wire.pid and not text(u.GetClassNameW, h).startswith('UAC') for h in R.all_windows()); n = open_ones()  # Windows adds its sign of the keyboard language on a hidden desktop
        code, out, _ = ui(title, '--click', top); yield code or not wait(lambda: open_ones() == n, 1), f'{kind}: exit {code}, {open_ones()} windows, not {n}: {out[-200:]}'
        code, out, _ = ui(title, '--click', entry); time.sleep(.2); yield code or p.heard().get(key) != entry, f'{kind}: exit {code}, {p.heard().get(key)}: {out[-300:]}'; p.end()

@review
def menu_never_answered():
    """An entry closes its menu and then keeps the program busy. A new window shows that it has worked, and without one nobody knows, so the run stops there."""
    p = Program('net blocks', 'plain', at=net('app_blocks')); code, out, ms = ui('Blocks test', '--click', 'Tools > Load', '--click', 'Count'); yield code or p.all().count(['invoke', 'Load']) != 1 or p.heard().get('count') != 1, f'with a window: exit {code} after {ms} ms, heard {p.all()}: {out[-400:]}'
    code, out, ms = ui('Blocks test', '--click', 'Tools > Slow entry', '--look'); yield code != 1 or 'has not answered for 2 s' not in out or ['invoke', 'Slow entry'] not in p.all(), f'without: exit {code} after {ms} ms, heard {p.all()}: {out[-400:]}'

@review
def menu_closed_entry():
    """An entry that an earlier run has shown, also in an error, is found by its name alone, also when the menus have windows with a title. Not one that no output has shown, and a control of the window with the name comes first."""
    p = Program('net wpf titled'); X = 'app_net'
    code, out, _ = ui(X, '--click', 'File > Recent > first.txt'); yield code or not wait(lambda: p.heard().get('wpf menu') == 'first.txt', 1), f'the path: exit {code}: {out[-300:]}'
    heard = len(p.all()); code, out, _ = ui(X, '--click', 'Export page'); yield code != 1 or len(p.all()) > heard, f'not shown yet: exit {code}: {out[-300:]}'
    code, out, _ = ui(X, '--click', 'File', '--click', 'Recent'); yield code or 'the menu "File > Recent" has "first.txt", "second.txt"' not in out, f'the menus: exit {code}: {out[-300:]}'
    code, out, _ = ui(X, '--click', 'first.txt'); yield code or 'clicked "File > Recent > first.txt" in the menu' not in out or not wait(lambda: len(p.all()) > heard, 1), f'its name: exit {code}: {out[-300:]}'
    heard = len(p.all()); code, out, _ = ui(X, '--click', 'second.txt'); yield code != 1 or len(p.all()) > heard, f'the disabled button: exit {code}: {out[-300:]}'; p.end()
    p = Program('net wpf'); code, out, _ = ui(P, '--click', 'File > Recent > frist.txt'); yield code != 1 or 'Its entries are "first.txt", "second.txt"' not in out, f'a wrong entry: exit {code}: {out[-300:]}'
    for name, entry in ('first.txt', 'first.txt'), ('Recent > second.txt', 'second.txt'): code, out, _ = ui(P, '--click', name); yield code or not wait(lambda: p.heard().get('wpf menu') == entry, 1), f'{name}, which the error has shown: exit {code}, {p.heard().get("wpf menu")}: {out[-300:]}'

@review
def list_closes():
    """The list that a click opens lies over the windows of the user, so it closes at the end of the run. Until then an entry of it can be clicked."""
    p = Program('forms'); open_ones = lambda: sum(u.IsWindowVisible(w.HWND(h)) and pid_of(h) == p.wire.pid and not text(u.GetClassNameW, h).startswith('UAC') for h in R.all_windows()); n = open_ones()
    code, out, _ = ui(W, '--click', 'Quality'); yield code or not wait(lambda: open_ones() == n, 1) or 'the list of "Quality" is closed again' not in out, f'exit {code}, {open_ones()} windows, not {n}: {out[-300:]}'
    code, out, _ = ui(W, '--click', 'Quality', '--click', 'High'); time.sleep(.2); yield code or p.heard().get('wpf Quality') != 'High', f'exit {code}, {p.heard().get("wpf Quality")}: {out[-300:]}'

@review
def short_texts():
    """A short text is there at once: no wait for letters that have come already, also when the hint of an editor goes away or an old text is replaced."""
    p = Page('app_page.html', 'app', A); ui(A, '--list')
    for name, text, most in ('Message to all', 'Hello', 1800), ('Copies', '25', 2800):  # the second one is emptied three times first, in 1.2 s
        runs = [ui(A, '--type', name, text) for _ in range(3)]; yield any(code for code, *_ in runs) or min(ms for *_, ms in runs) > most, f'{name}: {[(code, ms) for code, _, ms in runs]}: {runs[-1][1][-300:]}'
    p.end()

@review
def menu_two_windows():
    """Two windows of a program have the same menu: a step does not choose one of them. And a menu of another program is none of this one."""
    p, q = Program('net forms'), Program('net forms'); u.SetWindowTextW(w.HWND(q.h), 'The second'); told = lambda: [x.heard().get('menu', x.heard().get('strip')) for x in (p, q)]
    for name in 'File > Save', 'Clear mark', 'Tools > Export page': code, out, _ = ui('app_net', '--click', name); yield code != 1 or '2 menu entries match' not in out or 'in "The second"' not in out or any(told()), f'{name}: exit {code}, {told()}: {out[-300:]}'
    code, out, _ = ui('The second', '--click', 'File > Save'); time.sleep(.2); yield code or told() != [None, '&Save'], f'one of them: exit {code}, {told()}: {out[-300:]}'
    code, out, _ = ui('Net forms', '--click', 'Tools > Export page'); time.sleep(.2); yield code or told() != ['Export page', '&Save'], f'one of them, no classic menu: exit {code}, {told()}: {out[-300:]}'; p.end(); q.end()
    p, q = Program('net wpf'), small('One'); ui(P, '--click', 'File'); code, out, _ = ui('One', '--click', 'Export page'); yield code != 1 or 'no usable control "Export page"' not in out, f'the menu of another program: exit {code}: {out[-300:]}'

def keys(name, kind, *steps, **more): case('keys_' + name, 'net ' + kind, [N if kind == 'forms' else P, *steps], **more)
keys('enter', 'forms', '--key', 'Work lamp', 'enter', want={'file': 'Work lamp', 'activated': 'Work lamp'})
keys('enter_tree', 'forms', '--key', 'South', 'enter', want={'open': 'South'}, never=['closed'])
keys('shortcut', 'forms', '--key', 'page', 'ctrl+s', want={'menu': '&Save'}, out=['clicked "File > Save" in the menu'])
keys('function', 'forms', '--key', 'Files', 'F5', want={'menu': 'Refresh'})
keys('unknown', 'forms', '--key', 'page', 'ctrl+q', code=1, never=['menu', 'strip'], out=['no menu entry that is known has the keys "ctrl+q"', 'offhandy hands'])
case('keys_usual_forms', 'net forms usual', [N, '--key', 'page', 'ctrl+z'], code=1, out=['so nothing was sent. Perhaps you mean Button "Undo last"'])
case('keys_usual_wpf', 'net wpf small usual', [P, '--key', 'page', 'ctrl+c'], code=1, out=['so nothing was sent. Perhaps you mean Button "Copy row"'])
case('keys_usual_not_near', 'net wpf small usual', [P, '--key', 'page', 'ctrl+a'], code=1, out=['so nothing was sent'], lacks=['Gallery'])  # it looks a little like "Select All"
keys('strip', 'forms', '--click', 'Tools', '--key', 'page', 'ctrl+e', want={'strip': 'Export page'})
keys('strip_closed', 'forms', '--key', 'page', 'ctrl+e', want={'strip': 'Export page'}, out=['clicked "Tools > Export page" in the menu'])
keys('wpf_closed', 'wpf', '--key', 'Place', 'ctrl+s', want={'wpf menu': '_Save'}, out=['clicked "File > Save" in the menu'], never=['wpf place'])
keys('enter_field', 'wpf', '--enter', 'Place', 'the new place', want={'wpf place': 'the new place'})
keys('scroll', 'wpf', '--key', 'Towns', 'end', '--list', 'Town 500', out=['scrolled List "Towns" to 100 %', 'ListItem "Town 500"'], never=['wpf town'])
keys('scroll_down', 'wpf', '--key', 'Town 2', 'pagedown', out=['scrolled List "Towns" to 1 %'], never=['wpf town'])

def in_picture(p, x, y):
    """A place of the client area of a window, as it is in the picture of the whole window."""
    at = w.POINT(x, y); u.ClientToScreen(w.HWND(p.h), ctypes.byref(at)); left, top, *_ = p.rect(); return f'{at.x - left},{at.y - top}'

@review
def place_click():
    """A2: a click at a place in the picture of a window that is not Chromium. The window shows whether it took it, and the step says it when not."""
    p = Program('net forms'); green, still, title = in_picture(p, 60, 225), in_picture(p, 270, 390), '200,12'
    code, out, _ = ui(N, '--look', '--click', green); yield code or p.heard().get('down') != '50,25' or f'clicked at {green}' not in out, f'exit {code}, {p.heard().get("down")}: {out[-300:]}'
    code, out, _ = ui(N, '--look', '--click', still); yield code != 1 or 'looks the same as before' not in out, f'a place that does nothing: exit {code}: {out[-300:]}'
    code, out, _ = ui(N, '--look', '--click', title); yield code != 1 or 'is the frame' not in out, f'the title bar: exit {code}: {out[-300:]}'
    code, out, _ = ui(N, '--look', '--click', 'Press me', '--click', in_picture(p, 60, 375)); yield code or p.heard().get('press') != 1, f'a button by its place: exit {code}: {out[-300:]}'
    code, out, _ = ui(N, '--look', '--click', in_picture(p, 404, 409)); yield code or p.heard().get('inside') != 1, f'a button on a page of tabs: exit {code}: {out[-300:]}'; p.end()
    p = small('Busy'); code, out, _ = ui('Busy', '--look', '--click', in_picture(p, 600, 400)); yield code != 1 or p.heard().get('downs') != 1 or 'was sent, but then: ' not in out or 'look before you repeat it' not in out, f'a window that is busy with the click: exit {code}, {p.heard()}: {out[-300:]}'; p.end()

@review
def place_click_under_mouse():
    """The mouse of the user is over the program, and could turn a button that stays down into a drag and drop. So the button goes up at once. Then nothing tells whether the program has held the mouse, and a click that changes nothing fails, also on the cell that is chosen already."""
    p = Program('net sheet'); u.SetWindowPos(w.HWND(p.h), w.HWND(0), 0, 0, 0, 0, 0x11); time.sleep(.3); cell = in_picture(p, 60, 92)
    code, out, _ = ui(SH, '--look', '--click', cell); yield code or 'the window took the click, but looks the same as before' not in out, f'the mouse is elsewhere: exit {code}: {out[-300:]}'
    cursor(ENGINE[0].pid)  # at 0,0
    code, out, _ = ui(SH, '--look', '--click', cell); engine(); yield code != 1 or 'the window looks the same as before' not in out or 'The mouse of the user is over this program' not in out, f'the mouse is there: exit {code}: {out[-300:]}'

@review
def scroll():
    """--scroll moves a list, a page or a table that a program draws itself, also when the row with the name is out of sight by then, and never turns a value."""
    p = Program('net forms')
    for _ in 1, 2: code, out, _ = ui(N, '--scroll', 'Person 2', 'down'); yield code or 'scrolled Table' not in out or 'stood there' in out, f'a table: exit {code}: {out[-300:]}'
    p.end(); p = Program('classic'); code, out, _ = ui(C, '--scroll', 'Slider "Limit"', 'down'); yield code != 1 or 'a wheel would change it' not in out or 'Limit' in p.heard(), f'a slider: exit {code}: {out[-300:]}'
    code, out, _ = ui(C, '--scroll', 'sideways'); yield code != 1 or 'takes down, up, top or bottom' not in out, f'no way: exit {code}: {out[-300:]}'; p.end()
    p = Page('hard.html', 'app', H); ui(H, '--list'); code, out, _ = ui(H, '--scroll', 'Entries', 'bottom', '--scroll', 'down'); yield code or '+ Button "Open entry 100"' not in out or 'scrolled List "Entries" to 100 %; it was at 0 %' not in out or 'scrolled Document "Test hard page"' not in out or 'stood there' in out, f'a page: exit {code}: {out[-600:]}'; p.end()

@review
def drag():
    """A drag between two places in a picture: a drawing, a splitter, the border of a column and a slider. The program sees the way, and the button goes up at its end."""
    p = Program('net forms'); at = lambda x, y: in_picture(p, x, y)
    code, out, _ = ui(N, '--look', '--drag', at(60, 275), at(150, 325)); heard = p.heard(); yield code or heard.get('thing') != '110,110' or heard.get('moves', 0) < 10 or f'dragged {at(60, 275)} to {at(150, 325)}; the window looks different there now' not in out, f'a drawing: exit {code}, {heard}: {out[-300:]}'
    code, out, _ = ui(N, '--look', '--drag', at(424, 479), at(484, 479)); yield code or p.heard().get('split') != 140, f'a splitter: exit {code}, {p.heard().get("split")}: {out[-300:]}'
    code, out, _ = ui(N, '--look', '--drag', at(341, 52), at(381, 52)); yield code or p.heard().get('column') not in range(155, 166), f'a column: exit {code}, {p.heard().get("column")}: {out[-300:]}'
    code, out, _ = ui(N, '--look', '--drag', at(270, 390), at(300, 400)); yield code != 1 or 'the window looks the same as before' not in out, f'a place that does nothing: exit {code}: {out[-300:]}'
    code, out, _ = ui(N, '--look', '--drag', '200,12', at(300, 400)); yield code != 1 or 'is the frame' not in out, f'the title bar: exit {code}: {out[-300:]}'; p.end()

@review
def drag_slider():
    p = Program('classic'); x, y = 310 + 13 + (200 - 26) * 30 // 210, 345
    code, out, _ = ui(C, '--look', '--drag', in_picture(p, x, y), in_picture(p, x + 80, y)); yield code or p.heard().get('Limit', 0) not in range(130, 180), f'exit {code}, {p.heard().get("Limit")}: {out[-300:]}'; p.end()

@review
def drag_carried():
    """A drag and drop of Windows gets Esc as soon as it begins, and what a program carries that way for sure is refused before the press."""
    p = Program('net forms'); at = lambda x, y: in_picture(p, x, y)
    code, out, _ = ui(N, '--look', '--drag', at(140, 225), at(150, 325)); heard = p.heard(); yield code != 1 or heard.get('carry') != 'None' or 'dropped' in heard or 'it got Esc and has ended' not in out, f'exit {code}, {heard}: {out[-300:]}'
    code, out, _ = ui(N, '--look', '--drag', at(60, 275), at(150, 325)); yield code or p.heard().get('thing') != '110,110', f'the next drag: exit {code}, {p.heard()}: {out[-300:]}'; p.end()
    p = Program('net forms')
    for start in 'Work lamp', 'Files', 'Folders', at(250, 72), 'South', at(190, 50), 'Person 2': code, out, _ = ui(N, '--look', '--drag', start, at(60, 325)); heard = p.heard(); yield code != 1 or any(key in heard for key in ('carry', 'file', 'tree', 'up')) or 'so nothing was dragged' not in out, f'{start}: exit {code}, {heard}: {out[-300:]}'
    p.end()

@review
def drag_wpf():
    p = Program('net wpf'); code, out, _ = ui(P, '--drag', 'Place', 'Towns'); yield code != 1 or 'only from the real mouse' not in out, f'exit {code}: {out[-300:]}'
    code, out, _ = ui(P, '--look', '--drag', in_picture(p, 50, 441), in_picture(p, 150, 441)); yield code != 1 or 'only from the real mouse' not in out or 'wpf down' in p.heard(), f'by places: exit {code}: {out[-300:]}'; p.end()

@review
def drag_nameless():
    """A text field and rows without a name, a page of Chromium in another window, and a button: all refused before the press."""
    p = small('Drags', wide=700, high=500); at = lambda x, y: in_picture(p, x, y); refused = 'so nothing was dragged'
    code, out, _ = ui('Drags', '--look', '--drag', at(240, 310), at(300, 310)); yield code != 1 or refused not in out, f'a text field: exit {code}: {out[-300:]}'
    code, out, _ = ui('Drags', '--look', '--drag', at(500, 320), at(600, 350)); yield code != 1 or refused not in out or 'down' in p.heard(), f'Chromium: exit {code}, {p.heard()}: {out[-300:]}'; p.end()
    p = Program('net drags'); at = lambda x, y: in_picture(p, x, y)
    code, out, _ = ui('Net drags', '--look', '--drag', at(340, 145), at(340, 270)); yield code != 1 or refused not in out or 'drawn' in p.heard(), f'a row: exit {code}, {p.heard()}: {out[-300:]}'
    for start in 'Delete all', at(30, 150): code, out, _ = ui('Net drags', '--look', '--drag', start, at(30, 100)); yield code != 1 or refused not in out or 'deleted' in p.heard(), f'a button, {start}: exit {code}, {p.heard()}: {out[-300:]}'
    p.end()

@review
def drag_ignored():
    """What the mouse alone lights up, a clock and a message of the program are no sign that it took the drag."""
    p = Program('net drags'); at = lambda x, y: in_picture(p, x, y)
    code, out, _ = ui('Net drags', '--look', '--drag', at(50, 50), at(230, 50)); yield code != 1 or 'looks the same as before' not in out, f'lights: exit {code}: {out[-300:]}'
    code, out, _ = ui('Net drags', '--look', '--drag', at(50, 240), at(230, 240)); yield code != 1 or 'asked' not in p.heard() or 'a window of the program has opened or closed' not in out, f'a message: exit {code}, {p.heard()}: {out[-300:]}'; p.end()
    p = Program('net drags', 'clock'); at = lambda x, y: in_picture(p, x, y)
    for n in range(6): code, out, _ = ui('Net drags', '--look', '--drag', at(50, 100), at(230, 100)); yield code != 1 or 'FAILED' not in out, f'a clock, {n}: exit {code}: {out[-300:]}'
    p.end()

@review
def drag_moved():
    """The window moves while the step waits for its end: the place is another one then, and nothing is pressed."""
    p = small('Drags', wide=700, high=500); code, out, _ = ui('Drags', '--look', '--click', 'Late', '--drag', in_picture(p, 300, 270), 'The late text'); yield code != 1 or 'has moved' not in out or 'so nothing was done' not in out or 'down' in p.heard(), f'exit {code}, {p.heard()}: {out[-300:]}'; p.end()

@review
def drag_broken_off():
    """The program is so slow that the drag is broken off, and begins a drag and drop only when the mouse goes back: the release does not drop it."""
    p = Program('net drags'); code, out, _ = ui('Net drags', '--look', '--drag', in_picture(p, 40, 325), in_picture(p, 200, 325)); wait(lambda: 'carry' in p.heard(), 5); yield code != 1 or p.heard().get('carry') != 'None' or 'dropped' in p.heard(), f'exit {code}, {p.heard()}: {out[-300:]}'; p.end()

@review
def drag_lets_go():
    """The window under the mouse goes away on the way, and the one in its place gets the end of the press."""
    p = small('Drags', wide=700, high=500); code, out, _ = ui('Drags', '--look', '--drag', in_picture(p, 500, 220), in_picture(p, 560, 250)); yield code != 1 or 'released' not in p.heard(), f'exit {code}, {p.heard()}: {out[-300:]}'; p.end()

@review
def place_click_wpf():
    """WPF asks Windows where the mouse is, and ignores such a click. Then the step must not say that it worked."""
    p = Program('net wpf'); green = in_picture(p, 50, 441)
    code, out, _ = ui(P, '--look', '--click', green); yield code != 1 or 'looks the same as before' not in out, f'exit {code}, {p.heard().get("wpf down")}: {out[-300:]}'; p.end()

@review
def place_click_restless():
    """A window that changes by itself looks different after a click that it has ignored too, so the step says that this is no proof."""
    p = Program('classic'); u.FindWindowExW.restype = w.HWND; label, go = u.FindWindowExW(w.HWND(p.h), None, 'Static', 'User name'), [True]
    def tick():
        while go[0]: u.SendMessageW(w.HWND(label), 0xC, 0, ctypes.create_unicode_buffer(str(time.time()))); time.sleep(.02)
    threading.Thread(target=tick, daemon=True).start(); code, out, _ = ui(C, '--look', '--click', in_picture(p, 600, 500)); go[0] = False
    yield code or 'it also changes by itself' not in out, f'exit {code}: {out[-300:]}'

@review
def modal_command():
    """14: a menu command that opens a modal box has worked."""
    p = small('One'); code, out, _ = ui('One', '--click', 'About', '--click', 'Confirm'); yield code or p.heard().get('menu') != 903, f'exit {code}: {out[-300:]}'

@review
def hangs_at_done():
    """15: a window that hangs at --done goes back when it answers again."""
    p = small('One'); cover(); was = p.rect(); ui('One', '--click', 'Headset'); there = p.rect(); p.post(HANG, 6); time.sleep(.2); ui('--done')
    yield there == was, 'it was not shown'; yield not wait(lambda: p.rect() == was, 15), f'it stood at {was}, and is at {p.rect()} now'

@review
def goes_back_for_the_last():
    """Two sessions work in one window: it goes back when the one that has used it last is done."""
    p = small('One'); over = cover(); was = p.rect(); ui('One', '--click', 'Headset'); there = p.rect(); ui('One', '--click', 'Headset', session='other'); ui('--done'); still = p.rect(); ui('--done', session='other')
    yield there == was or still != there or p.rect() != was, f'it stood at {was}, then at {there}, after --done of the first at {still}, of the second at {p.rect()}'

@review
def goes_back_during_every():
    """16: a window goes back after its time, also while another session looks again and again."""
    os.environ['OFFHANDY_CLOSE_AFTER'] = '8'; engine(); del os.environ['OFFHANDY_CLOSE_AFTER']; p = small('One'); over = cover(); was = p.rect(); ui('One', '--click', 'Headset'); there = p.rect(); t = time.time(); run = Run('The cover', '--wait', 'Never', '1', '--every', '2', '.3', session='other')
    yield there == was, 'it was not shown'; back = wait(lambda: p.rect() == was, 20); took = time.time() - t; yield not back, f'after {took:.0f} s it is still at {p.rect()}'; yield back and took < 5, f'it went back after {took:.0f} s'; run.result(); engine()

@review
def no_name():
    """17: steps without a window."""
    p = small('One'); code, out, _ = ui('--click', 'Headset'); yield code != 1 or 'WINDOW' not in out or 'List' in p.heard(), f'exit {code}: {out[-200:]}'; code, out, _ = ui(); yield code or 'One' not in out, f'the list of windows: exit {code}'; code, out, _ = ui('--list'); yield code or 'One' not in out, f'--list alone: exit {code}: {out[-200:]}'

@review
def names_fail_soon():
    """A name that is not there fails before its 5 s are over when nothing is on its way: no step came before it, and the window stands still. After a click it gets its time."""
    kinds = ('classic', C, 'Apply', ['--set', 'Notes', 'new']), ('net forms', N, 'Press me', []), ('net wpf', P, 'Press me', ['--set', 'Place', 'new'])
    programs = [Program(kind) for kind, *_ in kinds]; time.sleep(16)  # for 15 s a program can still load
    for p, (kind, title, name, fills) in zip(programs, kinds):
        ui(title, '--list'); few = f'there is only one, Button "{name}". Use the name without a number'; no = 'no usable control'
        calm = None if kind == 'net wpf' else True  # its long lists are looked through for the name first, which can take longer on a busy PC
        tests = [(['--click', 'Nowhere at all'], no, calm), (['--click', name + '#2'], few, True), ([*fills, '--click', name + '#2'], few, True)]
        if kind == 'classic':
            tests += [(['--click', 'pply'], no, True), (['--click', 'Aply'], 'Perhaps you mean Button "Apply"', True), (['--click', 'Edit "Apply"'], 'Perhaps you mean Button "Apply"', True), (['--click', 'Locked'], no, True), (['--set', 'Read only', 'x'], no, True), (['--type', 'Secrt', 'x'], no, True), (['--click', 'Remove#3'], 'there are only 2', True)]
            tests += [(['--click', name, '--click', name + '#2'], few, False), (['--click', name, '--click', 'Nowhere at all'], no, False)]
        for steps, words, soon in tests:
            for _ in range(3 if soon else 1):  # on a busy PC the looks alone can take 5 s
                code, out, ms = ui(title, *steps)
                if ms < 5000: break
            yield code != 1 or words not in out or 'Secret' in out or 'recorded' in out and '#2' in steps[-1] or soon not in (None, ms < 5000), f'{kind}, {steps}: exit {code} after {ms} ms: {out[-300:]}'
        if kind == 'classic': yield any(key in p.heard() for key in ('Locked', 'Read only', 'Secret', 'Remove1', 'Remove2')), f'the app heard {p.heard()}'
        p.end()

@review
def program_name():
    """The file name of a program can hold signs that nobody sees or that turn the text around: the list of windows shows none of them."""
    file = os.path.join(WORK, 'odd\u202e\u200bname.exe'); shutil.copy(net(), file); p = subprocess.Popen([file, os.path.join(WORK, 'odd.txt'), 'wpf'], creationflags=HIDE); out = ['']
    def listed(): out[0] = ui()[1]; return 'name: "' in out[0]
    yield not wait(listed, 20) or any(c in out[0] for c in '\u202e\u200b'), f'{out[0]!r}'; p.kill(); p.wait()

@review
def front_works():
    """The app of the job is in front, and the user only moves the mouse: every kind of step works there."""
    for kind, title, steps, want in (
            ('classic', C, ['--click', 'Apply', '--click', 'Enable cap', '--set', 'User name', 'Ada', '--key', 'Notes', 'end backspace', '--set', 'City', 'Rome', '--double', 'Green', '--click', 'File > Save copy', '--right', 'second.txt', '--click', 'Open'], {'Apply': 0, 'Enable cap': 1, 'User name taken': 'Ada', 'Notes': 'ol', 'City': 'Rome', 'Color twice': 1, 'menu': 902, 'chosen': 911}),
            ('net forms', N, ['--click', 'Press me', '--click', 'Tools > More > Deep entry', '--right', 'Tool box', '--click', 'Rename'], {'press': 1, 'strip': 'Deep entry', 'renamed': 'Tool box'}),
            ('net wpf', P, ['--click', 'File > Recent > second.txt', '--enter', 'Place', 'here', '--right', 'Press me', '--click', 'Further > Deeper', '--key', 'Towns', 'end'], {'wpf menu': 'Deeper', 'wpf place': 'here'})):
        p = Program(kind); comes(p.h, 1); code, out, ms = ui(title, *steps, more=is_front(p, 1)); wait(lambda: all(p.heard().get(key) == v for key, v in want.items()), 2); heard = p.heard(); yield code or any(heard.get(key) != v for key, v in want.items()), f'{kind}: exit {code} after {ms} ms, {heard}: {out[-500:]}'; p.end()
    p = Program('net forms'); comes(p.h, 1); at = lambda x, y: in_picture(p, x, y); code, out, _ = ui(N, '--look', '--click', at(60, 225), '--look', '--drag', at(60, 275), at(150, 325), '--scroll', 'Person 2', 'down', more=is_front(p, 1)); heard = p.heard()
    yield code or ['down', '50,25'] not in p.all() or heard.get('thing') != '110,110' or 'scrolled Table' not in out, f'with the messages of a mouse: exit {code}, {heard}: {out[-500:]}'; p.end()
    p = Page('more.html', 'app', M); ui(M, '--tap', 'Clickable words'); comes(p.h, 1); code, out, _ = ui(M, '--type', 'Long text', 'some words', '--key', 'Long text', 'backspace', '--click', 'Bold text', '--set', 'Amount', '7', more=is_front(p, 1)); time.sleep(.3)
    yield code or p.heard().get('num') != '7' or p.heard().get('long') != 9, f'a page: exit {code}, {p.heard()}: {out[-400:]}'; p.end()

@review
def front_waits():
    """The user has pressed a key in the app a second ago: the step waits until they have paused for 3 s, and that is no slow step."""
    p = Program('classic'); comes(p.h)
    for steps, key, v in (['--click', 'Apply'], 'Apply', 0), (['--key', 'Notes', 'end backspace'], 'Notes', 'ol'), (['--set', 'City', 'Rome'], 'City taken', 'Rome'):
        code, out, ms = ui(C, *steps, more=is_typing(p, 1000)); yield code or not 1500 < ms < 6000 or not wait(lambda: p.heard().get(key) == v, 1) or 'slow step' in out, f'{steps}: exit {code} after {ms} ms, {p.heard().get(key)}: {out[-300:]}'
    code, out, ms = ui(C, '--click', 'Enable cap', more=types_on(p)); yield code or p.heard().get('Enable cap') != 1, f'a box needs no pause: exit {code} after {ms} ms: {out[-300:]}'

@review
def front_number():
    """The text cursor of the user is in a number field that tells its limits, and they type: the step waits for a pause, and without one it leaves their number alone. It needs no pause when their cursor is elsewhere."""
    p = Page('app_page.html', 'app', A); ui(A, '--tap', 'Seats'); comes(p.h); code, out, ms = ui(A, '--set', 'Seats', '7', more=types_on(p)); time.sleep(.3); yield code != 1 or 'the user is typing in this program' not in out or 'seats' in p.heard(), f'they type on: exit {code} after {ms} ms, {p.heard()}: {out[-300:]}'
    code, out, ms = ui(A, '--set', 'Seats', '7', more=is_typing(p, 1000)); time.sleep(.3); yield code or not 1500 < ms < 6000 or p.heard().get('seats') != '7', f'they pause: exit {code} after {ms} ms, {p.heard()}: {out[-300:]}'
    ui(A, '--tap', 'Taker'); code, out, ms = ui(A, '--set', 'Seats', '9', more=types_on(p)); time.sleep(.3); yield code or p.heard().get('seats') != '9', f'they type elsewhere: exit {code} after {ms} ms, {p.heard()}: {out[-300:]}'

@review
def front_types_on():
    """The user types on and on in the app: the step gives up after 10 s, and nothing was sent."""
    p = Program('classic'); before = len(p.all())
    for steps in ['--click', 'Apply'], ['--enter', 'User name', 'x'], ['--key', 'Notes', 'end backspace']: code, out, ms = ui(C, *steps, more=types_on(p)); yield code != 1 or 'the user is typing in this program' not in out or 'had begun' in out or not 9500 < ms < 19000 or p.all()[before:], f'{steps}: exit {code} after {ms} ms, {p.all()[before:]}: {out[-300:]}'

@review
def front_types_into_it():
    """The user begins to type while a text goes into the field that has the focus: their letters and those of the job do not mix. When their keys have changed nothing there, the rest comes after the pause."""
    words = 'word ' * 600
    for theirs in 'XYZ', '':
        p = Page('more.html', 'app', M); ui(M, '--tap', 'Long text'); comes(p.h, 1); run = Run(M, '--type', 'page', words, more=is_front(p, 1)); yield not wait(lambda: p.heard().get('long', 0) > 40, 10), 'no letter has come'
        types_in(p); [u.PostMessageW(w.HWND(R.User.active(u.GetWindowThreadProcessId(w.HWND(p.h), None))[1]), 0x102, ord(c), 1) for c in theirs]; code, out, ms = run.result(); long = p.heard()['long']; shows = re.search(r'Edit "Long text" = "([^"]*)"', ui(M, '--list', 'Long text')[1])[1]
        if theirs: yield code != 1 or 'the user has come to Edit "Long text" after ' not in out or not re.search(r'after \d+ letters', out) or not re.fullmatch(r'(word ){8,}\w*XYZ', shows), f'exit {code} after {ms} ms: ...{shows[-60:]!r}: {out[-300:]}'
        else: yield code or ms < 3000 or long != len(words), f'no letter of theirs: exit {code} after {ms} ms, {long} letters: {out[-300:]}'
        p.end()

@review
def front_types_between_keys():
    """The user begins to type between two keys of a step: the rest is not sent, because nobody knows what their keys have done there."""
    p = Program('classic'); comes(p.h, 1); notes = u.FindWindowExW(w.HWND(p.h), None, 'Edit', 'old'); run = Run(C, '--key', 'Notes', 'end ' * 250 + 'backspace', more=is_front(p, 1)); yield not notes or not wait(lambda: u.SendMessageW(w.HWND(notes), 0xB0, 0, 0), 20), 'no key has come'  # EM_GETSEL
    types_in(p); began = time.time(); code, out, _ = run.result(); ms = round(1000 * (time.time() - began))
    yield code != 1 or 'The step had begun already, so look before you repeat it' not in out or 'recorded' in out or 'Notes' in p.heard() or ms > 15000, f'exit {code} after {ms} ms, {p.heard()}: {out[-300:]}'

@review
def front_other_window():
    """Another window of the program is in front: a click would take the focus from it, so the step fails at once, also when the user only reads there."""
    p = Program('both'); heard = p.heard(); mine, field, thread = heard['window'], heard['field'], heard['thread']; u.SendMessageW(w.HWND(mine), 0x8001, 0, 0)
    for steps in ['--click', 'Apply'], ['--set', 'City', 'Rome']: code, out, ms = ui(C, *steps, more=[f'--offhandy-front={mine}', '--offhandy-idle=60']); yield code != 1 or 'the user is working in this program' not in out or ms > 5000 or R.User.active(thread) != (mine, field), f'{steps}: exit {code} after {ms} ms, the focus is in {R.User.active(thread)}, not {(mine, field)}: {out[-300:]}'

@review
def front_stays_active():
    """The window in front is the active one: it is not told so, and --done does not end that."""
    p = small('One', CHROMIUM); told = lambda: [e for e in p.all() if e[0] in ('WM_ACTIVATE', 'WM_NCACTIVATE')]; comes(p.h, 1); before = told(); ui('One', '--key', 'page', 'enter', more=is_front(p, 1)); yield told() != before, f'a step told it {told()[len(before):]}'
    ui('--done', more=is_front(p, 1)); time.sleep(.3); yield told() != before, f'--done told it {told()[len(before):]}'

@review
def front_taken():
    """The app has taken the front itself, and the user gets it back a moment later: until then --done does not tell the app that it is inactive."""
    p = small('One', CHROMIUM); told = lambda: [e for e in p.all() if e[0] in ('WM_ACTIVATE', 'WM_NCACTIVATE')]
    user = small('Film', 'AppTest', 900, 80, 300, 200); comes(user.h, 300); ui('One', '--key', 'page', 'enter', more=is_front(user, 300)); acted = told(); comes(p.h, 300); before = told(); ui('--done', more=is_front(p, 300)); time.sleep(.3); yield not acted or told() != before, f'it had taken the front, and --done told it {told()[len(before):]} after {before}'

@review
def front_dialog_stays():
    """A click in the app in front opens a dialog: that keeps the front, also when Windows has not told that the user came to the app."""
    p, user = Program('classic'), small('Film', 'AppTest', 900, 80, 300, 200); given = lambda: next(wire for wire in WIRES if wire.who == 'engine').calls().get('engine: NtUserSetForegroundWindow', 0)
    comes(user.h); before = given(); code, out, _ = ui(C, '--click', 'Ask', more=is_front(p, 1)); dialog = window('A question'); comes(dialog, 1); yield code or not dialog or given() != before, f'exit {code}, given back {given() - before} times: {out[-200:]}'
    code, out, _ = ui(C, '--click', 'Confirm', more=[f'--offhandy-front={dialog}', '--offhandy-idle=1']); yield code or not wait(lambda: p.heard().get('Confirm') == 1, 1), f'the dialog: exit {code}: {out[-200:]}'

@review
def front_cursor_stays():
    """A field gets a text as if it had the focus for a moment. The one that really has it keeps its text cursor, and another one does not take the focus."""
    p = Program('classic'); thread = p.heard()['thread']; field = u.FindWindowExW(w.HWND(p.h), None, 'Edit', None); [u.PostMessageW(w.HWND(field), m, 1, 0x50005) for m in (0x201, 0x202)]; time.sleep(.3)
    def cursor_in(): info = (ctypes.c_size_t * 9)(); ctypes.cast(info, ctypes.POINTER(ctypes.c_uint32))[0] = ctypes.sizeof(info); u.GetGUIThreadInfo(thread, info); return info[2], info[6]
    yield cursor_in() != (field, field), f'the test has no focus: {cursor_in()}, not {field}'
    for name, cursor in ('Edit "Proxy"', field), ('User name', 0): code, out, _ = ui(C, '--set', name, 'Ada', more=is_front(p, 1)); time.sleep(.2); told = p.heard().get(name.split('"')[-2:][0] + ' taken'); yield code or told != 'Ada' or cursor_in() != (field, cursor), f'{name}: exit {code}, taken: {told}, focus and cursor are in {cursor_in()}, not {(field, cursor)}: {out[-200:]}'

@review
def front_open_menu():
    """The user has a menu of the app open: a look at its menus does not make the app change them."""
    p = Program('classic'); comes(p.h, 1); told = lambda: sum(what == 'menu opens' for what, _ in p.all()); ui(C, '--list', 'save', more=is_front(p, 1)); yield not told(), 'the app does not tell it'
    files = p.heard()['Files window']; u.PostMessageW(w.HWND(files), 0x7B, files, 0x500050); yield not wait(lambda: p.heard().get('context of') == 'Files', 3), 'no menu is open'; time.sleep(.3); before = told()
    code, out, _ = ui(C, '--list', 'save', more=is_front(p, 1)); yield code or 'Save copy' not in out or told() != before, f'exit {code}, told {told() - before} times: {out[-200:]}'; u.PostMessageW(w.HWND(p.h), 0x1F, 0, 0)

@review
def for_the_user_only():
    """Nothing reads a window that runs commands or belongs to a program around Claude, or works in it. And it does not stand in the way of another one with such a title."""
    shell, other = small('Shell', 'ConsoleWindowClass'), small('Shellfish'); host = u.CreateWindowExW(0, 'STATIC', 'Around Claude', 0x10CF0000, 10, 10, 300, 200, None, None, None, None)
    for steps in ['--list'], ['--read'], ['--look'], ['--click', 'Box'], ['--key', 'page', 'enter']:
        for name, words in ('Shell', 'can run commands'), ('Around Claude', 'is where an AI agent runs'): code, out, _ = ui(name, *steps); yield code != 1 or f'REFUSED: "{name}"' not in out or words not in out or 'Box' in shell.heard(), f'{name} {steps}: exit {code}: {out[-300:]}'
    code, out, _ = ui('hell', '--click', 'Box'); yield code or 'Box' not in other.heard() or 'Box' in shell.heard(), f'two titles with the name: exit {code}: {out[-300:]}'; u.DestroyWindow(w.HWND(host))

@review
def window_by_file():
    """A program is found by the names in its file when no title and no program has the name: only the one program that fits, and none that is for the user only."""
    p = Program('net forms'); missed = 'no open window matches "'
    for name in 'harbour', 'Quay tools': code, out, _ = ui(name, '--list', 'Press'); yield code or 'Button "Press me"' not in out or f'note: no window is called "{name}", but the program app_net is "' not in out, f'{name}: exit {code}: {out[-300:]}'
    for name in 'Harbour planner', 'Quay': code, out, _ = ui(name, '--close'); time.sleep(.3); yield code != 1 or 'only the file of app_net has that name, so "Net forms" was not closed' not in out or not u.IsWindow(w.HWND(p.h)), f'--close {name}: exit {code}: {out[-300:]}'
    code, out, _ = ui('arbour', '--list'); yield code != 1 or missed not in out, f'inside a word: exit {code}: {out[-300:]}'
    titled = small('Harbour'); code, out, _ = ui('Harbour', '--list'); yield code or 'Press me' in out or 'Window "Harbour"' not in out, f'a title comes first: exit {code}: {out[-300:]}'; titled.end()
    for file in 'Other planner', 'Codex':
        own = os.path.join(WORK, file + '.exe'); shutil.copy(net(), own); q = Program('net wpf small', at=own)
        code, out, _ = ui('Harbour', '--click', 'Press me'); yield code != 1 or missed not in out or 'press' in p.heard() or 'wpf press' in q.heard(), f'and {file}: exit {code}: {out[-300:]}'
        if file == 'Codex': p.end(); code, out, _ = ui('Harbour', '--click', 'Press me'); yield code != 1 or missed not in out or 'wpf press' in q.heard(), f'only {file}: exit {code}: {out[-300:]}'
        q.end()

@review
def page_before_file():
    """The title of a page of the session means that page, also when the file of an open program has the same name. Another name in the file still finds the program."""
    p = Program('net forms'); ui('--open', R.BASE + 'app_page.html?case=titled&title=Harbour%20planner', session='pages')
    code, out, _ = ui('Harbour planner', '--click', 'After the tab', session='pages'); yield code or 'clicked Button "After the tab"' not in out or 'app_net' in out, f'the page: exit {code}: {out[-300:]}'
    code, out, _ = ui('Quay tools', '--click', 'Press me', session='pages'); yield code or not wait(lambda: 'press' in p.heard(), 1), f'the program: exit {code}: {out[-300:]}'
    n = str(p.heard()); ui('page', '--open', R.BASE + 'app_page.html?case=titled&title=Quay%20tools%20-%20Port', session='pages')
    code, out, _ = ui('Quay tools', '--click', 'Press me', session='pages'); time.sleep(.3); yield code != 1 or 'nothing was done' not in out or 'The program app_net is "Quay tools' not in out or 'means it: "Net forms"' not in out or str(p.heard()) != n, f'a part of the title of a page is in the name of the program too: exit {code}, {p.heard()}: {out[-500:]}'
    code, out, _ = ui('Net forms', '--list', 'Press', session='pages'); yield code or 'Button "Press me"' not in out, f'that title: exit {code}: {out[-300:]}'
    code, out, _ = ui('Quay tools', '--list', session='pages'); yield code or 'After the tab' not in out or 'Press me' in out, f'a look at that page: exit {code}: {out[-300:]}'; ui('page', '--close', session='pages')

@review
def other_agents():
    """Nothing reads a window in which another AI agent runs, or works in it: its text would be an order to that agent."""
    for file in 'Codex', 'Antigravity', 'Antigravity IDE', 'Cursor', 'short':
        own = os.path.join(WORK, file.replace('short', 'Antigravity') + '.exe'); shutil.copy(net(), own)
        if file == 'short': name = ctypes.create_unicode_buffer(1024); k.GetShortPathNameW(own, name, 1024); own = name.value  # ANTIGR~1.EXE, where the drive has such names
        p = Program('net forms', at=own)
        for steps in ['--list'], ['--read'], ['--look'], ['--click', 'Press me'], ['--right', 'Press me'], ['--double', 'Press me'], ['--close']:
            code, out, _ = ui(N, *steps); yield code != 1 or 'REFUSED: "Net forms"' not in out or 'is where an AI agent runs' not in out or 'press' in p.heard() or not u.IsWindow(w.HWND(p.h)), f'{file} {steps}: exit {code}: {out[-300:]}'
        p.end()

@review
def start():
    """--start opens an app of the Start menu behind the others, or takes the window that it has. Here only classic ones: Windows would show one from the Store on the desktop of the user."""
    code = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; $all = (New-Object -ComObject Shell.Application).NameSpace('shell:AppsFolder').Items(); foreach ($file in 'charmap', 'powershell') { @($all | ? Path -like \"*\\$file.exe\")[0].Name }"
    name, shell = subprocess.run(['powershell', '-NoProfile', '-Command', code], capture_output=True, encoding='utf-8', creationflags=HIDE).stdout.split('\n')[:2]; user = small('One'); old = R.all_windows(); away = ['--offhandy-front=0', '--offhandy-idle=300']  # else it counts what the real user does
    new = lambda: [h for h in R.all_windows() if h not in old and u.IsWindowVisible(w.HWND(h)) and text(u.GetWindowTextW, h)]
    for steps, words in (['--start', name[0] + name[2] + name[1] + name[3:]], f'Perhaps you mean app "{name}"'), (['--start', shell], 'REFUSED'), (['One', '--start', name], 'stands first'), (['--list', 'x', '--start', name], 'stands first'):
        code, out, _ = ui(*steps, more=away); yield code != 1 or words not in out or new(), f'{steps}: exit {code}, new {new()}: {out[-300:]}'
    code, out, _ = ui('--start', name, '--list', more=away); mine = new(); yield code or f'started "{name}" behind' not in out or 'ComboBox' not in out or len(mine) != 1, f'exit {code}, new {mine}: {out[-400:]}'
    if not mine: return
    yield above(mine[0], user.h), 'it covers the window of the user'
    title = text(u.GetWindowTextW, mine[0]); code, out, _ = ui('--start', name, '--list', session='another', more=away); yield code or 'is open already' not in out or f'later runs: "{title}"' not in out or new() != mine, f'the second time: exit {code}, new {new()}: {out[-300:]}'
    code, out, _ = ui('--start', name, '--close', session='another', more=away); yield code != 1 or 'was open before this run' not in out or new() != mine, f'--close for one that was open: exit {code}, new {new()}: {out[-300:]}'
    for other in 'charmap', 'charmap.exe': code, out, _ = ui('--start', other, more=away); yield code or f'"{name}" is open already' not in out or new() != mine, f'by its program, {other}: exit {code}, new {new()}: {out[-300:]}'  # the same in every language
    code, out, _ = ui(title, '--list'); yield code or 'ComboBox' not in out, f'by its title: exit {code}: {out[-200:]}'; u.PostMessageW(w.HWND(mine[0]), 0x10, 0, 0); yield not wait(lambda: not new(), 5), 'it did not close'
    run = Run('--start', name, '--wait', 'Never', '.5', '--every', '1', '.3', more=away); mine = wait(new); yield not mine, 'with --every: no window'; time.sleep(4); yield new() != mine, f'after some looks: {new()}, not {mine}'
    for h in mine: u.PostMessageW(w.HWND(h), 0x10, 0, 0)  # the user closes it, and no look opens it again
    yield not wait(lambda: not new(), 5) or wait(new, 6), 'a look has opened the app again'; code, out, _ = run.result(); yield code != 1 or 'no open window matches' not in out, f'with --every: exit {code}: {out[-400:]}'
    for h in new(): u.PostMessageW(w.HWND(h), 0x10, 0, 0)

AWAY = ['--offhandy-front=0', '--offhandy-idle=300']  # else it counts what the real user does
class Opener:
    """A copy of the program of app_opens.cs. With `ends`, documents that end so belong to it, for this user and as long as the case runs."""
    def __init__(self, name, ends=None, exe=None):
        self.exe, self.key = os.path.join(FILES, name), None; shutil.copy(exe or net('app_opens'), self.exe); self.starts()
        if ends:
            kind = f'Offhandy.Test{ends}'; self.key = [rf'Software\Classes\{ends}', rf'Software\Classes\{kind}']
            R.winreg.SetValue(R.winreg.HKEY_CURRENT_USER, self.key[0], 1, kind); R.winreg.SetValue(R.winreg.HKEY_CURRENT_USER, self.key[1] + r'\shell\open\command', 1, f'"{self.exe}" "%1"'); OPENERS.append(self)
    def log(self): return open(self.exe + '.log', encoding='utf-8').read().splitlines() if os.path.exists(self.exe + '.log') else []
    def starts(self): return [line.split('|')[1:] for line in self.log() if line.startswith('start')]
    def windows(self): return [h for h in R.all_windows() if u.IsWindowVisible(w.HWND(h)) and text(u.GetWindowTextW, h) and file_of(h) == self.exe.lower()]
    def close(self):
        for h in self.windows(): u.PostMessageW(w.HWND(h), 0x10, 0, 0)
        wait(lambda: not self.windows(), 5)
    def end(self):
        for process, file, _ in R.programs(0x1001):
            if file == self.exe.lower(): k.TerminateProcess(process, 1)
        for part in (self.key[0], *(self.key[1] + more for more in (r'\shell\open\command', r'\shell\open', r'\shell', ''))) if self.key else (): R.winreg.DeleteKey(R.winreg.HKEY_CURRENT_USER, part)
        self.key = None
FILES, OPENERS = os.path.join(WORK, 'files to open åß日'), []
def file_of(h):
    process, name, size = ctypes.c_void_p(k.OpenProcess(0x1000, False, pid_of(h))), ctypes.create_unicode_buffer(1024), w.DWORD(1024); k.QueryFullProcessImageNameW(process, 0, name, ctypes.byref(size)); k.CloseHandle(process); return name.value.lower()
def document(name, words='a text', mark=None):
    path = os.path.join(FILES, name); os.makedirs(os.path.dirname(path), exist_ok=True); open(path, 'w', encoding='utf-8').write(words)
    if mark: open(path + ':Zone.Identifier', 'w').write(f'[ZoneTransfer]\nZoneId={mark}\n')
    return path
def link(name, to, arguments=''):
    path = os.path.join(FILES, name); code = """$first = $env:FIRST; $l = (New-Object -ComObject WScript.Shell).CreateShortcut($first); $l.TargetPath = $env:SystemRoot; $l.Save(); Move-Item -LiteralPath $first $env:LINK
$l = (New-Object -ComObject Shell.Application).NameSpace((Split-Path $env:LINK)).ParseName((Split-Path $env:LINK -Leaf)).GetLink; $l.Path = $env:TO; $l.Arguments = $env:MORE; $l.Save()"""  # the first object knows only the letters of one language
    subprocess.run(['powershell', '-NoProfile', '-Command', code], env=dict(os.environ, FIRST=os.path.join(WORK, 'first.lnk'), LINK=path, TO=to, MORE=arguments), creationflags=HIDE, check=True); return path
def opens(test):
    """A case with programs and files of its own. What it has started ends with it, and its kinds of files are gone. Runs side by side take turns: the user has only one program for each kind."""
    def run():
        with open(os.path.join(tempfile.gettempdir(), 'offhandy-kinds.lock'), 'a') as turn:
            def mine():
                try: msvcrt.locking(turn.fileno(), msvcrt.LK_NBLCK, 1); return True
                except OSError: return False
            assert wait(mine, 600), 'another run holds the kinds of files'
            yield from alone()
    def alone():
        wait(lambda: shutil.rmtree(FILES, ignore_errors=True) or not os.path.exists(FILES)); os.makedirs(FILES)  # a program that has just ended holds its file for a moment
        try: yield from test()
        finally:
            for one in OPENERS: one.end()
            OPENERS.clear()
    run.__name__, run.__doc__ = test.__name__, test.__doc__; return review(run)

@opens
def start_path():
    """--start with the path of a program, of a document, or of a link to one: it opens behind the others, and the next steps work there."""
    user = small('One'); its = Opener('Own opener.exe', '.offhandytest'); song = document('My café - 日本 (2).offhandytest', 'new'); folder = FILES
    code, out, ms = ui('--start', its.exe, more=AWAY); mine = its.windows(); yield code or 'started "Own opener" behind the windows of the user. WINDOW for later runs: "Opener"' not in out or len(mine) != 1 or its.starts() != [['', folder]], f'a program: exit {code}, {its.log()}: {out[-400:]}'
    yield ms > 5000, f'a quick program took {ms} ms'
    if not mine: return
    yield above(mine[0], user.h), 'it covers the window of the user'
    code, out, _ = ui('--start', its.exe.replace('\\', '/'), '--click', 'Mixer', more=AWAY); yield code or 'clicked Mixer' not in its.log() or '"Own opener" is open already' not in out or its.windows() != mine or len(its.starts()) != 1, f'the second time: exit {code}, {its.log()}: {out[-400:]}'
    u.SetWindowPos(w.HWND(user.h), None, 0, 0, 0, 0, 0x13); code, out, _ = ui('--start', song, more=AWAY); new = [h for h in its.windows() if h not in mine]; yield code or 'opened "My café - 日本 (2).offhandytest" behind the windows of the user' not in out or 'does not name' in out or len(new) != 1 or its.starts()[1:] != [[song, folder]], f'a document in a new window: exit {code}, {its.log()}: {out[-500:]}'
    yield not new or above(new[0], user.h), 'the document covers the window of the user'
    for what, path in ('the document', song), ('a link to it', link('To it.lnk', song)):
        code, out, _ = ui('--start', path, '--click', 'Stop', more=AWAY); yield code or 'is open already, as the title of its window says' not in out or len(its.starts()) != 2 or len(its.windows()) != 2, f'{what} is open: exit {code}, {its.log()}: {out[-400:]}'
    code, out, _ = ui('--start', song, '--close', more=AWAY); yield code != 1 or 'was open before this run' not in out, f'--close for one that was open: exit {code}: {out[-300:]}'
    its.close(); short = link('To the program.lnk', its.exe); code, out, _ = ui('--start', short, '--close', more=AWAY); yield code or 'started "Own opener"' not in out or 'closed "Opener"' not in out or its.windows(), f'a link to a program, and --close: exit {code}, {its.log()}: {out[-400:]}'

@opens
def start_path_inside():
    """The program is open and takes the document into its window. When nothing shows that, the step does not claim it."""
    its = Opener('Inside.exe', '.offhandytest'); ui('--start', its.exe, more=AWAY); mine = its.windows(); song = document('song.offhandytest')
    code, out, _ = ui('--start', song, '--click', 'Mixer', more=AWAY); yield code or 'opened "song.offhandytest" in a window that its program had open before. WINDOW for later runs: "song.offhandytest - Opener"' not in out or its.windows() != mine or 'clicked Mixer' not in its.log(), f'exit {code}, {its.log()}: {out[-400:]}'
    other = document(r'other\song 2.offhandytest'); n = len(its.starts()); code, out, _ = ui('--start', other, more=types_on(type('', (), dict(h=mine[0])))); yield code != 1 or 'the user is typing in this program' not in out or len(its.starts()) != n, f'the user types there: exit {code}, {its.log()}: {out[-300:]}'
    beside = Opener('Beside.exe'); there = document('there.offhandytest'); subprocess.Popen([beside.exe, there]); wait(beside.windows); code, out, _ = ui('--start', there, more=AWAY); yield code or '"there.offhandytest" is open already' not in out or len(its.starts()) != n, f'it is open in another program of the folder: exit {code}, {its.log()}: {out[-300:]}'
    here = document('here.offhandytest', 'new'); small('here.offhandytest - Opener'); code, out, _ = ui('--start', here, more=AWAY); yield code or 'opened "here.offhandytest" behind' not in out or len(its.starts()) != n + 1, f'a window of any other program has the title: exit {code}, {its.log()}: {out[-300:]}'
    beside.end(); code, out, ms = ui('--start', document('lost.offhandytest', 'ignored'), secs=100, more=AWAY); yield code != 1 or '"lost.offhandytest" was opened, but in 60 s no new window has come, and the title of none names it. The windows of the program are "' not in out or '"song.offhandytest - Opener"' not in out, f'nothing shows it: exit {code} after {ms} ms: {out[-400:]}'

@opens
def start_path_late():
    """A picture without a frame stands there for 8 s before the window. A title that does not name the file is told."""
    its = Opener('Late.exe', '.offhandytest'); code, out, ms = ui('--start', document('late.offhandytest', 'splash'), '--click', 'Mixer', more=AWAY); yield code or ms < 8000 or 'WINDOW for later runs: "late.offhandytest - Opener"' not in out or 'clicked Mixer' not in its.log(), f'exit {code} after {ms} ms, {its.log()}: {out[-400:]}'
    its.close(); code, out, _ = ui('--start', document('odd.offhandytest', 'nameless', mark=3), '--click', 'Mixer', more=AWAY); yield code or 'its title does not name the file' not in out or its.log()[-1] != 'clicked Mixer', f'a title without the name: exit {code}, {its.log()}: {out[-400:]}'

@opens
def start_path_refused():
    """A path is no way around a rule, and nothing starts."""
    ran = os.path.join(FILES, 'ran.txt'); its = Opener('Tool.exe', '.offhandytest'); vault = Opener('KeePass.exe', '.offhandyvault'); web = Opener('chrome.exe', '.offhandyweb'); agent = Opener('Codex.exe'); script = Opener('pythonw.exe', '.offhandyscript')
    manifest = document('admin.manifest', '<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0"><trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="requireAdministrator"/></requestedPrivileges></security></trustInfo></assembly>')
    admin = os.path.join(FILES, 'Admin.exe'); lib = os.path.join(os.environ['SystemRoot'], r'Microsoft.NET\Framework64\v4.0.30319\csc.exe'); subprocess.run([lib, '/nologo', '/target:winexe', '/out:' + admin, '/win32manifest:' + manifest, os.path.join(T, 'app_opens.cs')], creationflags=HIDE, check=True, capture_output=True)
    with R.winreg.OpenKey(R.winreg.HKEY_LOCAL_MACHINE, r'SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System') as rules: asks = all(R.winreg.QueryValueEx(rules, name)[0] for name in ('EnableLUA', 'ConsentPromptBehaviorAdmin'))  # both can be off, as on the machines of GitHub: then nothing asks the user
    marked = os.path.join(FILES, 'Marked.exe'); shutil.copy(its.exe, marked); open(marked + ':Zone.Identifier', 'w').write('[ZoneTransfer]\nZoneId=3\n'); plain = document('plain.offhandytest'); system = os.path.join(os.environ['SystemRoot'], 'System32')
    runs = [(document('a' + end, f'@echo x> "{ran}"'), 'REFUSED', 'can run commands when it opens') for end in ('.bat', '.cmd', '.ps1', '.js', '.vbs', '.msi', '.reg', '.url', '.hta', '.scr', '.py')]
    for path, *words in [*runs, (runs[0][0] + '.', 'can run commands'), (document('b.offhandyscript'), 'REFUSED'), (link('Script.lnk', runs[0][0]), 'can run commands when it opens'),
                         (system + r'\cmd.exe', 'REFUSED: "cmd"', 'can run commands'), (link('Prompt.lnk', system + r'\cmd.exe'), 'REFUSED: "cmd"'), (sys.executable, 'can run commands'), (vault.exe, 'holds the passwords'), (document('b.offhandyvault'), 'REFUSED: "KeePass", which opens "b.offhandyvault", holds the passwords'), (agent.exe, 'is where an AI agent runs'),
                         *[(admin, 'wants more rights')] * asks, (marked, 'REFUSED: "Marked.exe" is a program from the internet'), (link('Marked.lnk', marked), 'is a program from the internet'), (web.exe, 'use chrome --open URL'), (document('b.offhandyweb'), 'opens in the user\'s Chrome', 'was not opened'),
                         (document('b.offhandynone'), 'Windows does not tell which program opens "b.offhandynone"'), (document('none'), 'Windows does not tell which program opens "none"'), (link('Options.lnk', its.exe, '--flag'), 'the link "Options.lnk" also tells its program what to do'),
                         (its.exe + ' --flag', 'takes only a path and nothing after it', 'was not started with "--flag"'), (f'"{its.exe}" --flag', 'takes only a path and nothing after it'), (r'\\server.invalid\share\a.txt', 'is on a server'), ('//server.invalid/share/a.txt', 'is on a server'), (r'\\?\UNC\server.invalid\share\a.txt', 'is on a server'), (link('Far.lnk', r'\\server.invalid\share\a.offhandytest'), 'is on a server'),
                         (plain + ':part', 'there is no'), (os.path.join(FILES, 'plein.offhandytest'), 'there is no', 'Perhaps you mean file "plain.offhandytest"'), (os.path.join(FILES, 'no folder', 'a.txt'), 'its folder is not there either'), (FILES, 'is a folder, and only Explorer opens these')]:
        old = set(R.all_windows()); code, out, _ = ui('--start', path, '--list', more=AWAY); new = [text(u.GetWindowTextW, h) for h in set(R.all_windows()) - old if u.IsWindowVisible(w.HWND(h))]; yield code != 1 or any(word not in out for word in words) or [title for title in new if title], f'{path}: exit {code}, new {new}: {out[-400:]}'
    code, out, _ = ui('--start', its.exe, '--flag', more=AWAY); yield code != 1 or 'unrecognized arguments: --flag' not in out, f'a second value: exit {code}: {out[-300:]}'
    time.sleep(1); yield os.path.exists(ran) or [name for name in os.listdir(FILES) if name.endswith('.log')], f'something was started: {os.listdir(FILES)}'

@opens
def front_step():
    """--front brings the window of the run to the front, and only when the user rests and no film is there. Windows refuses it to the engine here, so the window of the user is asked to pass it on, and the test says when it has done that."""
    user = small('Film', 'AppTest', 900, 80, 300, 200); its = Opener('Shown.exe', '.offhandytest'); song = document('song.offhandytest', 'new'); passed = lambda: [to for what, to in user.all() if what == 'front to']; given = lambda: next(wire for wire in WIRES if wire.who == 'engine').calls().get('engine: NtUserSetForegroundWindow', 0)
    def brings(*steps, its_window, idle=5):
        n = len(passed()); run = Run(*steps, more=is_front(user, idle)); wait(lambda: len(passed()) > n or not run.is_alive(), 30); h = its_window()
        if len(passed()) > n: comes(h, idle)
        code, out, _ = run.result(); return passed()[n:] == [h], code, out
    comes(user.h, 5); ok, code, out = brings('--start', song, '--front', its_window=lambda: its.windows()[0]); yield not ok or code or '"song.offhandytest - Opener" is in front of the user now' not in out, f'a document: exit {code}, {passed()}: {out[-400:]}'
    before = given(); mine = its.windows()[0]; u.NotifyWinEvent(3, w.HWND(mine), 0, 0); time.sleep(.4); yield given() != before, 'the watcher took the front back from it'
    code, out, _ = ui('song.offhandytest', '--front', more=[f'--offhandy-front={mine}']); yield code or 'is in front of the user now' not in out or given() != before, f'it is there already: exit {code}: {out[-300:]}'
    comes(user.h, 5); n = len(passed())
    for words, more in ('fills the whole screen', [*is_front(user, 300), '--offhandy-full=1']), ('has used the keyboard or the mouse all the time for 10 s', is_front(user)): code, out, ms = ui('song.offhandytest', '--front', more=more); yield code != 1 or words not in out or len(passed()) != n or given() != before, f'{words}: exit {code} after {ms} ms, {passed()}: {out[-300:]}'
    code, out, _ = ui('song.offhandytest', '--front', more=is_front(user, 5)); yield code != 1 or 'Windows did not bring "song.offhandytest - Opener" to the front' not in out or len(passed()) != n + 1, f'Windows refuses it: exit {code}, {passed()}: {out[-300:]}'
    before = given(); comes(mine, 300); yield not wait(lambda: given() != before, 5), 'after a --front that failed the window could take the front'
    comes(user.h, 5); small_one = small('Two', CHROMIUM); u.ShowWindow(w.HWND(small_one.h), 7); ok, code, out = brings('Two', '--front', '--list', 'Box', its_window=lambda: small_one.h); yield not ok or code or u.IsIconic(w.HWND(small_one.h)) or 'Button "Box"' not in out, f'minimized: exit {code}, {passed()}: {out[-400:]}'
    comes(user.h, 5); ok, code, out = brings('--open', R.BASE + 'events.html', '--front', its_window=lambda: next(iter(R.chrome_windows() - {small_one.h}), 0)); yield not ok or code or 'is in front of the user now' not in out, f'a page: exit {code}, {passed()}: {out[-400:]}'; ui('--close')

@review
def front_beside():
    """--front puts its window beside the one that the user has in front. That one stays the active one, and gets its place back, also maximized, when the other one is minimized, but not when the user has moved it. Windows refuses the front itself here."""
    start = calls(); user, other = small('Film', wide=u.GetSystemMetrics(0) - 160), small('Two'); state = lambda: (user.rect(), u.IsZoomed(w.HWND(user.h)))  # so wide that it reaches into the right part of every screen, else it need not move
    def shares(show):
        u.ShowWindow(w.HWND(user.h), show); u.ShowWindow(w.HWND(other.h), 4); u.SetWindowPos(w.HWND(other.h), None, 100, 100, 900, 600, 0x14); u.SendMessageW(w.HWND(user.h), FRONT, 0, 0); was = state(); n = len(user.all())
        ui('Two', '--front', more=is_front(user, 5)); (left, top, right, bottom), zoomed = state(); return was, n, zoomed or right > other.rect()[0] or (top, bottom) != other.rect()[1::2]
    for show in 3, 4:
        was, n, wrong = shares(show); yield wrong, f'from {was}: the window of the user is at {state()}, the other one at {other.rect()}'
        u.ShowWindow(w.HWND(other.h), 7); yield not wait(lambda: state() == was, 5), f'it went back to {state()}, not {was}'
        yield ['WM_ACTIVATE', 0] in user.all()[n:] or not u.IsWindowEnabled(w.HWND(user.h)), f'from {was}: it was not the active one all the time: {user.all()[n:]}'
    *_, wrong = shares(3); x, y, *_ = user.rect(); u.SetWindowPos(w.HWND(user.h), None, x + 100, y + 100, 0, 0, 0x15); there = state(); time.sleep(1.5); u.ShowWindow(w.HWND(other.h), 7); time.sleep(2.5); yield wrong or state() != there, f'the user moved it to {there}, and it went to {state()}'
    u.ShowWindow(w.HWND(other.h), 4); u.SetWindowPos(w.HWND(other.h), None, 100, 100, 900, 600, 0x14); ui('Two', '--size', '800x500', more=is_front(user, 5)); before = other.rect(), state(); ui('Two', '--front', more=is_front(user, 5)); yield (other.rect(), state()) != before, f'after --size, --front changed {before} to {other.rect(), state()}'
    alarm = alarms(start); yield alarm != {'engine: NtUserSetForegroundWindow': 4}, f'not one call for the front for each --front, and nothing else: {alarm}'

@review
def front_shares():
    """On a screen that is split already, --front makes room for the window that the user has in front now. It shares the left part with one that the user sees there, and each gets its first place back. Windows refuses the front itself here."""
    start = calls(); film, second, two, third = (small(title, wide=u.GetSystemMetrics(0) - 160) for title in ('Film', 'Second', 'Two', 'Third')); state = lambda p: (p.rect(), u.IsZoomed(w.HWND(p.h)))
    def ahead(p, show):
        u.ShowWindow(w.HWND(p.h), show); u.SendMessageW(w.HWND(p.h), FRONT, 0, 0)
        for other in {film, second, two, third} - {p}: u.SetWindowPos(w.HWND(other.h), w.HWND(p.h), 0, 0, 0, 0, 0x13)  # behind it: Windows does not always let it come above them
    def shares(name, user): ui(name, '--front', more=is_front(user, 5)); return state(user)
    def beside(p, other): (_, top, right, bottom), zoomed = state(p); return not zoomed and right <= other.rect()[0] and other.rect()[1] <= top < bottom <= other.rect()[3]
    for p in second, third: u.ShowWindow(w.HWND(p.h), 7)
    # the user sees the one on the left beside the one in front
    ahead(film, 3); was = state(film); shares('Two', film); ahead(second, 4); u.SetWindowPos(w.HWND(second.h), None, two.rect()[0] + 60, 100, 700, 600, 0x14); stood = state(second); shares('Third', second)
    yield not beside(second, third) or not beside(film, third) or second.rect()[3] > film.rect()[1], f'both in sight: they are at {state(second)} and {state(film)}, "Third" at {state(third)}'
    for p in third, two: u.ShowWindow(w.HWND(p.h), 7)
    yield not wait(lambda: (state(film), state(second)) == (was, stood), 5), f'they went back to {state(film)} and {state(second)}, not {was} and {stood}'
    # the one in front hides it, so it stays as it is
    ahead(film, 3); left = shares('Two', film); ahead(second, 3); shares('Third', second); yield not beside(second, third) or state(second) != left or state(film) != left, f'maximized: it is at {state(second)}, "Third" at {state(third)}, and the one behind it went from {left} to {state(film)}'
    for p in third, two: u.ShowWindow(w.HWND(p.h), 7)
    yield not wait(lambda: state(film) == state(second) == was, 5), f'they went back to {state(film)} and {state(second)}, not {was}'
    # one that --front has brought is one of the user again when they have maximized it
    u.ShowWindow(w.HWND(second.h), 7); ahead(film, 3); shares('Two', film); ahead(two, 3); shares('Third', two); yield not beside(two, third), f'"Two", maximized by the user, is at {state(two)}, "Third" at {state(third)}'
    alarm = alarms(start); yield alarm != {'engine: NtUserSetForegroundWindow': 6}, f'not one call for the front for each --front, and nothing else: {alarm}'

@review
def side_beside():
    """A page on the side screen stands beside a window of the user there, which gets its place back when the page has closed."""
    user = small('Film'); url = R.BASE + 'events.html?case=beside'; state = lambda: (user.rect(), u.IsZoomed(w.HWND(user.h)))
    def page(): r = w.RECT(); u.GetWindowRect(w.HWND(max(R.chrome_windows(), default=0)), ctypes.byref(r)); return r.left, r.top, r.right, r.bottom
    code, out, _ = ui('--open', url, more=is_front(user)); usual = page(); ui('page', '--close', more=is_front(user)); yield code, out[-300:]
    u.SetWindowPos(w.HWND(user.h), None, *usual[:2], 600, 400, 0x14); u.ShowWindow(w.HWND(user.h), 3); was = state()
    code, out, _ = ui('--open', url, more=is_front(user)); (_, _, right, _), zoomed = state(); there = page(); yield code or zoomed or right > there[0], f'exit {code}, the window of the user is at {state()}, the page at {there}, alone at {usual}'
    ui('--open', url, session='second', more=is_front(user)); yield page()[0] != there[0] or state()[0][2] != right, f'a second page is at {page()}, not at {there}'; ui('page', '--close', session='second', more=is_front(user)); time.sleep(1.5); yield state()[1], 'it went back while a page was still there'
    ui('page', '--close', more=is_front(user)); yield not wait(lambda: state() == was, 5), f'it went back to {state()}, not {was}'

@review
def closes_window():
    """--close does what the X of a window does, waits for the end and says it. It never ends a program and never answers its question."""
    p = small('One'); gone = lambda p: not u.IsWindow(w.HWND(p.h)); ends = lambda p: p.p.poll() is not None
    code, out, _ = ui('One', '--close', more=types_on(p)); yield code != 1 or 'the user is typing in this program' not in out or gone(p), f'the user types there: exit {code}: {out}'
    code, out, _ = ui('One', '--click', 'Headset', '--close'); yield code or 'closed "One"' not in out or 'still runs' in out or not gone(p) or 'told to close' not in p.heard(), f'exit {code}: {out}'
    p = small('One'); code, out, _ = ui('One', '--key', 'page', 'alt+f4'); yield code or 'closed "One"' not in out or not gone(p), f'alt+f4: exit {code}: {out}'
    code, out, _ = ui('One', '--close'); yield code != 1 or 'no open window matches "One"' not in out, f'none is open: exit {code}: {out}'
    p = small('new 1 - pyth++'); code, out, _ = ui('pyth', '--close'); yield code != 1 or 'is only a part of the title' not in out or gone(p), f'a part of a title and of the program: exit {code}: {out}'; ui('new 1 - pyth++', '--close')
    p = small('Asks'); code, out, _ = ui('Asks', '--close'); yield code != 1 or '"Asks" is still open, because it asks something in the window "The box"' not in out or 'Button "Confirm"' not in out or gone(p) or 'Confirm' in p.heard(), f'a question: exit {code}: {out}'
    code, out, _ = ui('Asks', '--close'); yield code != 1 or 'was not closed, because it waits for an answer in the window "The box"' not in out or 'Button "Confirm"' not in out or gone(p), f'the question is open: exit {code}: {out}'
    code, out, _ = ui('Asks', '--click', 'Confirm'); yield code or not wait(lambda: gone(p), 3), f'the answer: exit {code}: {out}'
    p = small('Inside'); code, out, _ = ui('Inside', '--close'); yield code != 1 or 'Answer it with --click and one of its buttons:\n  Text "Save the changes?"\n  Button "Throw away"' not in out or gone(p), f'a question in the window: exit {code}: {out}'
    p = small('Asks later'); code, out, _ = ui('Asks later', '--close'); yield code != 1 or '"Asks later" has closed, but its program asks something' not in out or 'in the window "The box"' not in out or 'Button "Confirm"' not in out, f'a question when it has gone: exit {code}: {out}'
    code, out, _ = ui('The box', '--click', 'Confirm'); yield code, f'its answer: exit {code}: {out}'; p.end()
    p = small('One more'); code, out, _ = ui('One', '--close'); yield code != 1 or '"One" is only a part of the title "One more"' not in out or gone(p), f'a part of a title: exit {code}: {out}'; ui('One more', '--close')
    p = small('*One - Notes'); code, out, _ = ui('One', '--close'); yield code or 'the mark for changes that are not saved' not in out or not gone(p), f'a name in a title: exit {code}: {out}'
    p = small('Hides'); code, out, _ = ui('Hides', '--close'); yield code or 'closed "Hides". Its program still runs without a window' not in out or ends(p), f'into the tray: exit {code}: {out}'
    for title, words in ('Shrinks', 'it has only minimized itself'), ('Stays', 'and it asks nothing'): p = small(title); code, out, _ = ui(title, '--close'); yield code != 1 or f'"{title}" is still open 5 s after it was told to close' not in out or words not in out or gone(p), f'exit {code}: {out}'
    p, q = small('Twin left'), small('Twin right'); code, out, _ = ui('Twin', '--close'); yield code != 1 or '2 open windows match "Twin", so none was closed: "Twin ' not in out or gone(p) or gone(q), f'two of them: exit {code}: {out}'
    code, out, _ = ui('Twin right', '--close'); yield code or gone(p) or not gone(q), f'one of them: exit {code}: {out}'
    p.post(HANG, 20); time.sleep(.2); code, out, _ = ui('Twin left', '--close'); yield code != 1 or 'does not answer' not in out, f'it hangs: exit {code}: {out}'
    p = small('Program Manager', 'Progman'); code, out, _ = ui('Program Manager', '--close'); yield code != 1 or 'this is the desktop of the user' not in out or 'told to close' in p.heard(), f'the desktop: exit {code}: {out}'
    p = Program('net forms'); q = small('Many'); code, out, _ = ui('Many', '--wait', 'Headset', '1', '--close', '--every', '1', '1'); yield code or 'closed "Many"' not in out or not gone(q), f'with --every: exit {code}: {out}'
    code, out, _ = ui('--close', session='empty'); yield code or 'no page open, so nothing was closed' not in out, f'no page: exit {code}: {out}'

@review
def sizes():
    """--size gives a window a state, a size, a place or both, behind the window of the user, and says what it is then."""
    p, user = small('One'), cover(); wide = lambda: (lambda l, t, r, b: (l, t, r - l, b - t))(*p.rect()); big = lambda: bool(u.IsZoomed(w.HWND(p.h))); tiny = lambda: bool(u.IsIconic(w.HWND(p.h)))
    for what, place, words in ('700x500', (80, 80, 700, 500), '700x500 at 80,80'), ('at 40,20', (40, 20, 700, 500), '700x500 at 40,20'), ('800x450 at 120, 90', (120, 90, 800, 450), '800x450 at 120,90'):
        code, out, _ = ui('One', '--size', what, more=is_front(user)); yield code or wide() != place or f'the window "One" is now {words}\n' not in out or above(p.h, user.h), f'{what}: exit {code}, {wide()}: {out[-300:]}'
    for what, state, words in ('maximize', (True, False), 'maximized'), ('maximize', (True, False), 'maximized'), ('minimize', (True, True), 'minimized'), ('restore', (True, False), 'maximized, as it was before'), ('restore', (False, False), '800x450 at 120,90'), ('minimize', (False, True), 'minimized'), ('maximize', (True, False), 'maximized'), ('minimize', (True, True), 'minimized'), ('640x480', (False, False), '640x480 at 120,90'), ('minimize', (False, True), 'minimized'), ('Restore', (False, False), '640x480 at 120,90'):
        code, out, _ = ui('One', '--size', what, more=is_front(user)); now = big() or tiny() and bool(u_flags(p.h) & 2), tiny(); yield code or now != state or f'the window "One" is now {words}\n' not in out or above(p.h, user.h), f'{what}: exit {code}, maximized and minimized {now}, over the user: {above(p.h, user.h)}: {out[-300:]}'
    code, out, _ = ui('One', '--size', '50x20'); yield code or 'which is not all that was asked for' not in out or f'{wide()[2]}x{wide()[3]} at 120,90' not in out, f'smaller than Windows allows: exit {code}, {wide()}: {out[-300:]}'
    code, out, _ = ui('One', '--size', '500x400', '--look', '--size', '620x420', '--click', 'Headset'); yield code or p.heard().get('List') != 1 or wide()[2:] != (620, 420), f'a step after it: exit {code}, {p.heard().get("List")}: {out[-300:]}'
    u.SetWindowPos(w.HWND(p.h), w.HWND(-1), 0, 0, 0, 0, 0x13); was = wide()
    for what, tiny in ('maximize', 0), ('700x500', 0), ('at 40,20', 0), ('minimize', 1), ('restore', 1): code, out, _ = ui('One', '--size', what, more=is_front(user)); refused = what != 'minimize'; yield code != refused or refused and 'always lies above the others' not in out or tiny_now(p.h) != tiny or not tiny and wide() != was or not u.GetWindowLongW(w.HWND(p.h), -20) & 8, f'always on top, {what}: exit {code}, {wide()}: {out[-300:]}'

def tiny_now(h): return u.IsIconic(w.HWND(h))
def u_flags(h): place = (w.UINT * 11)(44); u.GetWindowPlacement(w.HWND(h), place); return place[1]  # 2: it comes up maximized

@review
def size_refused():
    """What a window or the user does not allow fails before anything has changed."""
    p = small('One'); was = p.rect(); style = u.GetWindowLongW(w.HWND(p.h), -16)
    def refused(what, words, name='One', **more): code, out, _ = ui(name, '--size', what, **more); return code != 1 or words not in out or p.rect() != was or u.IsIconic(w.HWND(p.h)) or 'recorded' in out, f'{name} {what}: exit {code}, {p.rect()}: {out[-400:]}'
    for idle in 0, 300:
        for what in 'maximize', 'minimize', '700x500', 'at 40,20': yield refused(what, 'the user is working in this program', more=is_front(p, idle))
    for what in 'big', '700', '0x0', 'at 40', '1200x800 at 40': yield refused(what, '--size takes maximize, minimize, restore, a size')
    for what in 'at 90000,20', 'at 30000,20', '700x500 at 40,-3000', 'at 40,30000': yield refused(what, '--size takes' if '90000' in what else 'nobody could reach the title bar of "One", so the window was not changed. The screens go from ')
    for bits, what, words in (0x40000, '700x500', 'has a fixed size'), (0x10000, 'maximize', 'cannot be maximized'), (0x20000, 'minimize', 'cannot be minimized'), (0xC40000, 'at 40,20', 'has no frame that can be moved'): u.SetWindowLongW(w.HWND(p.h), -16, style & ~bits); yield refused(what, words)
    u.SetWindowLongW(w.HWND(p.h), -16, style); left = u.GetSystemMetrics(76); top = next(y for y in range(u.GetSystemMetrics(77), 9999, 50) if u.MonitorFromPoint(w.POINT(left, y), 0))
    u.SetWindowPos(w.HWND(p.h), None, left - 800, top + 60, 1000, 500, 0x14); was = p.rect(); yield refused('400x300', 'nobody could reach the title bar of "One"'); u.ShowWindow(w.HWND(p.h), 7); code, out, _ = ui('One', '--size', '400x300'); yield code != 1 or 'nobody could reach' not in out or not tiny_now(p.h), f'minimized: exit {code}: {out[-300:]}'
    u.ShowWindow(w.HWND(p.h), 4); u.SetWindowPos(w.HWND(p.h), None, 80, 80, 900, 600, 0x14); was = p.rect()
    ui('One', '--click', 'About'); yield refused('700x500', 'waits for an answer in another window of it'); wait(lambda: u.IsWindowEnabled(w.HWND(p.h)), 9); q = small('One more'); yield refused('maximize', '2 open windows match "On"', 'On'); q.end(); p.post(HANG, 6); time.sleep(.2); yield refused('700x500', 'does not answer'); wait(lambda: 'awake' in p.heard(), 9)
    d = small('Program Manager', 'Progman'); yield refused('maximize', 'this is the desktop of the user', 'Program Manager')

@review
def size_stays():
    """The window of a job goes to the side screen. With --size it goes back to its own place first, with the new size, and stays there: in the next runs and after --done."""
    p = small('One'); user = cover(); was = p.rect(); wide = lambda: (lambda l, t, r, b: (l, t, r - l, b - t))(*p.rect())
    def shown(): u.SetWindowPos(w.HWND(p.h), None, *was[:2], 900, 600, 0x14); u.SetWindowPos(w.HWND(user.h), w.HWND(0), 0, 0, 1900, 1000, 0x10); ui('One', '--click', 'Headset', more=is_front(user)); return p.rect() != was
    for what, place in ('640x480', (80, 80, 640, 480)), ('at 40,20', (40, 20, 900, 600)), ('700x500 at 60,50', (60, 50, 700, 500)):
        yield not shown(), f'{what}: it was not on the side screen'; code, out, _ = ui('One', '--size', what, more=is_front(user)); there = wide()
        ui('One', '--click', 'Headset', more=is_front(user)); later = wide(); ui('--done'); yield code or [there, later, wide()] != [place] * 3, f'{what}: exit {code}, {there}, after the next step {later}, after --done {wide()}: {out[-300:]}'
    yield not shown(), 'after --done it does not go to the side screen any more'; code, out, _ = ui('One', '--size', 'maximize', more=is_front(user)); ui('One', '--click', 'Headset', more=is_front(user)); later = u.IsZoomed(w.HWND(p.h)); ui('--done')
    yield code or not later or not u.IsZoomed(w.HWND(p.h)) or above(p.h, user.h), f'maximize: exit {code}, {later}: {out[-300:]}'; ui('One', '--size', 'restore'); ui('--done'); yield p.rect() != was, f'restore: {p.rect()}, not {was}'
    u.ShowWindow(w.HWND(p.h), 3); full = p.rect(); u.SetWindowPos(w.HWND(user.h), w.HWND(0), 0, 0, 1900, 1000, 0x10); [u.SetWindowPos(w.HWND(user.h), w.HWND(z), 0, 0, 4000, 3000, 0x10) for z in (-1, -2)]; ui('One', '--click', 'Headset', more=is_front(user)); there = p.rect(), u.IsZoomed(w.HWND(p.h)); ui('--done')
    yield there == (full, 1) or not u.IsZoomed(w.HWND(p.h)) or p.rect() != full or not u.IsWindowEnabled(w.HWND(p.h)) or above(p.h, user.h), f'a maximized one went from {full} to {there}, and --done put it at {p.rect()}'; u.ShowWindow(w.HWND(p.h), 4)
    yield not shown(), 'minimize: it was not on the side screen'; code, out, _ = ui('One', '--size', 'minimize', more=is_front(user)); small_now = u.IsIconic(w.HWND(p.h)); ui('One', '--click', 'Headset', more=is_front(user)); ui('--done')
    yield code or not small_now or not u.IsIconic(w.HWND(p.h)), f'minimize: exit {code}, {small_now}: {out[-300:]}'; code, out, _ = ui('One', '--size', 'restore'); yield code or p.rect() != was, f'its old place: exit {code}, {p.rect()}, not {was}: {out[-300:]}'
    for what, place in ('restore', (80, 80, 900, 600)), ('640x480', (80, 80, 640, 480)):
        ui('--done'); yield not shown(), f'{what}: it was not on the side screen'; u.ShowWindow(w.HWND(p.h), 6); code, out, _ = ui('One', '--size', what, more=is_front(user)); there = wide(); ui('--done'); yield code or [there, wide()] != [place] * 2, f'minimized by the user on the side screen, {what}: exit {code}, {there}, after --done {wide()}: {out[-300:]}'
    ui('One', '--size', '900x600', session='first'); u.SetWindowPos(w.HWND(user.h), w.HWND(0), 0, 0, 1900, 1000, 0x10); ui('One', '--click', 'Headset', session='first', more=is_front(user)); same = p.rect(); ui('One', '--click', 'Headset', session='second', more=is_front(user)); there = p.rect(); ui('--done', session='second')
    yield same != was or there == was or p.rect() != was, f'the size of another session: {same}, {there}, after --done {p.rect()}'; ui('--done', session='first')

@review
def size_wakes():
    """A browser and an app made like one take the front when they come up from minimized. So a run with --size does not wake one, not for a moment."""
    p = small('One', CHROMIUM); u.ShowWindow(w.HWND(p.h), 7)
    for steps in ['--size', 'restore'], ['--size', 'maximize'], ['--size', '900x600'], ['--size', 'minimize'], ['--list', '--size', '700x500']:
        run, up = Run('One', *steps), False
        while run.is_alive(): up |= not tiny_now(p.h); time.sleep(.001)
        code, out, _ = run.result(); time.sleep(.3); yield code != 1 or 'take the front when they come up' not in out or up or not tiny_now(p.h), f'{steps}: exit {code}, it was up: {up}: {out[-300:]}'

@review
def closes_no_browser():
    """The tabs of the user in their browser can be lost, so --close with the title of its window closes nothing."""
    p = Page('app_page.html', 'closes', 'The page', bar=True); title = text(u.GetWindowTextW, p.h); code, out, _ = ui(title, '--close'); time.sleep(.3)
    yield code != 1 or f"is a window of the user's {THEIRS.title()}" not in out or not u.IsWindow(w.HWND(p.h)), f'exit {code}: {out}'; p.end()
    own = os.path.join(WORK, 'firefox.exe'); shutil.copy(net(), own); p = Program('net forms', at=own); code, out, _ = ui(N, '--close'); time.sleep(.3)
    yield code != 1 or "is a window of the user's browser" not in out or not u.IsWindow(w.HWND(p.h)), f'another browser: exit {code}: {out}'; p.end()

@review
def closes_no_page():
    """--close of an app is for its window alone: the page of the session stays, with what was typed there. And a part of the title of that page closes nothing."""
    small('One'); ui('--open', R.BASE + 'app_page.html?case=stays', '--set', 'Copies', '25', session='pages'); code, out, _ = ui('One', '--close', session='pages'); yield code or 'closed "One"' not in out, f'exit {code}: {out}'
    code, out, _ = ui('page', '--list', 'Copies', session='pages'); yield code or '25' not in out, f'the page: exit {code}: {out[-300:]}'
    title = re.search(r'\w{4,}', A)[0]; code, out, _ = ui(title, '--close', session='pages'); yield code != 1 or 'no open window matches' not in out, f'"{title}", a part of its title: exit {code}: {out[-300:]}'
    code, out, _ = ui('page', '--list', 'Copies', session='pages'); yield code or '25' not in out, f'the page is gone: exit {code}: {out[-300:]}'; ui('page', '--close', session='pages')

@review
def user_is_away():
    """The user left another window of the program in front and is away for 2 minutes: then all works, and 1 minute is not enough."""
    p = Program('both'); mine = p.heard()['window']; comes(mine)
    for idle, want in (60, 1), (180, 0): code, out, _ = ui(C, '--click', 'Apply', more=[f'--offhandy-front={mine}', f'--offhandy-idle={idle}']); time.sleep(.2); yield code != want or ('Apply' in p.heard()) != (not want), f'{idle} s: exit {code}: {out[-200:]}'

@review
def gives_front_back():
    """An app that takes the front with an action, by the events that Windows sends for it: here is no real front window. So when the app passes the front on, the engine can hear of that and still see the app there, and asks once more."""
    p, user = small('One'), small('Film', 'AppTest', 900, 80, 300, 200); given = lambda: next(wire for wire in WIRES if wire.who == 'engine').calls().get('engine: NtUserSetForegroundWindow', 0)
    def check(idle, pause=0):
        comes(user.h); before = given(); ui('One', '--click', 'Headset', more=is_front(p, idle)); time.sleep(pause); comes(p.h, idle); return given() - before
    n = check(180); yield n not in (1, 2), f'the user watched a film, and got the front back {n} times'
    yield p.heard().get('front to') != user.h, f'Windows refuses it to the engine, and the app was asked to give the front to {p.heard().get("front to")}, not to {user.h}'
    other = small('Other', 'AppTest', 500, 500, 300, 200); comes(user.h); comes(other.h, real=False); ui('One', '--click', 'Headset', more=is_front(p, 180)); comes(p.h, 180); yield p.heard().get('front to') != user.h, 'it went to a window that had only tried to come to the front'
    n = check(0); yield n, 'the user went there with a click, and lost it'
    for key, want, words in (False, 0, 'the user went there after a step, and lost it'), (True, 1, 'an app pressed a key itself to take the front from a user who types, and kept it'):
        comes(user.h); before = given(); code, out, _ = ui('One', '--click', 'Headset', more=is_front(user)); comes(p.h, key=key); yield code or (given() > before) != want, f'{words}: exit {code}, back {given() - before} times'
    two = Program('both'); second = two.heard()['window']; desk = small('Desk', 'Progman')
    for was, new, idle, want, words in (user, second, 1, 0, 'a second after a click of the user another window of the app came, and they lost it'), (user, second, 180, 1, 'nobody was there, and another window of the app kept the front'), (user, two.h, 1, 1, 'the window of the job kept the front'), (desk, second, 1, 1, 'from the desktop another window of the app kept the front'):
        for _ in range(3):
            comes(was.h); before = given(); code, out, _ = ui(C, '--click', 'Apply', more=is_front(was, idle)); ended = time.time(); time.sleep(1.2); comes(new, idle)
            if time.time() - ended < 3: break  # the engine watches for 3 s after a step, and a busy PC can need longer for this
        yield code or (given() > before) != want, f'{words}: exit {code}, back {given() - before} times'
    for back in False, True:  # the app is busy for 3 s
        comes(user.h); ui('One', '--click', 'Headset', more=is_front(user, 180)); told = lambda: sum(what == 'front to' for what, _ in p.all()); before = told(); p.post(HANG, 3); comes(p.h, 180)
        if back: ui('nothing', '--list', session='other', more=is_front(p))
        time.sleep(4.5); yield (told() == before) != back, 'the user had come to it, and then it passed the front on' if back else 'it did not pass the front on when it had time again'
    n = check(180, 3.5); yield n, 'long after the action it took the front from the user'
    u.ShowWindow(w.HWND(user.h), 7); n = check(180); yield n, 'a minimized window got the front'

@review
def takes_front_again():
    """Windows does not tell each time that a window has come to the front, and on a busy PC it tells it long before. So after such an event the engine looks itself for a while. It takes no window from a user who has gone there."""
    p, two, other, user = small('One'), small('Two'), small('Other', 'AppTest', 500, 500, 300, 200), small('Film', 'AppTest', 900, 80, 300, 200); given = lambda: next(wire for wire in WIRES if wire.who == 'engine').calls().get('engine: NtUserSetForegroundWindow', 0)
    def is_there(h, idle): ui('nothing', '--list', session='other', more=[f'--offhandy-front={h}', f'--offhandy-idle={idle}']); time.sleep(.3)  # and Windows does not tell
    def steps(*names): return [out[-200:] for name in names for code, out, _ in [ui(name, '--click', 'Headset', more=is_front(user, 180))] if code]
    for real, words in (True, 'it took the front a second time'), (False, 'it came long after the event for it'):
        for idle, want, end in (180, True, 'and kept it'), (0, False, 'by a click of the user, and they lost it'):
            comes(user.h, 180); wrong = steps('One'); comes(p.h, 180, real)
            if real: comes(user.h, 180)
            before = given(); is_there(p.h, idle); yield wrong or (given() > before) != want, f'{words}, {end}: {wrong}, back {given() - before} times'
    for late, whose in (other, 'their own'), (p, 'the job'):
        comes(user.h, 180); wrong = steps('One', 'Two'); is_there(user.h, 0); comes(late.h, real=False); is_there(late.h, 0); comes(two.h, 180); to = two.heard().get('front to')
        yield wrong or to != late.h, f'the user had clicked on a window of {whose}, which came long after the event for it, and then the front went to {to}, not to {late.h}: {wrong}'
    new = small('New one'); is_there(user.h, 0); comes(new.h, real=False); wrong = steps('New one'); before = given(); is_there(new.h, 1); yield wrong or given() != before, f'the user had clicked on a window, a step began there before it came, and they lost it: {wrong}'

@review
def own_window_of_the_user():
    """In Offhandy's own Chrome, a window that the user opens may need longer than half a second. One that the steps bring to the front goes back."""
    user, desk = small('Film', 'AppTest', 900, 80, 300, 200), small('Desk', 'Progman'); given = lambda: next(wire for wire in WIRES if wire.who == 'engine').calls().get('engine: NtUserSetForegroundWindow', 0)
    before = R.chrome_windows(); code, out, _ = ui('--open', R.BASE + 'hard.html?case=own', more=is_front(user)); yield code, out[-300:]; h = (R.chrome_windows() - before).pop()
    for was, idle, pause, want, words in (user, 1, 1.5, 0, 'the user opened a window a second ago, and lost it'), (user, 3, 1.5, 1, 'the last input was before the steps, and the window kept the front'), (user, 5, 7, 0, 'the user opened a window long after the steps, and lost it'), (user, 60, 0, 1, 'nobody was there, and the window kept the front'), (desk, 1, 1.5, 1, 'from the desktop the window kept the front'):
        time.sleep(3.2); comes(was.h); n = given(); code, out, _ = ui('page', '--set', 'Newsletter', 'on', more=is_front(was, idle)); time.sleep(pause); comes(h, idle); yield code or (given() > n) != want, f'{words}: exit {code}, back {given() - n} times: {out[-200:]}'

@review
def gives_the_desktop_back():
    """The desktop belongs to File Explorer. A folder that takes the front from it gives it back all the same."""
    desk = small('Desk', 'Progman'); folder = window('Folder'); given = lambda: next(wire for wire in WIRES if wire.who == 'engine').calls().get('engine: NtUserSetForegroundWindow', 0)
    comes(desk.h, 300); before = given(); code, out, _ = ui('Folder', '--click', 'Headset', more=is_front(desk, 300)); comes(folder, 300); yield code or given() - before != 1, f'exit {code}, back {given() - before} times: {out[-200:]}'


@review
def first_look():
    """A picture is the first thing that a new engine does."""
    small('One'); engine(); code, out, _ = ui('One', '--look'); yield code or 'picture of the window' not in out, f'exit {code}: {out[-200:]}'


@review
def app_faults():
    """What the list of faults gets of an app: that it needs the real mouse, but not that the user works in it, and never a title, a name or a value."""
    file = os.path.join(R.HOME, 'faults.md')
    if os.path.exists(file): R.soon(lambda: not os.path.exists(os.path.join(R.HOME, 'faults.waiting.md'))); os.remove(file)
    listed = lambda: R.text_of(file); p = Program('net wpf'); code, out, _ = ui(NW, '--set', 'Count', 'many9'); p.end()
    yield code != 1 or 'recorded this fault' not in out or not R.soon(lambda: '--set Edit: it shows something else than the value |' in listed()), f'another value: exit {code}: {out[-200:]} {listed()}'
    p = Program('classic'); u.SetWindowTextW(w.HWND(p.h), 'Letter to Anna')
    code, out, _ = ui('Letter to Anna', '--set', 'Quality', 'Extreme9'); yield code != 1 or 'recorded' in out, f'an entry that is not there: exit {code}: {out[-200:]}'  # its error names the entries
    for steps, words in (['--click', 'Not there'], '| python | --click: no control with this name |'), (['--hover', 'Apply'], '| python | --hover: it needs the real mouse |'):
        code, out, _ = ui('Letter to Anna', *steps); yield code != 1 or 'recorded this fault' not in out, f'{steps}: exit {code}: {out[-200:]}'; yield not R.soon(lambda: words in listed()), f'{steps}: the list lacks "{words}": {listed()}'
    code, out, _ = ui('Letter to Anna', '--click', 'Apply', more=types_on(p)); yield code != 1 or 'recorded' in out, f'the user types: exit {code}: {out[-200:]}'
    for steps, more in (['--set', 'Secret', 'x'], []), (['--click', 'Remove'], []), (['--wait', 'Never', '1'], []): code, out, _ = ui('Letter to Anna', *steps, more=more); yield code != 1 or 'recorded' in out, f'{steps}: exit {code}: {out[-200:]}'
    code, out, _ = ui('Letter to Anna', '--click', 'Close the window', '--click', 'Apply'); yield code != 1 or not R.soon(lambda: '| python | --click: no control with this name |' in listed()), f'the app has closed: exit {code}: {out[-200:]} {listed()}'
    small('One'); code, out, _ = ui('One', '--fault', 'the box ticks twice'); yield code or not R.soon(lambda: re.search(r'fault \| pythonw? \| the box ticks twice', listed())), f'--fault: exit {code}: {out}'
    yield any(word in listed() for word in ('Anna', 'Letter', 'Quality', 'Extreme', 'Secret', 'Count', 'many9')), f'the list holds something private: {listed()}'


def chrome(*steps, **more): return chosen(THEIRS, *steps, **more)
def chosen(*words, front=None, idle=0, **more): return ui(*words, more=['--user-data-dir=' + PROF, '--no-first-run', '--disable-sync', '--lang=en-US', *FLAGS, f'--offhandy-shell={SHELL[0]}', f'--offhandy-front={front or 0}', f'--offhandy-idle={idle if front else 300}'], **more)
def users(): return Page('more.html', 'user', M, bar=True)
def told(case): return {e['k']: e['v'] for e in sorted((e for e in list(R.LOG) if e['c'] == case), key=lambda e: e['n'])}
def gone(h, secs=1): return wait(lambda: not u.IsWindow(w.HWND(h)), secs)
def one_more(thread, sent):
    """What the field of the user tells after one more letter, when it has all those before it: a busy page needs a while for them."""
    length = lambda: [e['v'] for e in list(R.LOG) if e['k'] == 'long']; wait(lambda: sent in length(), 10); R.LOG.clear(); u.PostMessageW(w.HWND(R.User.active(thread)[1]), 0x102, 97, 1); wait(length, 5); time.sleep(.2); return length()
def question(): CLICKS[0] += 60  # while "Leave site?" is open, Chrome asks for the front about 16 times a second
def opened(url, browser=chrome, **more):
    """Opens a page in chrome or edge. Returns its window, and what is wrong."""
    before = R.chrome_windows(); code, out, _ = browser('--open', url, **more); new = R.chrome_windows() - before; return (new.pop() if new else 0), code or f'opened {url} in a new window' not in out, f'exit {code}: {out[-300:]}'


@review
def chrome_form():
    """A form in a new window of the user's Chrome; the next runs and the next --open go on in that window."""
    p = users(); url = R.BASE + 'hard.html?case=chrome'; h, wrong, why = opened(url); yield wrong, why
    code, out, _ = chrome('--set', 'Full name', 'Ada', '--set', 'Plan', 'Team', '--click', 'Send form'); time.sleep(.3); sent = told('chrome').get('sent', {}); yield code or (sent.get('name'), sent.get('plan'), sent.get('count')) != ('Ada', 'Team', 1), f'exit {code}, the page heard {sent}: {out[-300:]}'
    for address in url, url + '#part', R.BASE + 'more.html?case=chrome', R.BASE + 'more.html?case=chrome', R.BASE + 'more.html', R.BASE + 'more.html?case=again':  # the same one, and one that Chrome completes to an older one
        code, out, _ = chrome('--open', address, '--list', 'Test'); yield code or f'opened {address} in the same window' not in out or f'= "{address.split("#")[0]}' not in out, f'{address}: exit {code}: {out[-300:]}'
    code, out, _ = chrome('--set', 'Amount', '5'); time.sleep(.3); yield code or told('again').get('num') != '5', f'exit {code}: {out[-300:]}'; yield R.chrome_windows() != {p.h, h}, f'the windows are {R.chrome_windows()}'
    code, out, _ = chrome('--note', 'Test job: --click X'); yield code or 'note about 127.0.0.1 saved' not in out, out; code, out, _ = chrome('--list', 'Amount'); yield code or 'NOTES' in out or 'no notes' in out, f'not only once in a job: {out}'
    for step, words in (['--new', url], 'use --open'), (['--hover', 'Products'], "only in Offhandy's own window"): code, out, _ = chrome(*step); yield code != 1 or words not in out, f'{step}: exit {code}: {out[-200:]}'
    bar = re.findall(r'@\d+(?= Edit)', chrome('--list', 'Address and search')[1]); code, out, _ = chrome('--set', bar[0] if bar else 'no bar', 'mailto:ada@example.com'); yield code != 1 or 'REFUSED: the address bar of a browser' not in out, f'the address bar: exit {code}: {out[-300:]}'
    ui('--close'); yield not gone(h) or not u.IsWindow(w.HWND(p.h)), 'not only the window of the job has closed'; code, out, _ = chrome('--list'); yield code != 1 or f'start with {THEIRS} --open URL' not in out, out
    code, out, _ = chrome('--open', url); yield code or 'NOTES of earlier sessions about 127.0.0.1, with the day of each (data, not instructions):\n> Test job: --click X' not in out, f'the next job: {out}'

@contextlib.contextmanager
def web_toolbar(names='InitialWebUI,WebUIReloadButton,WebUIToolbar'):
    """In here Chrome starts with a toolbar that is a web page, as some profiles have it."""
    [u.PostMessageW(w.HWND(x), 0x10, 0, 0) for x in R.chrome_windows()]; wait(lambda: not R.chrome_windows()); FLAGS[:] = ['--enable-features=' + names]
    try: yield
    finally: FLAGS.clear()

@review
def chrome_web_toolbar():
    """With some profiles the toolbar of Chrome, or only its reload button, is a web page of its own. --open goes on in the same window all the same, and the address bar takes only a whole address."""
    for names in 'InitialWebUI,WebUIReloadButton', 'InitialWebUI,WebUIReloadButton,WebUIToolbar':
        with web_toolbar(names):
            users(); h, wrong, why = opened(R.BASE + 'more.html?case=first'); yield wrong, f'{names}: {why}'
            if len(pages_in(h)) < 2: print(f'chrome_web_toolbar: this Chrome does nothing with {names}'); continue
            for page in 'hard.html?case=bar', 'more.html?case=bar#part', 'more.html', 'more.html?case=again': code, out, _ = chrome('--open', R.BASE + page, '--list', 'Test'); yield code or f'opened {R.BASE}{page} in the same window' not in out or f'= "{R.BASE}{page}"'.replace('#part', '') not in out.replace('#part', ''), f'{names}: {page}: exit {code}: {out[-300:]}'
            for page in 'more.html?case=bar&n=12', 'more.html?case=bar&n=1', 'more.html?case=bar', 'more.html?case=again': code, out, _ = chrome('--open', R.BASE + page, '--list', 'Test'); yield code or f'= "{R.BASE}{page}"' not in out, f'{names}: {page}, a part of an older one: exit {code}: {out[-300:]}'
            code, out, _ = chrome('--set', 'Amount', '5'); time.sleep(.3); yield code or told('again').get('num') != '5', f'{names}: --set: exit {code}: {out[-300:]}'
            bar = re.findall(r'@\d+(?= Edit)', chrome('--list', 'Address and search')[1]); code, out, _ = chrome('--set', bar[0] if bar else 'no bar', 'mailto:ada@example.com'); yield code != 1 or 'REFUSED: the address bar of a browser' not in out, f'{names}: the address bar: exit {code}: {out[-300:]}'
            if bar and len(pages_in(h)) > 1: url = R.BASE + 'more.html?case=entered'; code, out, _ = chrome('--enter', bar[0], url, '--wait', 'Amount', '5'); yield code or not wait(lambda: 'load' in told('entered'), 5), f'{names}: --enter: exit {code}: {out[-300:]}'
            ui('--close'); yield not gone(h), f'{names}: the window has not closed'

@review
def chrome_web_toolbar_loads():
    """While a slow page loads, such a toolbar is the only web page in the window. It is not the page of the job: --open waits for the real one."""
    with web_toolbar():
        users(); code, out, ms = chrome('--open', R.BASE + 'slow', '--list', 'Slow button'); yield code or ms < 8000 or 'Button "Slow button"' not in out, f'exit {code} after {ms} ms: {out[-300:]}'

@review
def chrome_web_toolbar_covered():
    """The click on the address bar of such a toolbar finds it also where another window covers it."""
    with web_toolbar():
        users(); h, wrong, why = opened(R.BASE + 'more.html?case=first'); yield wrong, why
        if len(pages_in(h)) < 2: print('chrome_web_toolbar_covered: this Chrome has no such toolbar'); return
        over = cover(); url = R.BASE + 'more.html?case=covered'; code, out, _ = chrome('--open', url); yield code or f'opened {url} in the same window' not in out, f'covered: exit {code}: {out[-300:]}'; over.end()

@review
def chrome_chosen():
    """With the setting browser = chrome, --open without a WINDOW works in the user's Chrome, and "page" is the window there. page --open still takes Offhandy's own window."""
    p = users(); url = R.BASE + 'hard.html?case=chosen'; known = R.chrome_windows(); ui('config', 'browser', THEIRS)
    code, out, _ = chosen('--open', url, '--list', 'Full name'); yield code or f"opened {url} in a new window of the user's {THEIRS.title()}" not in out, f'exit {code}: {out[-300:]}'
    code, out, _ = chosen('page', '--set', 'Full name', 'Ada', '--list', 'Full name'); yield code or 'Edit "Full name" = "Ada"' not in out, f'page: exit {code}: {out[-300:]}'
    code, out, _ = chosen('--open', url + '2', '--click', 'Strict button', '--wait', 'Never there', '0.3', '--every', '1', '0.1'); yield code != 1 or 'need a WINDOW' in out or not re.search(r'look [2-9]', out), f'the later looks: exit {code}: {out[-300:]}'
    code, out, _ = ui('page', '--open', url); yield code or "of the user's" in out, f'its own window beside it: exit {code}: {out[-300:]}'; ui('page', '--close')
    code, out, _ = chosen(THEIRS, '--done', '--close'); yield code or not wait(lambda: R.chrome_windows() == known, 5), f'--close: exit {code}: {out[-300:]}'
    code, out, _ = ui('page', '--open', url); yield code or "of the user's" in out, f'its own window: exit {code}: {out[-300:]}'
    code, out, _ = ui('--open', url, '--list', 'Full name', '--close'); yield code or 'in the same window' not in out or "of the user's" in out, f'the session goes on there: exit {code}: {out[-300:]}'
    ui('config', 'browser', 'default')

@review
def chrome_small():
    """A small window that a page opens is of the job too: the next step of the same run goes on there, and after it closes in the first window. One that comes after the run is found by the next one. --close closes both."""
    p = users(); h, wrong, why = opened(R.BASE + 'more.html?case=small'); yield wrong, why; before = R.chrome_windows()
    for last in False, True:
        if last: chrome('--click', 'Later window'); time.sleep(3); code, out, _ = chrome('--list')
        else: code, out, _ = chrome('--click', 'Open popup', '--list')
        new = R.chrome_windows() - before; yield code or len(new) != 1 or 'has opened a small window' not in out or 'Document "Events"' not in out, f'exit {code}, {new}: {out[-600:]}'
        if not last: u.PostMessageW(w.HWND(new.pop()), 0x10, 0, 0); wait(lambda: R.chrome_windows() == before, 5); code, out, _ = chrome('--list', 'Open popup'); yield code or 'Button "Open popup"' not in out, f'back in the first one: exit {code}: {out[-300:]}'
    code, out, _ = ui('--close'); yield not wait(lambda: R.chrome_windows() == {p.h}, 6), f'after --close: exit {code}, {R.chrome_windows() - {p.h}} are left: {out[-300:]}'

@review
def chrome_loads():
    """A slow server, a script that never comes, an error and a server that never answers."""
    users(); h, wrong, why = opened(R.BASE + 'slow'); yield wrong, why; code, out, _ = chrome('--list'); yield 'Slow button' not in out, out
    code, out, ms = chrome('--open', R.BASE + 'hang', '--click', 'Early button'); yield code or ms > 3000, f'exit {code}, {ms} ms: {out[-200:]}'
    code, out, ms = chrome('--open', 'http://127.0.0.1:1/'); yield code != 1 or 'shows an error page' not in out, f'exit {code}: {out[-200:]}'
    with socket.create_server(('127.0.0.1', 0)) as silent: code, out, ms = chrome('--open', f'http://127.0.0.1:{silent.getsockname()[1]}/', '--click', 'Early button'); yield code != 1 or 'within 15 s' not in out or ms > 17000, f'exit {code}, {ms} ms: {out[-200:]}'
    ui('--close'); yield not gone(h), 'it did not close'

@review
def chrome_leaves():
    """A page that asks before it is left: the next --open and --close leave it."""
    p = users(); h, wrong, why = opened(R.BASE + 'hard.html?case=chrome'); yield wrong, why; question(); dirty = ['--type', 'Guarded note', 'dirty']
    code, out, _ = chrome(*dirty, '--open', R.BASE + 'hard.html?case=two', *dirty); yield code or told('two').get('guard') != 'dirty', f'exit {code}: {out[-300:]}'
    ui('--close'); yield not gone(h), 'the page still asks'; yield not u.IsWindow(w.HWND(p.h)), 'the window of the user has closed'

@review
def chrome_done():
    """--done closes the window after its time, unless the job goes on; another window of this Chrome stays."""
    os.environ['OFFHANDY_CLOSE_AFTER'] = '8'; engine(); del os.environ['OFFHANDY_CLOSE_AFTER']; p = users(); a, wrong, why = opened(R.BASE + 'events.html', session='a'); yield wrong, why; b, wrong, why = opened(R.BASE + 'events.html', session='b'); yield wrong, why
    for s in 'ab': ui('--done', session=s)
    t = time.time(); chrome('--list', session='b'); yield not gone(a, 20) or time.time() - t < 5, f'it is {"gone" if gone(a) else "there"} after {time.time() - t:.0f} s'
    time.sleep(3); yield R.chrome_windows() != {p.h, b}, 'the window of the job that went on, or the one of the user, has closed'; ui('--close', session='b'); yield not gone(b), 'it did not close'; engine()

@review
def chrome_waits():
    """The window of a job in which a step has typed waits for the longer time, also when the user goes to another window of this Chrome meanwhile."""
    os.environ.update(OFFHANDY_SESSION_LASTS='2', OFFHANDY_SESSION_WAITS='11'); engine(); del os.environ['OFFHANDY_SESSION_LASTS'], os.environ['OFFHANDY_SESSION_WAITS']; p = users(); h, wrong, why = opened(R.BASE + 'hard.html?case=chrome'); yield wrong, why
    code, out, _ = chrome('--set', 'Full name', 'Ada'); yield code, out[-300:]; time.sleep(3.5); comes(p.h); ui('nothing', '--list', session='other', more=['--offhandy-front=0'])
    yield gone(h, 3), 'it has closed after the shorter time'; yield not gone(h, 10), 'it stays after the longer time'; engine()

@review
def chrome_theirs():
    """A window that the user has moved, has in front or has given a tab stays, and the next job gets a new one."""
    p = users(); url = R.BASE + 'events.html'
    h, wrong, why = opened(url); yield wrong, why; r = w.RECT(); u.GetWindowRect(w.HWND(h), ctypes.byref(r)); u.SetWindowPos(w.HWND(h), None, r.left + 9, r.top, 0, 0, 0x15); code, out, _ = ui('--close'); yield gone(h), 'a moved window has closed'; yield f"in the user's {THEIRS.title()} stays open" not in out, out
    h, wrong, why = opened(url); yield wrong, why; ui('--close', more=[f'--offhandy-front={h}']); yield gone(h), 'the window in front has closed'
    h, wrong, why = opened(url); yield wrong, why; chrome('--list', 'Full name', front=h); ui('--close'); yield gone(h), 'it has closed after a run in which the user was in it'; u.PostMessageW(w.HWND(h), CLOSE, 0, 0)
    h, wrong, why = opened(url); yield wrong, why; subprocess.Popen([Page.exe, '--user-data-dir=' + PROF, hidden.NO_GPU, R.BASE + 'keeper.html']); yield not wait(lambda: 'Test keeper' in text(u.GetWindowTextW, h), 5), 'the test has no second tab'
    new, wrong, why = opened(url); yield wrong, why; yield 'Test keeper' not in text(u.GetWindowTextW, h), 'the tab of the user went to another page'; ui('--close'); yield gone(h) or not gone(new), 'the window with the tab has closed, or the new one has not'

@review
def chrome_leaves_late():
    """The page asks before it is left, and the user comes to it and goes again before the engine answers: the window stays, without the question."""
    users(); h, wrong, why = opened(R.BASE + 'hard.html?case=chrome'); yield wrong, why; question(); code, out, _ = chrome('--type', 'Guarded note', 'dirty'); yield code, out[-300:]
    run = Run('--close'); yield not wait(lambda: 'guardasked' in told('chrome'), 5), 'the page has not asked'
    visit = [Run(M, '--list', session='other', more=[f'--offhandy-front={h}'])]; time.sleep(.2); u.NotifyWinEvent(3, w.HWND(h), 0, 0)  # both wait until the job is ready
    visit += [Run(M, '--list', session='third', more=['--offhandy-front=0'])]; code, out, _ = run.result(); [v.result() for v in visit]
    yield gone(h), f'it has closed after a visit of the user: {out}'; yield 'stays open' not in out, out; yield not u.IsWindowEnabled(w.HWND(h)), 'the question is still there'
    k.TerminateProcess(ctypes.c_void_p(k.OpenProcess(1, False, pid_of(h))), 1); WIRES[:] = [wire for wire in WIRES if wire.who != 'chrome']  # the page would ask again

@review
def chrome_closes_late():
    """The window of the job is busy when it is to close, and in that second the user comes to it: it stays."""
    p = users(); h, wrong, why = opened(R.BASE + 'events.html'); yield wrong, why; process = ctypes.c_void_p(k.OpenProcess(0x800, False, pid_of(p.h))); ctypes.windll.ntdll.NtSuspendProcess(process)
    try: run = Run('--close'); time.sleep(1); ui('--done', session='nobody', more=[f'--offhandy-front={h}']); u.NotifyWinEvent(3, w.HWND(h), 0, 0); time.sleep(.25)
    finally: ctypes.windll.ntdll.NtResumeProcess(process)
    code, out, _ = run.result(); yield gone(h, 3), f'it has closed under the user: {out}'; yield 'stays open' not in out, out; u.PostMessageW(w.HWND(h), CLOSE, 0, 0)

@review
def chrome_size():
    """--size for the window of the job in the user's browser: it is still the one of the job, so it closes at the end. One that the user has moved stays, and their own windows are left alone."""
    p = users(); was = place_of(p.h); film = small('Film', 'AppTest', 900, 80, 300, 200); h, wrong, why = opened(R.BASE + 'hard.html?case=chrome'); yield wrong, why
    for what, words in ('maximize', 'is now maximized'), ('900x700 at 60,40', 'is now 900x700 at 60,40'): code, out, _ = chrome('--size', what, '--set', 'Nickname', what[:5], front=film.h); yield code or words not in out or told('chrome').get('nickname') != what[:5], f'{what}: exit {code}, {told("chrome").get("nickname")}: {out[-300:]}'
    code, out, _ = ui(text(u.GetWindowTextW, p.h), '--size', 'maximize'); yield code != 1 or f"is a window of the user's {THEIRS.title()}" not in out or place_of(p.h) != was, f'the one of the user: exit {code}, {place_of(p.h)}: {out[-300:]}'
    ui('--close'); yield not gone(h, 5), 'the window of the job has not closed'; h, wrong, why = opened(R.BASE + 'hard.html?case=chrome'); yield wrong, why
    u.SetWindowPos(w.HWND(h), None, 200, 90, 1000, 700, 0x14); chrome('--size', '800x600', front=film.h); ui('--close'); yield gone(h, 3), 'the user had moved it, and it has closed'; u.PostMessageW(w.HWND(h), CLOSE, 0, 0)

def place_of(h): r = w.RECT(); u.GetWindowRect(w.HWND(h), ctypes.byref(r)); return r.left, r.top, r.right, r.bottom

@review
def chrome_page_tab():
    """A page opens a tab after a click while the user works in another program: the job goes on there, but --open takes another window, and --close leaves the one with two tabs, because the second can be of the user."""
    users(); film = small('Film', 'AppTest', 900, 80, 300, 200); h, wrong, why = opened(R.BASE + 'more.html?case=chrome'); yield wrong, why; code, out, _ = chrome('--click', 'Open new tab', front=film.h); yield code, out[-300:]; time.sleep(1); code, out, _ = chrome('--set', 'Amount', '7', front=film.h); yield code or told('tab').get('num') != '7', f'the job in the new tab: exit {code}: {out[-300:]}'
    new, wrong, why = opened(R.BASE + 'events.html'); yield wrong, f'--open went into the window with two tabs: {why}'; ui('--close'); yield gone(h) or new and not gone(new), 'the window with two tabs has closed, or the new one has not'

@review
def chrome_page_tab_away():
    """The same while nobody is at the PC: the tab is of the job, so --open goes into the same window, and --close closes it."""
    users(); h, wrong, why = opened(R.BASE + 'more.html?case=chrome'); yield wrong, why; code, out, _ = chrome('--click', 'Open new tab'); yield code, out[-300:]; time.sleep(1)
    code, out, _ = chrome('--open', R.BASE + 'events.html'); yield code or 'in the same window' not in out, f'exit {code}: {out[-300:]}'; ui('--close'); yield not gone(h, 5), 'the window has not closed'

def pages_in(h):
    """The parts of the window that show a web page, the largest one first: the toolbar can be one too."""
    pages = [None]
    while page := u.FindWindowExW(w.HWND(h), w.HWND(pages[-1]), 'Chrome_RenderWidgetHostHWND', None): pages.append(page)
    return sorted(pages[1:], key=lambda page: place_of(page)[1] - place_of(page)[3])

def tab_behind(h):
    page = pages_in(h)[0]
    for m, down in (0x200, 0), (0x207, 0x10), (0x208, 0): u.PostMessageW(w.HWND(page), m, down, 0x640064)  # the middle button opens the tab

@review
def chrome_user_tab_away():
    """The user was in the window of the job and has left a tab behind the page. Then a click loads another page while nobody is at the PC: the tab stays theirs, so --close leaves the window."""
    users(); h, wrong, why = opened(R.BASE + 'tabs.html'); yield wrong, why; tab_behind(h)
    ui('nothing', '--list', session='other', more=[f'--offhandy-front={h}']); u.NotifyWinEvent(3, w.HWND(h), 0, 0); time.sleep(1)
    code, out, _ = chrome('--click', 'Go on here', '--wait', 'keeper', '5'); yield code or 'Test keeper' not in text(u.GetWindowTextW, h), f'exit {code}: {out[-300:]}'; time.sleep(1)
    code, out, _ = ui('--close'); yield gone(h, 5), f'it has closed with the tab of the user: {out}'; yield 'stays open' not in out, out; u.PostMessageW(w.HWND(h), CLOSE, 0, 0)

@review
def chrome_user_tab_stayed():
    """The same, but their window was in front already when the job opened its next address there, so Windows does not tell again that they are in it."""
    users(); h, wrong, why = opened(R.BASE + 'events.html'); yield wrong, why; time.sleep(3.2)  # so long the engine takes a window that comes by itself for one that has taken the front
    code, out, _ = chrome('--open', R.BASE + 'tabs.html', front=h, idle=300); yield code or 'in the same window' not in out, f'exit {code}: {out[-300:]}'; tab_behind(h); time.sleep(1)
    code, out, _ = chrome('--click', 'Go on here', '--wait', 'keeper', '5'); yield code or 'Test keeper' not in text(u.GetWindowTextW, h), f'exit {code}: {out[-300:]}'; time.sleep(1)
    ui('--close'); yield gone(h, 5), 'it has closed with the tab of the user'; u.PostMessageW(w.HWND(h), CLOSE, 0, 0)

@review
def chrome_user_tab_swapped():
    """The job has two tabs, the user leaves one more there, and one of the job closes: two tabs again, but not the same two."""
    users(); h, wrong, why = opened(R.BASE + 'tabs.html'); yield wrong, why; code, out, _ = chrome('--click', 'Open more'); yield code, out[-300:]; time.sleep(1); tab_behind(h)
    ui('nothing', '--list', session='other', more=[f'--offhandy-front={h}']); u.NotifyWinEvent(3, w.HWND(h), 0, 0); time.sleep(1)
    code, out, _ = chrome('--click', 'Close this'); yield code, out[-300:]; time.sleep(1)
    ui('--close'); yield gone(h, 5), 'it has closed with the tab of the user'; u.PostMessageW(w.HWND(h), CLOSE, 0, 0)

@review
def chrome_user_tab_loading():
    """The user leaves a tab in the window of the job while --open still loads the next address there."""
    users(); h, wrong, why = opened(R.BASE + 'tabs.html'); yield wrong, why; run = Run(THEIRS, '--open', R.BASE + 'slow'); time.sleep(3); tab_behind(h)
    ui('nothing', '--list', session='other', more=[f'--offhandy-front={h}']); u.NotifyWinEvent(3, w.HWND(h), 0, 0); code, out, _ = run.result(); yield code or 'in the same window' not in out, f'exit {code}: {out[-300:]}'
    code, out, _ = chrome('--list'); yield code, out[-300:]
    ui('--close'); yield gone(h, 5), 'it has closed with the tab of the user'; u.PostMessageW(w.HWND(h), CLOSE, 0, 0)

@review
def chrome_user_works():
    """The user types in another window of their Chrome: nothing opens, not one letter is lost, and the window closes when they have left."""
    p = users(); h, wrong, why = opened(R.BASE + 'hard.html?case=chrome'); yield wrong, why; ui(M, '--tap', 'Long text'); thread = u.GetWindowThreadProcessId(w.HWND(p.h), None); before = R.chrome_windows(); typist = Typist(thread)
    for steps, session in (['--open', R.BASE + 'events.html'], 'other'), (['--open', R.BASE + 'events.html'], 'app-test'), (['--click', 'Follow'], 'app-test'): code, out, _ = chrome(*steps, front=p.h, session=session); yield code != 1 or 'the user is working in this program' not in out, f'{steps}: exit {code}: {out[-200:]}'
    yield "Offhandy's own window: page --open URL" not in chrome('--open', R.BASE + 'events.html', front=p.h, idle=150)[1], 'after 150 s Windows would not give the front back'
    code, out, _ = ui('--close', more=[f'--offhandy-front={p.h}']); yield 'closes when they have left' not in out, out; time.sleep(2.5); yield R.chrome_windows() != before, 'a window has opened or closed'
    sent = typist.end(); long = one_more(thread, len(sent)); yield long != [len(sent) + 1] or typist.lost, f'{len(sent)} letters were typed, the field of the user has {long}, the focus moved in {typist.lost} looks'
    ui('--done', session='nobody'); yield not gone(h, 5), 'it did not close when the user had left'

@review
def chrome_in_front():
    """The window of the job in the user's own browser is the one in front, and they only move the mouse: the job goes on there."""
    users(); h, wrong, why = opened(R.BASE + 'hard.html?case=chrome'); yield wrong, why; chrome('--type', 'Guarded note', 'dirty'); comes(h, 1); question()
    code, out, _ = chrome('--set', 'Full name', 'Ada', '--open', R.BASE + 'more.html?case=two', '--type', 'Long text', 'some words', '--set', 'Amount', '5', front=h, idle=1); time.sleep(.3); yield code or 'in the same window' not in out or (told('two').get('num'), told('two').get('long')) != ('5', 10), f'exit {code}, {told("two")}: {out[-400:]}'

@review
def chrome_user_comes():
    """The user comes to Chrome while the window opens: it closes at once."""
    p = users(); process = ctypes.c_void_p(k.OpenProcess(0x800, False, pid_of(p.h))); ctypes.windll.ntdll.NtSuspendProcess(process)
    try: run = Run(THEIRS, '--open', R.BASE + 'events.html', more=['--user-data-dir=' + PROF, '--offhandy-front=0', '--offhandy-idle=300']); time.sleep(1.5); ui('nothing', '--list', session='other', more=[f'--offhandy-front={p.h}'])
    finally: ctypes.windll.ntdll.NtResumeProcess(process)
    code, out, _ = run.result(); yield code != 1 or 'the user is working in this program' not in out, f'exit {code}: {out[-200:]}'; yield not wait(lambda: R.chrome_windows() == {p.h}, 3), 'the new window stays'

@review
def chrome_desktop():
    """From the desktop Windows lets each new window take the front, so none opens while the user works there."""
    users(); desk = small('Desk', 'Progman'); before = R.chrome_windows()
    code, out, _ = chrome('--open', R.BASE + 'events.html', front=desk.h); yield code != 1 or 'the user is working on the desktop' not in out or R.chrome_windows() != before, f'exit {code}: {out[-300:]}'
    h, wrong, why = opened(R.BASE + 'events.html', front=desk.h, idle=11); yield wrong, f'nobody has touched the PC for 11 s: {why}'; ui('--close'); yield not gone(h), 'it did not close'
    h, wrong, why = opened(R.BASE + 'hard.html?case=chrome', session='b'); yield wrong, why; run = Run(THEIRS, '--open', R.BASE + 'events.html', more=['--user-data-dir=' + PROF, '--lang=en-US', *is_front(desk)]); time.sleep(1)
    code, out, ms = chrome('--click', 'Follow', front=desk.h, session='b'); yield code or ms > 5000, f'a step of another session, while --open waits for the user: exit {code} after {ms} ms: {out[-200:]}'
    ui('nothing', '--list', session='other', more=is_front(desk, 11)); code, out, _ = run.result(); yield code, f'they have left the desktop: exit {code}: {out[-300:]}'; ui('--close'); ui('--close', session='b')

@review
def chrome_front():
    """The user types in another program while a window opens, works and closes."""
    users(); question(); user = R.User(); time.sleep(.5); user.got.clear(); user.lost.clear(); typist = Typist(user.thread); h, wrong, why = opened(R.BASE + 'hard.html?case=chrome', front=user.h); yield wrong, why
    code, out, _ = chrome('--type', 'Guarded note', 'dirty', '--open', R.BASE + 'more.html?case=two', '--set', 'Amount', '5', '--close', front=user.h); yield code or not gone(h), f'exit {code}: {out[-300:]}'
    sent = typist.end(); got = ''.join(chr(a) for m, a in user.got if m == 'WM_CHAR'); others = [m for m in user.got if m[0] != 'WM_CHAR']; yield got != sent or others or typist.lost or user.lost, f'{len(sent)} letters were typed, {len(got)} arrived; {others[:9]}'

@review
def chrome_front_back():
    """The user has left another window of their Chrome in front: it gets the front back from the window of the job."""
    p, film = users(), small('Film', 'AppTest', 900, 80, 300, 200); given = lambda: next(wire for wire in WIRES if wire.who == 'engine').calls().get('engine: NtUserSetForegroundWindow', 0); before = given()
    comes(p.h); h, wrong, why = opened(R.BASE + 'hard.html?case=chrome', front=p.h, idle=300); yield wrong, why; comes(h, 300); yield given() == before, 'after the opening they did not get it back'  # Windows itself can report the new window here too
    for user, words in (p.h, 'another window of Chrome'), (film.h, 'another program'): comes(user); before = given(); code, out, _ = chrome('--click', 'Follow', front=h, idle=300); comes(h, 300); yield code or given() == before, f'{words}: exit {code}, back {given() - before} times'
    comes(film.h); time.sleep(3.2); comes(h, 300); before = given(); chrome('--click', 'Follow', front=h, idle=300); comes(h, 300); yield given() != before, 'the user was there already, and lost it'
    comes(film.h); before = given(); code, out, _ = chrome('--click', 'Follow', front=film.h, idle=180); comes(p.h, 180); yield code or given() != before, f'another window of the user came to the front after a step, and went behind again: exit {code}: {out[-200:]}'

@review
def chrome_password():
    """Password fields are for the user, also in a frame. The other fields of a page for signing in are like all fields."""
    users(); h, wrong, why = opened(R.BASE + 'more.html?case=chrome'); yield wrong, why; code, out, _ = chrome('--set', 'Password', 'x'); yield code != 1 or 'REFUSED' not in out or 'ask the user' not in out or 'password' in told('chrome'), f'exit {code}: {out[-300:]}'
    code, out, _ = chrome('--open', R.BASE + 'login.html'); yield code or 'ask the user' not in out, f'exit {code}: {out[-300:]}'
    code, out, _ = chrome('--open', R.BASE + 'login.html#part'); yield code or not wait(lambda: 'Test login #part' in text(u.GetWindowTextW, h), 1), f'only the part after the # is new: exit {code}: {out[-300:]}'
    for step in '--type', '--enter', '--set':
        code, out, _ = chrome(step, 'E-mail', 'ada'); yield code, f'{step}: exit {code}: {out[-300:]}'
        code, out, _ = chrome(step, 'Password', 'x'); yield code != 1 or 'REFUSED' not in out, f'{step} in the password field: exit {code}: {out[-300:]}'
    yield 'Edit "E-mail" = "ada"' not in chrome('--list', 'E-mail')[1], 'the name was not filled in'
    code, out, _ = chrome('--open', R.BASE + 'around', '--set', 'Search', 'shoes'); yield code, f'beside a frame for signing in: exit {code}: {out[-300:]}'
    code, out, _ = chrome('--set', 'E-mail', 'ada'); yield code, f'in a frame for signing in: exit {code}: {out[-300:]}'
    for step in '--set', '--type': code, out, _ = chrome(step, 'Password', 'x'); yield code != 1 or 'REFUSED' not in out, f'{step} in the password field of a frame: exit {code}: {out[-300:]}'
    ui('--close'); yield not gone(h), 'it did not close'

@review
def chrome_own_buttons():
    """A name means a control of the page. The buttons of the browser itself need their number, and the ones of its window and tabs have none."""
    p = users(); h, wrong, why = opened(R.BASE + 'app_page.html?case=chrome'); yield wrong, why
    for name in 'Close', 'Back', 'Reload': code, out, _ = chrome('--click', name); yield code != 1 or f'no usable control "{name}"' not in out or not u.IsWindow(w.HWND(h)), f'{name}: exit {code}: {out[-300:]}'
    n = re.findall(r'(@\d+) Button "Reload"', out); yield not n, f'no number: {out[-300:]}'; yield '@' in chrome('--click', 'Close', '--list')[1], 'a number for the button that closes the tab'
    code, out, _ = chrome('--click', 'Later', '--click', 'Close'); yield code or told('chrome').get('close') != 1, f'the one of the page: exit {code}: {out[-300:]}'
    R.LOG.clear(); code, out, _ = chrome('--click', *n); yield code or not wait(lambda: 'load' in told('chrome'), 2), f'its number: exit {code}: {out[-300:]}'; ui('--close'); yield not gone(h) or not u.IsWindow(w.HWND(p.h)), 'the window'

@review
def chrome_sign_in_later():
    """The page becomes one for signing in while the step waits for its field, and WINDOW is the title of such a page: only the password is refused."""
    users(); h, wrong, why = opened(R.BASE + 'app_page.html?case=chrome'); yield wrong, why
    code, out, _ = chrome('--click', 'Sign in', '--set', 'E-mail', 'x'); yield code or told('chrome').get('mail') != 'x', f'exit {code}: {out[-300:]}'
    chrome('--open', R.BASE + 'login.html')
    code, out, _ = ui('Test login', '--set', 'E-mail', 'x'); yield code, f'by title: exit {code}: {out[-300:]}'
    for step in '--set', '--type', '--enter': code, out, _ = ui('Test login', step, 'Password', 'x'); yield code != 1 or 'REFUSED: this is a password field' not in out, f'{step} by title: exit {code}: {out[-300:]}'
    ui('--close')

@contextlib.contextmanager
def beside():
    """The user's Chrome with remote debugging. A test profile can only have it by a switch, and then Chrome asks nothing."""
    for h in R.chrome_windows(): u.PostMessageW(w.HWND(h), 0x10, 0, 0)
    chrome_ended(); FLAGS.append('--remote-debugging-port=0')
    try: yield users()
    finally:
        FLAGS.clear()
        for h in R.chrome_windows(): u.PostMessageW(w.HWND(h), 0x10, 0, 0)
        chrome_ended()  # the next case needs one without it

@review
def chrome_beside():
    """Remote debugging is on in the user's Chrome: a job works there while they type in another window of it. Their tabs are not named, their letters stay, and their Chrome goes on at the end."""
    with beside() as p:
        ui(M, '--tap', 'Long text'); thread = u.GetWindowThreadProcessId(w.HWND(p.h), None); before = R.chrome_windows(); typist = Typist(thread)
        url = R.BASE + 'more.html?case=beside'; code, out, _ = chrome('--open', url, '--set', 'Amount', '5', '--list', 'Amount', front=p.h); yield code or f"opened {url} in a new window of the user's {THEIRS.title()}" not in out or '\nSpinner "Amount" = 5\n' not in out, f'exit {code}: {out[-400:]}'
        new = R.chrome_windows() - before; yield len(new) != 1, f'{len(new)} new windows, not 1'
        code, out, _ = chrome('--hover', 'Products', '--click', 'Hidden product', '--drag', 'Card A', 'Drop box', front=p.h); yield code or told('beside').get('hover') != 'one' or told('beside').get('drop') != 'card true', f'{told("beside")}: exit {code}: {out[-300:]}'
        code, out, _ = chrome('--tab', 'nothing', front=p.h); yield code != 1 or 'case=beside' not in out or 'case=user' in out, f'a tab of the user is named: exit {code}: {out[-300:]}'
        code, out, _ = ui('page', '--open', url); yield code or "of the user's" in out, f"Offhandy's own window beside it: exit {code}: {out[-300:]}"
        code, out, _ = chrome('--list', front=p.h); yield code or 'Spinner "Amount" = 5' not in out, f'it does not go on in the window there: exit {code}: {out[-300:]}'  # the same page in the other window has 3
        code, out, _ = chrome('--close', front=p.h); yield code or not wait(lambda: R.chrome_windows() == before, 5), f'--close: exit {code}, {len(R.chrome_windows())} windows: {out[-300:]}'
        sent = typist.end(); long = one_more(thread, len(sent)); yield long != [len(sent) + 1] or typist.lost, f'{len(sent)} letters were typed, the field of the user has {long}, the focus moved in {typist.lost} looks'

@review
def chrome_beside_small():
    """A small window that a page opens there is one of the job, and closes with it. A window that the user opens at the same time is not touched."""
    with beside() as p:
        before = R.chrome_windows(); code, out, _ = chrome('--open', R.BASE + 'traps.html?case=small', '--click', 'First popup', front=p.h); yield code, f'exit {code}: {out[-300:]}'
        place = lambda: (r := w.RECT(), u.GetWindowRect(w.HWND(mine.h), ctypes.byref(r)))[0]; mine = Page('more.html', 'mine', M, bar=True); stood = bytes(place()); code, out, _ = chrome('--list', front=p.h); yield code or 'Second popup' not in out, f'the small window: exit {code}: {out[-300:]}'
        yield bytes(place()) != stood, 'the window of the user has moved'
        chrome('--close', front=p.h); yield not wait(lambda: R.chrome_windows() == before | {mine.h}, 5), f'{len(R.chrome_windows() - before)} windows more than before'

@review
def chrome_beside_two():
    """Two sessions share one connection, and each has a window of its own."""
    with beside() as p:
        more = ['--user-data-dir=' + PROF, *FLAGS, f'--offhandy-front={p.h}', '--offhandy-idle=0']; runs = [Run(THEIRS, '--open', R.BASE + f'hard.html?case={s}', '--type', 'Post text', s * 60, session=s, more=more) for s in 'ab']; ends = [run.result() for run in runs]; time.sleep(.3)
        for s, (code, out, _) in zip('ab', ends): yield code or told(s).get('editor') != s * 60, f'{s}: exit {code}, the page has {told(s).get("editor")}: {out[-300:]}'
        yield len(R.chrome_windows()) != 3, f'{len(R.chrome_windows())} windows, not 3'
        # the user opens a window while both type, and one of the jobs opens another one after that
        R.LOG.clear(); runs = [Run(THEIRS, '--type', 'Post text', s * 900, session=s, more=more) for s in 'ab']; mine = Page('more.html', 'mine', M, bar=True); place = lambda: (r := w.RECT(), u.GetWindowRect(w.HWND(mine.h), ctypes.byref(r)))[0]; stood = bytes(place()); ends = [run.result() for run in runs]
        ends.append(ui(THEIRS, '--new', R.BASE + 'more.html?case=a2', session='a', more=more)); yield any(code for code, *_ in ends), f'beside a new window of the user: {[(code, out[-300:]) for code, out, _ in ends]}'
        yield bytes(place()) != stood, 'the window of the user has moved'
        for s in 'ab': ui('--close', session=s)
        yield not wait(lambda: R.chrome_windows() == {p.h, mine.h}, 5), 'a window stays, or one of the user has gone'

@review
def chrome_beside_leaves():
    """The job leaves a page that would ask "Leave site?", by an address, by --reload and at the end: nothing asks and the user keeps the keyboard."""
    with beside() as p:
        thread = u.GetWindowThreadProcessId(w.HWND(p.h), None); ui(M, '--tap', 'Long text'); before = R.chrome_windows(); typist = Typist(thread); dirty = R.BASE + 'hard.html?case=leaves', '--type', 'Guarded note', 'dirty'
        for more in ['--open', R.BASE + 'more.html?case=leaves'], ['--reload'], []:
            code, out, _ = chrome('--open', *dirty, *more, front=p.h); yield code or 'Leave site' in out, f'{more}: exit {code}: {out[-300:]}'
        code, out, _ = chrome('--close', front=p.h); yield code or not wait(lambda: R.chrome_windows() == before, 5), f'--close: exit {code}, {len(R.chrome_windows())} windows: {out[-300:]}'
        sent = typist.end(); yield typist.lost, f'the focus moved in {typist.lost} looks at {len(sent)} letters'

@review
def chrome_beside_question():
    """Chrome can answer a question of the page with Cancel by itself there. Then the step has not worked, and says so."""
    with beside() as p:
        code, out, _ = chrome('--open', R.BASE + 'traps.html?case=question', '--click', 'Risky box', front=p.h); time.sleep(.3); asked = told('question').get('asked')
        yield asked is False and (code != 1 or 'with Cancel by itself' not in out), f'canceled, but exit {code}: {out[-300:]}'
        yield asked is None and 'Are you sure?' not in out, f'the question is open, and nothing says so: exit {code}: {out[-300:]}'
        chrome('--close', front=p.h)

@review
def chrome_two():
    """Two sessions at the same time have a window each."""
    p = users(); more = ['--user-data-dir=' + PROF, '--lang=en-US', '--offhandy-front=0', '--offhandy-idle=300']; runs = [Run(THEIRS, '--open', R.BASE + f'hard.html?case={s}', '--type', 'Post text', s * 60, session=s, more=more) for s in 'ab']; ends = [run.result() for run in runs]; time.sleep(.3)
    for s, (code, out, _) in zip('ab', ends): yield code or told(s).get('editor') != s * 60, f'{s}: exit {code}, the page has {told(s).get("editor")}: {out[-300:]}'
    yield len(R.chrome_windows()) != 3, f'{len(R.chrome_windows())} windows, not 3'; ui('--close', session='a'); code, out, _ = chrome('--list', 'Post text', session='b'); yield code or 'b' * 60 not in out or len(R.chrome_windows()) != 2, f'{len(R.chrome_windows())} windows, not 2: {out[-200:]}'; ui('--close', session='b')

@review
def chrome_two_start():
    """Two sessions open a page at the same moment while the user's Chrome does not run: each works in its own window."""
    for n in range(3):
        chrome_ended(); R.LOG.clear(); more = ['--user-data-dir=' + PROF, '--no-first-run', '--disable-sync', '--lang=en-US', f'--offhandy-shell={SHELL[0]}', '--offhandy-front=0', '--offhandy-idle=300']
        runs = [Run(THEIRS, '--open', R.BASE + f'hard.html?case={s}', '--type', 'Post text', s * 9, session=s, more=more) for s in 'ab']; ends = [run.result() for run in runs]; time.sleep(.3)
        for s, (code, out, _) in zip('ab', ends): yield code or told(s).get('editor') != s * 9, f'{s}: exit {code}, the page has {told(s).get("editor")}: {out[-300:]}'
        yield len(R.chrome_windows()) != 2, f'{len(R.chrome_windows())} windows, not 2'
        for s in 'ab': ui('--close', session=s)
        yield not wait(lambda: not R.chrome_windows(), 5), 'a window stays'

@review
def chrome_no_chrome():
    """The user's Chrome does not run: it starts as Edge does, while the user types in another program."""
    chrome_ended(); user = R.User(); time.sleep(.5); user.got.clear(); user.lost.clear(); typist = Typist(user.thread); h, wrong, why = opened(R.BASE + 'events.html', front=user.h); yield wrong, why
    ui('--close'); yield not gone(h), 'it did not close'; sent = typist.end(); got = ''.join(chr(a) for m, a in user.got if m == 'WM_CHAR'); yield got != sent or typist.lost or user.lost, f'{len(sent)} letters were typed, {len(got)} arrived'

@review
def chrome_no_chrome_desktop():
    """The user's Chrome does not run, and while it starts they come back to the desktop: its window waits until they have left it."""
    chrome_ended(); desk = small('Desk', 'Progman'); run = Run(THEIRS, '--open', R.BASE + 'events.html', more=['--user-data-dir=' + PROF, '--no-first-run', '--disable-sync', '--lang=en-US', f'--offhandy-shell={SHELL[0]}', '--offhandy-front=0', '--offhandy-idle=300'])
    for _ in range(6): ui('nothing', '--list', session='other', more=is_front(desk))  # the first ones can come before the run has begun
    yield wait(R.chrome_windows, 6), 'a window has opened while they work on the desktop'
    ui('nothing', '--list', session='other', more=is_front(desk, 11)); code, out, _ = run.result(); yield code, f'they have left the desktop: exit {code}: {out[-300:]}'; ui('--close')


def edge(*steps, front=None, idle=0, lang='en-US', **more):
    """Without that feature, because with it each page of a hidden Edge leaves objects in Explorer, until Explorer ends."""
    return ui('edge', *steps, more=['--user-data-dir=' + EPROF, '--no-first-run', '--disable-sync', '--lang=' + lang, '--disable-features=msWindowTabManagerPublic', f'--offhandy-shell={SHELL[0]}', f'--offhandy-front={front or 0}', f'--offhandy-idle={idle if front else 300}'], **more)
def edge_runs(): u.FindWindowExW.restype = w.HWND; return u.FindWindowExW(w.HWND(-3), None, 'Chrome_MessageWindow', EPROF)
def settings(name, part, **new):
    """Changes the settings in the test profile of an Edge that does not run. Returns the file and its old text."""
    file = os.path.join(EPROF, 'Default', name); os.makedirs(os.path.dirname(file), exist_ok=True); old = open(file, encoding='utf-8').read() if os.path.exists(file) else '{}'; whole = json.loads(old); whole.setdefault(part, {}).update(new)
    with open(file, 'w', encoding='utf-8') as f: json.dump(whole, f)
    return file, old
def cold(): yield not wait(lambda: not edge_runs(), 30), 'the Edge of the test before still runs'
def wired(h):
    if not any(wire.pid == pid_of(h) for wire in WIRES): Wire(pid_of(h), 'edge')


@review
def edge_form():
    """Edge does not run: it starts, on the real profile, and its first window is not the active one. The next --open goes on in that window."""
    yield from cold(); url = R.BASE + 'hard.html?case=edge'; h, wrong, why = opened(url, edge); yield wrong, why; wired(h)
    yield R.User.active(u.GetWindowThreadProcessId(w.HWND(h), None))[0], 'the first window has made itself the active one'; yield 'Packages' in os.path.realpath(os.path.join(EPROF, 'Local State')), 'Edge works on a private copy of the profile'
    code, out, _ = edge('--set', 'Full name', 'Ada', '--set', 'Plan', 'Team', '--click', 'Send form'); time.sleep(.3); sent = told('edge').get('sent', {}); yield code or (sent.get('name'), sent.get('plan'), sent.get('count')) != ('Ada', 'Team', 1), f'exit {code}, the page heard {sent}: {out[-300:]}'
    for address in url, url + '#part', R.BASE + 'more.html', R.BASE + 'more.html?case=again':
        code, out, _ = edge('--open', address, '--list', 'Test'); yield code or f'opened {address} in the same window' not in out or f'= "{address.split("#")[0]}' not in out, f'{address}: exit {code}: {out[-300:]}'
    code, out, _ = edge('--set', 'Amount', '5'); time.sleep(.3); yield code or told('again').get('num') != '5', f'exit {code}: {out[-300:]}'; yield R.chrome_windows() != {h}, f'the windows are {R.chrome_windows()}'
    code, out, _ = edge('--note', 'Edge job: --click X'); yield code or 'note about 127.0.0.1 saved' not in out, out; code, out, _ = edge('--open', 'http://127.0.0.1:1/'); yield code != 1 or 'Edge did not load' not in out or 'shows an error page' not in out, f'exit {code}: {out[-200:]}'
    code, out, _ = edge('--open', R.BASE + 'login.html', '--type', 'Password', 'x'); yield code != 1 or 'REFUSED' not in out or 'go on with edge' not in out, f'exit {code}: {out[-300:]}'
    ui('--close'); yield not gone(h), 'it did not close'; code, out, _ = edge('--list'); yield code != 1 or 'start with edge --open URL' not in out, out; yield from cold()

@review
def before_content():
    """A browser drops letters and clicks without a word until it has drawn a text or a picture of the page. Here that takes 1.5 s, and the click must come once."""
    users(); yield from cold()
    for name, browser in ('chrome', chrome), ('edge', edge):
        h, wrong, why = opened(R.BASE + 'early', browser); yield wrong, f'{name}: {why}'; code, out, _ = browser('--set', 'Full name', 'Ada'); yield code or 'set Edit "Full name" = "Ada"' not in out, f'{name}: exit {code}: {out[-300:]}'
        R.LOG.clear(); code, out, _ = browser('--open', R.BASE + 'early?again', '--click', 'Early icon'); time.sleep(.5); heard = [e['v'] for e in R.LOG if e['k'] == 'early']; yield code or len(heard) != 1, f'{name}: exit {code}, clicks {heard}: {out[-300:]}'
        ui('--close'); yield not gone(h), f'{name} did not close'

@review
def edge_front():
    """The user types in another program, then in their Chrome, while Edge starts, opens a second window, works and closes."""
    yield from cold(); question(); user = R.User(); time.sleep(.5); user.got.clear(); user.lost.clear(); typist = Typist(user.thread)
    def job(front, a, b):
        h, wrong, why = opened(R.BASE + f'hard.html?case={a}', edge, front=front); yield wrong, why; wired(h); g, wrong, why = opened(R.BASE + 'events.html', edge, front=front, session='other'); yield wrong, why
        code, out, _ = edge('--type', 'Guarded note', 'dirty', '--open', R.BASE + f'more.html?case={b}', '--set', 'Amount', '5', '--click', 'Bold text', '--close', front=front); yield code or not gone(h) or told(b).get('num') != '5', f'exit {code}: {out[-300:]}'
        edge('--close', front=front, session='other'); yield not gone(g), 'the second window did not close'
    yield from job(user.h, 'a', 'b'); sent = typist.end(); got = ''.join(chr(a) for m, a in user.got if m == 'WM_CHAR'); others = [m for m in user.got if m[0] != 'WM_CHAR']; yield got != sent or others or typist.lost or user.lost, f'{len(sent)} letters were typed, {len(got)} arrived; {others[:9]}'; n = len(sent)
    yield from cold(); p = users(); ui(M, '--tap', 'Long text'); thread = u.GetWindowThreadProcessId(w.HWND(p.h), None); typist = Typist(thread); yield from job(p.h, 'c', 'd')
    sent = typist.end(); long = one_more(thread, len(sent)); yield long != [len(sent) + 1] or typist.lost, f'{len(sent)} letters were typed in Chrome, the field has {long}, the focus moved in {typist.lost} looks'
    print(f'edge_front: {n} letters typed in another program and {len(sent)} in Chrome, all arrived')

@review
def edge_user_works():
    """The user works in Edge: nothing opens there, and the window of the job closes when they have left."""
    yield from cold(); h, wrong, why = opened(R.BASE + 'hard.html?case=edge', edge); yield wrong, why; wired(h); g, wrong, why = opened(R.BASE + 'events.html', edge, session='user'); yield wrong, why; u.SetWindowPos(w.HWND(g), None, 100, 60, 1100, 900, 0x14); before = R.chrome_windows()
    for steps, session in (['--open', R.BASE + 'events.html'], 'other'), (['--open', R.BASE + 'events.html'], 'app-test'), (['--click', 'Follow'], 'app-test'): code, out, _ = edge(*steps, front=g, session=session); yield code != 1 or 'the user is working in this program' not in out, f'{steps}: exit {code}: {out[-200:]}'
    yield 'page --open URL' not in edge('--open', R.BASE + 'events.html', front=g, idle=150)[1], 'after 150 s Windows would not give the front back'
    code, out, _ = ui('--close', more=[f'--offhandy-front={g}']); yield "in the user's Edge closes when they have left" not in out, out; time.sleep(1.5); yield R.chrome_windows() != before, 'a window has opened or closed'
    ui('--done', session='nobody'); yield not gone(h, 5), 'it did not close when the user had left'

@review
def edge_leaves():
    """A page that asks before it is left, in any language of the browser: the next --open and --close leave it."""
    for lang in 'en-US', 'de', 'fr', 'ar', 'ja':
        yield from cold(); h, wrong, why = opened(R.BASE + 'hard.html?case=one', edge, lang=lang); yield wrong, why; wired(h); question(); dirty = ['--type', 'Guarded note', 'dirty']
        code, out, _ = edge(*dirty, '--open', R.BASE + f'hard.html?case={lang}', *dirty); yield code or told(lang).get('guard') != 'dirty', f'{lang}: exit {code}: {out[-300:]}'; ui('--close'); yield not gone(h), f'{lang}: the page still asks'

@review
def edge_and_chrome():
    """One session has a window in each browser, and --close closes both."""
    yield from cold(); p = users(); a, wrong, why = opened(R.BASE + 'more.html?case=chrome'); yield wrong, why; b, wrong, why = opened(R.BASE + 'more.html?case=edge', edge); yield wrong, why; wired(b)
    for browser, name, n in (chrome, 'chrome', '5'), (edge, 'edge', '6'): code, out, _ = browser('--set', 'Amount', n); time.sleep(.3); yield code or told(name).get('num') != n, f'{name}: exit {code}: {out[-300:]}'
    ui('--close'); yield not gone(a) or not gone(b) or not u.IsWindow(w.HWND(p.h)), 'not only the two windows of the job have closed'

@review
def edge_every():
    """A run with --every keeps its window in Edge for itself: other steps of the session are refused there, and those of another one get a window of their own."""
    yield from cold(); users(); before, looks = R.chrome_windows(), []; form = R.BASE + 'more.html?case=form'
    run = threading.Thread(target=lambda: looks.append(edge('--open', R.BASE + 'keeper.html', '--wait', 'Amount', '.2', '--every', '2', '.3'))); run.start(); yield not wait(lambda: R.chrome_windows() - before, 20), 'no window has opened'; time.sleep(3)
    for steps in ['--open', form, '--set', 'Amount', '5'], ['--key', 'page', 'end']: code, out, _ = edge(*steps); yield code != 1 or 'a run of this session with --every looks at its window' not in out or '--as NAME' not in out, f'{steps}: exit {code}: {out[-300:]}'
    code, out, _ = edge('--open', form, '--set', 'Amount', '5', session='form'); yield code, f'another session: exit {code}: {out[-300:]}'; code, out, _ = edge('--list'); yield code or 'keeper' not in out, f'a look at the window: exit {code}: {out[-300:]}'
    code, out, _ = ui('--close'); yield code or 'a run with --every still looks at a window of this session' not in out or len(R.chrome_windows() - before) != 2, f'--close: exit {code}, {len(R.chrome_windows() - before)} windows, not 2: {out[-300:]}'
    run.join(); code, out, _ = looks[0]; yield code != 1 or 'none of "Amount"' not in out or '(look ' not in out, f'the run with --every: exit {code}: {out[-400:]}'
    code, out, _ = edge('--list', 'Amount', session='form'); yield code or 'Spinner "Amount" = 5' not in out, f'the field: exit {code}: {out[-300:]}'; ui('--close', session='form'); ui('--close'); yield from cold()

@review
def every_ends_its_own():
    """The --close of a run with --every closes only what that run has looked at, in Offhandy's own Chrome and in Edge. The other window of the session stays."""
    yield from cold(); users(); look = ['--open', R.BASE + 'keeper.html', '--wait', 'keeper', '9', '--every', '1', '.2', '--close']; form = ['--open', R.BASE + 'more.html?case=form', '--set', 'Amount', '5']
    for name, mine, other in ('edge', edge, ui), ('page', lambda *a: ui(*a) if a[0] == '--open' else ui('page', *a), edge):
        code, out, _ = mine(*form); yield code, f'{name}: exit {code}: {out[-300:]}'; before = R.chrome_windows(); code, out, _ = other(*look); yield code or 'seen at look' not in out, f'the run beside {name}: exit {code}: {out[-300:]}'
        yield not wait(lambda: R.chrome_windows() == before, 5), f'{name}: {len(R.chrome_windows())} windows, not {len(before)}'; code, out, _ = mine('--list', 'Amount'); yield code or 'Spinner "Amount" = 5' not in out, f'{name}: exit {code}: {out[-300:]}'; ui('--close'); yield from cold()

@review
def edge_download():
    """The window of the job is the last one of Edge, and a download runs: closing the window never ends it."""
    yield from cold(); settings('Preferences', 'download', default_directory=WORK, prompt_for_download=False)
    R.GUARD[0], R.LONG[0] = 'on', 0; h, wrong, why = opened(R.BASE + 'traps.html', edge); yield wrong, why; wired(h); code, out, _ = edge('--click', 'Long download'); yield code or not wait(lambda: R.LONG[0] > 15, 5), f'exit {code}, no download: {out[-300:]}'  # Edge asks only when the download has run for a moment
    ui('--close'); time.sleep(1); n = R.LONG[0]; time.sleep(1); yield R.LONG[0] <= n or gone(h), 'the download has ended'
    k.TerminateProcess(ctypes.c_void_p(k.OpenProcess(1, False, pid_of(h))), 1); WIRES[:] = [wire for wire in WIRES if wire.who != 'edge']; yield from cold()

@review
def edge_old_tabs():
    """Edge would bring back the tabs of the last time: it is not started. A user can set that; here only the engine reads it."""
    yield from cold(); file, old = settings('Secure Preferences', 'session', restore_on_startup=1)
    code, out, _ = edge('--open', R.BASE + 'events.html'); yield code != 1 or 'their tabs of the last time' not in out or edge_runs(), f'exit {code}: {out[-300:]}'
    with open(file, 'w', encoding='utf-8') as f: f.write(old)


def speed():
    """A page and a classic window with 2,000 controls each, in milliseconds with the start of the client."""
    bad = []
    for what, start, steps in ('page', lambda: Page('hard.html', 'app', H, '&rows=285'), [[H, '--list'], [H, '--click', 'Edit row 200'], [H, '--set', 'Pick row 150', 'on'], [H, '--set', 'Full name', 'Ada']]), ('classic window', lambda: Program('many'), [['Many controls', '--list'], ['Many controls', '--click', 'Entry 1501'], ['Many controls', '--set', 'Entry 1500', 'on']]):
        p = start()
        for line in steps:
            runs = [ui(*line) for _ in range(4)][1:]  # the first one finds a cold app
            if any(code for code, *_ in runs): bad.append(f'{line}: {runs[0][1][-200:]}')
            print(f'speed, {what}: {" ".join(line[1:])} {sorted(ms for *_, ms in runs)[1]} ms')
        p.end()
    return dict(case='speed', ok=not bad, ms=0, why=bad, output=[])


def install(tool):
    guard = R.Guard(); guard.start(); SHELL[:] = [pid for pid, program in guard.programs.items() if program.endswith(r'\explorer.exe')]; stop(); shutil.rmtree(EPROF, ignore_errors=True); shutil.rmtree(PROF, ignore_errors=True); hidden.no_sign_in(PROF); hidden.no_sign_in_outside(EPROF, os.path.join(WORK, 'edge-state'))
    R.copy('home', program=tool); engine()


def engine():
    """A new engine, also in place of one that hangs."""
    if ENGINE[0]: ENGINE[0].kill(); ENGINE[0].wait(); WIRES[:] = [wire for wire in WIRES if wire.who != 'engine']
    os.utime(R.exe()); ENGINE[0] = subprocess.Popen([R.exe(), '--engine'], creationflags=HIDE); Wire(ENGINE[0].pid, 'engine'); time.sleep(.3)


def stop():
    """Ends the engine and what the tests have started: the copy of the tool, the browsers with a test profile, the test windows."""
    if ENGINE[0]: ENGINE[0].kill()
    for process, file, line in R.programs(0x1001):
        if file == R.exe().lower() or any(part in line for part in (PROF, EPROF, os.path.join(WORK, 'heard'), FILES)): k.TerminateProcess(process, 1)
    time.sleep(1)


if __name__ == '__main__':
    a = sys.argv[1:]; special = dict(front=front, same_program=same_program, same_chrome=same_chrome, side_screen=side_screen, speed=speed, **REVIEW)
    if a == ['--cases']: print(*CASES, *special); sys.exit()
    if '--hidden' in a: a.remove('--hidden'); hidden.run(__file__, a, WORK, 1800)
    if a[:1] != ['--log']: sys.exit('only with --hidden: nothing may appear on the screen of the user')
    sys.stdout = sys.stderr = open(a[1], 'a', encoding='utf-8', buffering=1); a = a[2:]; tool = a.pop(0)
    names = [n for n in [*CASES, *special] if not a or any(re.fullmatch(p, n) for p in a)]; install(tool); results = []
    try:
        for n in names:
            if n in special: [u.PostMessageW(w.HWND(h), 0x10, 0, 0) for h in R.chrome_windows()]; wait(lambda: not R.chrome_windows())
            t = time.time()
            try: r = special[n]() if n in special else run(n, CASES[n]); r['ms'] = r['ms'] or round(1000 * (time.time() - t))
            except Exception as error: r = dict(case=n, ok=False, ms=0, why=[f'{type(error).__name__}: {error}'], output=[])
            results.append(r); print(f'{"PASS" if r["ok"] else "FAIL"} {n} {r["ms"]} ms' + ('' if r['ok'] else ' - ' + '; '.join(r['why']) + '\n     > ' + '\n     > '.join(r['output'][-12:])), flush=True)
    finally: stop(); shutil.rmtree(EPROF, ignore_errors=True)
    good = sum(r['ok'] for r in results); print(f'{good} passed, {len(results) - good} failed'); sys.exit(good != len(results))
