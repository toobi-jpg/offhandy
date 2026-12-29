"""Tests observe.py: takes each thing away from its user for 5 milliseconds, gives it back, and looks whether that was seen. Runs in the test VM, because it uses the real mouse and keyboard."""
import ctypes, json, pathlib, subprocess, sys, time, tkinter, unittest
from ctypes import wintypes

user32 = ctypes.WinDLL('user32')
user32.GetForegroundWindow.restype = user32.GetAncestor.restype = wintypes.HWND
NOTHING = {'front_changes': 0, 'front_seconds': 0, 'front_windows': [], 'pointer_moves': 0, 'mouse_events': 0, 'key_events': 0, 'clipboard_changed': False, 'when': []}


@unittest.skipUnless(pathlib.Path(r'C:\lab').exists(), 'it takes the real mouse, keyboard and clipboard, so it runs only in the test VM')
class Observe(unittest.TestCase):
    def seen(self, *thefts, options=()):
        user = subprocess.Popen([sys.executable, pathlib.Path(__file__).with_name('observe.py'), *options], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.assertEqual(user.stdout.readline(), 'ready\n')
        for theft in thefts: theft()
        time.sleep(0.3); return json.loads(user.communicate('stop\n', 20)[0])

    def test_nothing(self): self.assertEqual(self.seen(lambda: time.sleep(2)), NOTHING)

    def test_window_under_the_pointer_takes_nothing(self):
        def appear(): window = user32.CreateWindowExW(0x08000008, 'Edit', 'Note', 0x80000000, 100, 600, 300, 200, None, None, None, None); user32.ShowWindow(window, 4); time.sleep(0.5); user32.DestroyWindow(window)
        self.assertEqual(self.seen(appear), NOTHING)

    def test_window_that_opens_behind_takes_nothing(self):
        """Windows gives the front to nobody while the user types."""
        def start(): subprocess.run([sys.executable, '-c', 'import time, tkinter; time.sleep(2); window = tkinter.Tk(); window.after(1000, window.destroy); window.mainloop()'])
        seen = self.seen(start, options=['--type']); self.assertEqual({key: seen[key] for key in NOTHING}, NOTHING); self.assertEqual(seen['letters_lost'], 0, seen)

    def test_front_window(self):
        thief = tkinter.Tk(); thief.title('Thief'); thief.update(); window = user32.GetAncestor(thief.winfo_id(), 2)

        def steal():
            mine = user32.GetForegroundWindow()
            while user32.GetForegroundWindow() != window: user32.keybd_event(0xFF, 0, 2, 0); user32.SetForegroundWindow(window)  # Windows refuses it at times
            time.sleep(0.005); user32.SetForegroundWindow(mine); self.assertEqual(user32.GetForegroundWindow(), mine); time.sleep(0.2)
        seen = self.seen(steal, steal, thief.update, steal, steal); thief.destroy()
        self.assertEqual((seen['front_changes'], seen['front_windows']), (4, ['Thief (TkTopLevel)']), seen); self.assertTrue(0.01 < seen['front_seconds'] < 1, seen)
        self.assertEqual([what for _, what in seen['when']], ['Thief (TkTopLevel)'] * 4, seen); self.assertEqual(seen['when'], sorted(seen['when']))

    def test_window_of_the_user_is_closed(self):
        seen = self.seen(lambda: user32.PostMessageW(wintypes.HWND(user32.FindWindowW(None, 'Diary')), 0x10, 0, 0), lambda: time.sleep(0.2))
        self.assertEqual((seen['front_changes'], seen['front_windows']), (1, ['(the window of the user was closed)']), seen)

    def test_pointer_is_put_away_and_back(self):
        def move(): x, y = 200, 700; user32.SetCursorPos(x + 300, y); time.sleep(0.005); user32.SetCursorPos(x, y)
        self.assertEqual(self.seen(move), NOTHING | {'pointer_moves': 2})

    def test_click(self):
        def click(): user32.mouse_event(2, 0, 0, 0, 0); time.sleep(0.005); user32.mouse_event(4, 0, 0, 0, 0)
        self.assertEqual(self.seen(click), NOTHING | {'mouse_events': 2})

    def test_key(self):
        def key(): user32.keybd_event(0x7E, 0, 0, 0); time.sleep(0.005); user32.keybd_event(0x7E, 0, 2, 0)  # F15, which no program uses
        self.assertEqual(self.seen(key), NOTHING | {'key_events': 2})

    def test_clipboard_is_borrowed(self):
        def borrow():
            for text in ('stolen', 'the last thing that the user has copied'): subprocess.run('clip', input=text, text=True, creationflags=subprocess.CREATE_NO_WINDOW)
        seen = self.seen(borrow); self.assertEqual({what for _, what in seen.pop('when')}, {'clipboard'}); self.assertEqual(seen | {'when': []}, NOTHING | {'clipboard_changed': True})

    def test_user_types(self):
        seen = self.seen(lambda: time.sleep(4), options=['--type'])
        self.assertTrue(12 <= seen['letters_typed'] <= 20 and seen['letters_lost'] == seen['letters_strange'] == seen['key_events'] == 0, seen)


class Letters(unittest.TestCase):
    def test_letters_in_common(self):
        from observe import common
        text = 'every edit goes into a queue ' * 40  # the same words come again, and a letter that is gone must not move all after it to another copy
        for written, same in ((text, len(text)), (text[:500] + text[510:], len(text) - 10), (text[:100] + 'x' + text[100:], len(text)), ('', 0)): self.assertEqual(common(text, written), same)


if __name__ == '__main__': unittest.main()
