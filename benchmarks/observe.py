"""Sits in the test VM in the place of a user, and notes what a tool takes away from them: the front window, the mouse, the keyboard and the clipboard.
  python observe.py            opens the user's own window in front, says "ready", and gives one line of JSON when it gets a line
  python observe.py --type     the user also types, 5 letters per second. Letters that do not arrive in the window are lost
  python observe.py --type --device     the same, but it only says "key a", and whoever reads that presses the key on the keyboard of the VM. A key of a program
                               has a mark, and some tools look at it: they stop for a user at the keyboard and not for a program
A user who types notices after 3 seconds that the window is gone, and brings it back.
Nothing is too short to be seen: Windows calls this program when a key or a button is pressed, keeps the last places of the pointer and counts the changes of the
clipboard. Its reports about the front window are not enough: it leaves out some changes, and names windows that wanted to come to the front but did not. So this
program also looks each millisecond, and counts only what really was in front. test_observe.py tests it with changes of 5 milliseconds."""
import ctypes, json, sys, threading, time, tkinter
from ctypes import wintypes

user32, kernel32 = ctypes.WinDLL('user32'), ctypes.WinDLL('kernel32')
TEXT = '''the sync now works offline every edit goes into a queue on the disk first and a worker sends it when the network is back so nothing waits for the server any more
i moved the retry out of the client because it hid real errors a failed push stays in the queue and the status bar shows how many are left
the old lock is gone too each file has its own so a slow upload no longer holds up the editor when you save while a push is running the newer edit wins and the older one is dropped
i tested it with the network off for an hour and with two windows on the same file please look at the queue first that is where the order matters'''.replace('\n', ' ') + ' '
OURS = 0x0FF4A9D  # marks the keys that this user presses
PLACE = 200, 700  # of the pointer
INJECTED = {13: 0x12, 14: 0x03}  # flags of the keyboard hook and of the mouse hook: a program made this event, not a device
WinEvent = ctypes.WINFUNCTYPE(None, wintypes.HANDLE, wintypes.DWORD, wintypes.HWND, wintypes.LONG, wintypes.LONG, wintypes.DWORD, wintypes.DWORD)
Hook = ctypes.WINFUNCTYPE(ctypes.c_ssize_t, ctypes.c_int, wintypes.WPARAM, wintypes.LPARAM)
user32.SetWinEventHook.argtypes = [wintypes.DWORD, wintypes.DWORD, wintypes.HMODULE, WinEvent, wintypes.DWORD, wintypes.DWORD, wintypes.DWORD]; user32.SetWinEventHook.restype = wintypes.HANDLE
user32.SetWindowsHookExW.argtypes = [ctypes.c_int, Hook, wintypes.HINSTANCE, wintypes.DWORD]; user32.SetWindowsHookExW.restype = wintypes.HANDLE
user32.CallNextHookEx.argtypes = [wintypes.HANDLE, ctypes.c_int, wintypes.WPARAM, wintypes.LPARAM]; user32.CallNextHookEx.restype = ctypes.c_ssize_t
user32.GetForegroundWindow.restype = user32.GetAncestor.restype = wintypes.HWND; kernel32.GetModuleHandleW.restype = wintypes.HMODULE


class MouseEvent(ctypes.Structure): _fields_ = [('point', wintypes.POINT), ('data', wintypes.DWORD), ('flags', wintypes.DWORD), ('time', wintypes.DWORD), ('extra', ctypes.c_size_t)]
class KeyEvent(ctypes.Structure): _fields_ = [('vk', wintypes.DWORD), ('scan', wintypes.DWORD), ('flags', wintypes.DWORD), ('time', wintypes.DWORD), ('extra', ctypes.c_size_t)]
class Place(ctypes.Structure): _fields_ = [('x', ctypes.c_int), ('y', ctypes.c_int), ('time', wintypes.DWORD), ('extra', ctypes.c_size_t)]
class Key(ctypes.Structure): _fields_ = [('vk', wintypes.WORD), ('scan', wintypes.WORD), ('flags', wintypes.DWORD), ('time', wintypes.DWORD), ('extra', ctypes.c_size_t)]
class Input(ctypes.Structure): _fields_ = [('type', wintypes.DWORD), ('key', Key), ('rest', ctypes.c_byte * 8)]


def press(vk):
    """A real key: goes to whatever window is in front."""
    keys = (Input * 2)(Input(1, Key(vk, user32.MapVirtualKeyW(vk, 0), 0, 0, OURS)), Input(1, Key(vk, user32.MapVirtualKeyW(vk, 0), 2, 0, OURS)))
    user32.SendInput(2, keys, ctypes.sizeof(Input))


def name(window):
    kind, title = ctypes.create_unicode_buffer(80), ctypes.create_unicode_buffer(80)
    user32.GetClassNameW(wintypes.HWND(window), kind, 80); user32.GetWindowTextW(wintypes.HWND(window), title, 80); return f'{title.value} ({kind.value})'


def common(typed, written):
    """How many letters both texts have in the same order: the longest common subsequence, one bit for each letter that was typed."""
    where, every = {}, (1 << len(typed)) - 1; open_ = every
    for i, letter in enumerate(typed): where[letter] = where.get(letter, 0) | 1 << i
    for letter in written: hit = open_ & where.get(letter, 0); open_ = (open_ + hit | open_ - hit) & every
    return len(typed) - open_.bit_count()


def places():
    """The last places of the pointer with their times, the newest first. Windows keeps 64, also those where a program put it only for a moment."""
    here, last = wintypes.POINT(), (Place * 64)(); user32.GetCursorPos(ctypes.byref(here))
    count = user32.GetMouseMovePointsEx(ctypes.sizeof(Place), ctypes.byref(Place(here.x, here.y)), last, 64, 1)  # GMMP_USE_DISPLAY_POINTS
    return [((place.x, place.y), place.time) for place in last[:count]] if count > 0 else [((here.x, here.y), kernel32.GetTickCount())]


class Watch(threading.Thread):
    """Counts what programs do with the front window, the mouse and the keyboard of the user, whose own window is mine."""
    def __init__(self, mine):
        super().__init__(daemon=True); self.mine, self.ready = mine, threading.Event(); self.forget()

    def forget(self):
        self.reported, self.lost, self.left, self.away, self.others, self.mouse, self.keys, self.device = 0, 0, None, 0.0, set(), 0, 0, 0
        self.since, self.clipboard = kernel32.GetTickCount(), user32.GetClipboardSequenceNumber()
        self.began, self.when = time.perf_counter(), []

    def run(self):
        front, mouse, keys = WinEvent(self.front), Hook(self.event(14, MouseEvent)), Hook(self.event(13, KeyEvent)); module = kernel32.GetModuleHandleW(None)
        made = [user32.SetWinEventHook(3, 3, None, front, 0, 0, 0), user32.SetWindowsHookExW(14, mouse, module, 0), user32.SetWindowsHookExW(13, keys, module, 0)]  # EVENT_SYSTEM_FOREGROUND, WH_MOUSE_LL, WH_KEYBOARD_LL
        if all(made): self.ready.set()
        threading.Thread(target=self.look, daemon=True).start()
        message = wintypes.MSG()
        while user32.GetMessageW(ctypes.byref(message), None, 0, 0) > 0: pass  # the hooks are called from in here

    def front(self, hook, event, window, *_):
        if window != self.mine and window == user32.GetForegroundWindow(): self.reported += 1; self.others.add(name(window))

    def look(self):
        front, copied = self.mine, user32.GetClipboardSequenceNumber()
        while True:
            before, front, now = front, user32.GetForegroundWindow(), time.perf_counter()
            if before == self.mine != front: self.lost += 1; self.left = now; self.note(now, name(front))
            elif front == self.mine and self.left: self.away += now - self.left; self.left = None
            if front not in (before, self.mine, None): self.others.add(name(front))
            if copied != (copied := user32.GetClipboardSequenceNumber()): self.note(now, 'clipboard')
            time.sleep(0.001)

    def note(self, now, what): self.when.append([round(now - self.began, 3), what])  # so that one can find the step that did it

    def event(self, kind, shape):
        def seen(code, message, data):
            if code == 0:
                event = shape.from_address(data)
                if event.flags & INJECTED[kind] and event.extra != OURS:
                    if kind == 14: self.mouse += 1
                    else: self.keys += 1
                elif kind == 13 and not event.flags & 0x90: self.device += 1  # not of a program, and pressed, not let go
            return user32.CallNextHookEx(None, code, message, data)
        return seen

    def result(self):
        away = self.away + (time.perf_counter() - self.left if self.left else 0)
        path = [place for place, when in places() if (when - self.since) & 0xFFFFFFFF < 2 ** 31] + [PLACE]
        return {'front_changes': max(self.reported, self.lost), 'front_seconds': round(away, 3), 'front_windows': sorted(self.others)[:5], 'pointer_moves': sum(a != b for a, b in zip(path, path[1:])),
                'mouse_events': self.mouse, 'key_events': self.keys, 'clipboard_changed': user32.GetClipboardSequenceNumber() != self.clipboard, 'when': self.when[:20]}


class User:
    def __init__(self, types, device):
        self.window = tkinter.Tk(); self.window.title('Diary'); self.window.geometry('460x260+40+560')
        self.page = tkinter.Text(self.window, font=('Segoe UI', 12), wrap='word'); self.page.pack(fill='both', expand=True)
        self.window.clipboard_clear(); self.window.clipboard_append('the last thing that the user has copied'); self.window.update()
        self.handle = user32.GetAncestor(self.window.winfo_id(), 2)  # the window with the frame
        user32.SetCursorPos(*PLACE); self.come_back(); end = time.monotonic() + 10
        while user32.GetForegroundWindow() != self.handle:
            if time.monotonic() > end: sys.exit('the window of the user does not come to the front')
            time.sleep(0.1); self.come_back()
        self.types, self.device, self.typed, self.text, self.next, self.over = types, device, '', TEXT * 4, time.monotonic() + 1, False
        self.watch = Watch(self.handle); self.watch.start()
        if not self.watch.ready.wait(10): sys.exit('Windows did not take the hooks')
        time.sleep(0.2); self.watch.forget()  # what the user did to begin does not count
        self.window.protocol('WM_DELETE_WINDOW', self.closed)
        threading.Thread(target=self.wait, daemon=True).start()
        print('ready', flush=True); self.look(); self.window.mainloop()

    def wait(self): sys.stdin.readline(); self.over = True
    def closed(self): self.watch.lost += 1; self.watch.others.add('(the window of the user was closed)')  # it stays, so that the run goes on

    def come_back(self):
        press(0xFF)  # Windows lets a program to the front only when it had the last input: an empty key is enough
        user32.SetForegroundWindow(self.handle); self.page.focus_force(); self.window.update()

    def look(self):
        now = time.monotonic()
        if self.over: return self.end()
        if self.types and self.watch.left and time.perf_counter() - self.watch.left > 3: self.come_back()
        if self.types and now >= self.next:
            letter = self.text[len(self.typed)]; self.typed += letter; self.next += 0.2
            if self.device: print('key', letter.replace(' ', 'spc'), flush=True)
            else: press(ord(letter.upper()))
        self.window.after(5, self.look)

    def end(self):
        time.sleep(0.5); self.window.update(); result = self.watch.result()
        if self.device and not self.watch.device: sys.exit('no key came from the keyboard')
        if self.types:
            written = self.page.get('1.0', 'end-1c')
            same = common(self.typed, written)
            result |= {'letters_typed': len(self.typed), 'letters_lost': len(self.typed) - same, 'letters_strange': len(written) - same, 'keys_unseen': len(self.typed) - self.watch.device if self.device else 0, 'typed': self.typed, 'written': written}
        print(json.dumps(result), flush=True); self.window.destroy()


if __name__ == '__main__': User('--type' in sys.argv, '--device' in sys.argv)
