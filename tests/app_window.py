# python app_window.py LOG KIND [SECONDS]     a small program for app_tests.py: a window with the classic controls of Windows
# (KIND classic), one with 2,000 buttons (many), or two of them where the user types in the second (both). KIND small, with
# TITLE CLASS X Y WIDTH HEIGHT after SECONDS, is a window with few controls. Its TITLE says what it does when it closes: "Asks",
# "Asks later" (when it has gone), "Inside" (it asks in the window itself), "Hides", "Shrinks" or "Stays"; "Drags" has what a drag can hit, see drags(). The box of "Bare" has no title, and
# "Beside" shows a small window without one over its box. "Slow" has a question that comes late, and "Pages" two pages that look the same, see small(). It writes what it hears as JSON lines to LOG, and ends
# after SECONDS. KIND drawn draws all of its texts itself and has no names for them. KIND guide has ten buttons with names, and over them a dialog that draws its texts itself, in small letters. With the TITLE "Unaware" it knows nothing of the scaling of the screen, and "Busy" does not answer for a while when it is clicked.
import ctypes, json, os, sys, threading, time
from ctypes import wintypes as w
u, k = ctypes.windll.user32, ctypes.windll.kernel32
if 'Unaware' not in sys.argv: u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
LOG, KIND, SECONDS = sys.argv[1], sys.argv[2], float(sys.argv[3]) if len(sys.argv) > 3 else 600
proc = ctypes.WINFUNCTYPE(ctypes.c_ssize_t, w.HWND, w.UINT, ctypes.c_size_t, ctypes.c_ssize_t)
u.DefWindowProcW.argtypes = u.SendMessageW.argtypes = [w.HWND, w.UINT, ctypes.c_size_t, ctypes.c_ssize_t]; u.DefWindowProcW.restype = u.SendMessageW.restype = ctypes.c_ssize_t
u.CreateWindowExW.argtypes = [w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD] + [ctypes.c_int] * 4 + [w.HWND, ctypes.c_void_p, w.HINSTANCE, ctypes.c_void_p]; u.CreateWindowExW.restype = w.HWND
u.CreateMenu.restype = u.CreatePopupMenu.restype = u.GetMenu.restype = ctypes.c_void_p; u.AppendMenuW.argtypes = [ctypes.c_void_p, w.UINT, ctypes.c_size_t, w.LPCWSTR]
u.SetTimer.argtypes = [w.HWND, ctypes.c_size_t, w.UINT, ctypes.c_void_p]
log = open(LOG, 'a', encoding='utf-8', buffering=1)
note = lambda what, value=1: (SAID.append([what, value]), log.write(json.dumps([what, value]) + '\n'))
ids, by_id, FIELD, CHANGED, TOP, SAID, APPS = {}, {}, [None], set(), [None], [], []


def text(h):
    b = ctypes.create_unicode_buffer(5000); u.SendMessageW(h, 0xD, 5000, ctypes.addressof(b)); return b.value


def add(parent, kind, name, style, x, y, wide=180, high=24, key=None):
    n = len(by_id) + 1; key = key or name; h = u.CreateWindowExW(0, kind, name, 0x50000000 | style, x, y, wide, high, parent, n, None, None); ids[key], by_id[n] = h, key; return h


def fill(h, message, *entries):
    for e in entries: b = ctypes.create_unicode_buffer(e); u.SendMessageW(h, message, 0, ctypes.addressof(b))


class Item(ctypes.Structure):  # TCITEMW and, with the text at the same place, the first part of LVITEMW
    _fields_ = [('mask', w.UINT), ('a', w.DWORD), ('b', w.DWORD), ('text', w.LPWSTR), ('n', ctypes.c_int), ('i', ctypes.c_int), ('l', w.LPARAM)]
class Row(ctypes.Structure):
    _fields_ = [('mask', w.UINT), ('item', ctypes.c_int), ('sub', ctypes.c_int), ('state', w.UINT), ('stateMask', w.UINT), ('text', w.LPWSTR), ('more', ctypes.c_byte * 64)]
class Column(ctypes.Structure):
    _fields_ = [('mask', w.UINT), ('fmt', ctypes.c_int), ('wide', ctypes.c_int), ('text', w.LPWSTR), ('more', ctypes.c_byte * 32)]


class Key(ctypes.Structure):  # TBBUTTON
    _fields_ = [('image', ctypes.c_int), ('id', ctypes.c_int), ('state', ctypes.c_byte), ('style', ctypes.c_byte), ('more', ctypes.c_byte * 6), ('data', ctypes.c_size_t), ('text', w.LPWSTR)]
class Leaf(ctypes.Structure):  # TVINSERTSTRUCTW
    _fields_ = [('parent', ctypes.c_void_p), ('after', ctypes.c_void_p), ('mask', w.UINT), ('item', ctypes.c_void_p), ('state', w.UINT), ('stateMask', w.UINT), ('text', w.LPWSTR), ('n', ctypes.c_int), ('more', ctypes.c_byte * 24)]


def heard(h, n, code, child):
    key = by_id.get(n)
    if key is None: note('menu', n) if n > 900 else None; return modal(h) if n > 900 and KIND == 'small' else None
    if key == 'Box' and code == 0: note('Box'); return modal(h)
    if key == 'Hang': note('hang'); return time.sleep(40)
    if key == 'To the front' and code == 0: u.keybd_event(0x12, 0, 0, 0); u.keybd_event(0x12, 0, 2, 0); return note('front', u.SetForegroundWindow(w.HWND(u.GetAncestor(h, 2))))  # as File Explorer does it: Windows allows it after a key
    if key in ('Close the window', 'Closes it') and code == 0: note('closing'); return u.DestroyWindow(u.GetAncestor(h, 2))
    if key == 'Ask' and code == 0: return question(h)
    if key == 'Slow question' and code == 0: u.EnableWindow(h, False); return u.SetTimer(h, 9, 700, None)
    if key == 'Work alone' and code == 0: u.EnableWindow(h, False); return u.SetTimer(h, 10, 3000, None)
    if key == 'Code' and code == 0x300: u.SetTimer(h, 11, 2000, None)
    if key == 'Late' and code == 0: u.SetTimer(h, 7, 900, None)
    if key in ('Header', 'Footer') and code == 0: [u.ShowWindow(w.HWND(ids[name + ' page']), 4 if name == key else 0) for name in ('Header', 'Footer')]
    if key == 'Confirm' and code == 0: note('Confirm'); return u.DestroyWindow(h)
    kind = ctypes.create_unicode_buffer(60); u.GetClassNameW(w.HWND(child), kind, 60); kind = kind.value.lower()
    if kind == 'button' and code == 0: note(key, u.SendMessageW(child, 0xF0, 0, 0))  # BM_GETCHECK
    elif kind == 'edit' and code in (0x300, 0x200): note(key + (' taken' if code == 0x200 else ''), text(child))  # EN_CHANGE, EN_KILLFOCUS
    elif kind == 'combobox' and code in (1, 5): note(key, u.SendMessageW(child, 0x147, 0, 0) if code == 1 else text(child))  # CBN_SELCHANGE, CBN_EDITCHANGE
    elif kind == 'listbox' and code == 2: note(key + ' twice', u.SendMessageW(child, 0x188, 0, 0)); u.SetWindowTextW(w.HWND(h), 'Classic test, opened')  # LBN_DBLCLK
    elif kind == 'listbox' and code == 1: note(key, u.SendMessageW(child, 0x188, 0, 0))
    if key == 'Quality' and code == 1 and u.SendMessageW(child, 0x147, 0, 0) == 1: u.SendMessageW(child, 0x14E, 0, 0)  # CB_SETCURSEL: the program does not take "Medium", and puts the box back
    if kind == 'combobox' and code == 5: CHANGED.add(key)
    if kind == 'combobox' and code == 4 and key in CHANGED: note(key + ' taken', text(child))  # CBN_KILLFOCUS, as many programs do it
    if key == 'City' and code == 6: u.SendMessageW(child, 0x14F, 1, 0)  # CBN_EDITUPDATE, CB_SHOWDROPDOWN: it shows the entries while someone types
    if kind == 'combobox' and code in (7, 8): note(key + ' list', 'open' if code == 7 else 'closed')  # CBN_DROPDOWN, CBN_CLOSEUP


def terminal():
    """The name that this Windows gives the entry "Open PowerShell window here" of File Explorer."""
    name = ctypes.create_unicode_buffer(200); assert not ctypes.windll.shlwapi.SHLoadIndirectString('@shell32.dll,-8508', name, 200, None); return name.value


def context(h, child):
    """A context menu as most programs make it, which tells its caller what was chosen. With the button "Apply" the program asks for the front first."""
    key = by_id.get(u.GetDlgCtrlID(w.HWND(child))); note('context of', key)
    if key == 'Loud': u.ShowWindow(top('No menu', 300, 300, 400, 200, menu=u.GetMenu(w.HWND(h))), 4); return True  # a window with a menu bar, as a menu it would be an odd one
    if key not in ('Files', 'Apply'): return False
    menu, more = u.CreatePopupMenu(), u.CreatePopupMenu(); u.AppendMenuW(more, 0, 913, '&Deep entry'); u.AppendMenuW(more, 0, 914, 'Close')
    for flags, n, name in (0, 911, '&Open\tEnter'), (1, 912, 'Paste'), (0x800, 0, None), (0x10, more, 'More'), (0, 915, 'Close'), (0, 916, 'Remove'), (0, 917, 'Twice'), (0, 918, 'Twice'), (0, 919, terminal()), (0, 920, terminal() + ' too'), (0, 922, 'Open...'), *((0, 921, app) for app in APPS): u.AppendMenuW(menu, flags, n, name)
    if key == 'Apply': note('front', u.SetForegroundWindow(h))
    at = w.POINT(); u.GetCursorPos(ctypes.byref(at)); u.TrackPopupMenu.argtypes = [ctypes.c_void_p, w.UINT] + [ctypes.c_int] * 3 + [w.HWND, ctypes.c_void_p]
    note('chosen', u.TrackPopupMenu(menu, 0x100, at.x, at.y, 0, h, None)); u.DestroyMenu(ctypes.c_void_p(menu)); return True


def twins(h):
    """The list as a table, with two files of one name in it. Only their sizes are different. The names can be changed, and only a click on them hits a file."""
    u.SetWindowLongW(w.HWND(h), -16, u.GetWindowLongW(w.HWND(h), -16) & ~3 | 0x201); u.SendMessageW(h, 0x1009, 0, 0)  # LVS_REPORT with LVS_EDITLABELS, LVM_DELETEALLITEMS
    for i, name in enumerate(('Name', 'Size')): column = Column(6, 0, 120, name); u.SendMessageW(h, 0x1061, i, ctypes.addressof(column))
    for i, size in enumerate(('1 KB', '2 KB')):
        for sub, name in enumerate(('twin.txt', size)): row = Row(1, i, sub, 0, 0, name); u.SendMessageW(h, 0x1074 if sub else 0x104D, i if sub else 0, ctypes.addressof(row))


DRAWN = {}  # the texts of each window that draws itself, each with its place
SMALL = {}  # the height of the letters where it is not 20, and the place of the coloured button under a text


def paint(h):
    s = ctypes.create_string_buffer(80); dc = w.HDC(u.BeginPaint(w.HWND(h), s)); g = ctypes.windll.gdi32; g.CreateFontW.restype = ctypes.c_void_p
    size, button = SMALL.get(h, (20, None))
    if button: g.CreateSolidBrush.restype = ctypes.c_void_p; brush = ctypes.c_void_p(g.CreateSolidBrush(0xF3BABB)); u.FillRect(dc, ctypes.byref(w.RECT(*button)), brush); g.DeleteObject(brush); g.SetBkMode(dc, 1)
    font = ctypes.c_void_p(g.CreateFontW(-size, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 4, 0, 'Segoe UI')); g.SelectObject(dc, font)
    for name, (x, y) in DRAWN[h].items(): shown = name.split('#')[0]; g.TextOutW(dc, x, y, shown, len(shown))
    u.EndPaint(w.HWND(h), s); g.DeleteObject(font)


def pressed(h, x, y):
    name = next((name for name, (left, top) in DRAWN[h].items() if 0 <= x - left < 160 and 6 <= y - top < 20), None); note(name or 'beside'); note('presses', sum(e[0] == 'presses' for e in SAID) + 1)
    if name == 'Open menu': menu = u.CreateWindowExW(0, 'AppTest', '', 0x80800000, 500, 300, 300, 200, None, None, None, None); DRAWN[menu] = {'Color picker': (30, 40)}; u.ShowWindow(menu, 4)
    if name == 'Color picker': return u.ShowWindow(w.HWND(h), 0)  # as many menus, it hides and goes later
    if name == 'View': u.SetTimer(h, 8, 1500, None)
    DRAWN[h]['Pressed'] = (30, 100) if h != TOP[0] else (400, 400); u.InvalidateRect(w.HWND(h), None, True)


def loop(h, key):
    """The keys that only the message loop of a program hears, before any window."""
    if h not in DRAWN or not 0x70 <= key <= 0x7B: return False
    note('loop key', key); DRAWN[h]['Pressed'] = (400, 400); return u.InvalidateRect(w.HWND(h), None, True)


def on(h, m, a, b):
    if h in DRAWN and m == 0xF: paint(h); return 0
    if h in DRAWN and m == 0x201: pressed(h, b & 0xffff, b >> 16); return 0
    if h in DRAWN and m == 0x113 and a == 8: u.KillTimer(w.HWND(h), 8); DRAWN[h]['Mixer opened'] = (400, 300); DRAWN[h].pop('Loading now'); u.InvalidateRect(w.HWND(h), None, True)
    if m == 0x7B and context(h, a): return 0
    if m == 0x111: heard(h, a & 0xffff, a >> 16 & 0xffff, b)
    elif m == 0x4E:  # WM_NOTIFY
        head = ctypes.cast(b, ctypes.POINTER(ctypes.c_void_p * 2)).contents; code = ctypes.cast(b + 16, ctypes.POINTER(ctypes.c_int)).contents.value; key = by_id.get(head[1])
        if code == -551: note(key, u.SendMessageW(ids[key], 0x130B, 0, 0))  # TCN_SELCHANGE
        if code == -3 and key == 'Files': note('opened', ctypes.cast(b + 24, ctypes.POINTER(ctypes.c_int)).contents.value); u.SetWindowTextW(w.HWND(ids['User name label']), 'Opened')  # NM_DBLCLK
        if code == -451: note(key)  # TVN_SELCHANGEDW
        if code == -749: note(key)  # MCN_SELCHANGE
        if code == -101 and ctypes.cast(b + 32, ctypes.POINTER(w.UINT)).contents.value & 2: note(key, ctypes.cast(b + 24, ctypes.POINTER(ctypes.c_int)).contents.value)  # LVN_ITEMCHANGED, selected
    elif m == 0x203: note('second press a double click')  # WM_LBUTTONDBLCLK: this class does not ask for it
    elif m == 0x201: note('down', (b & 0xffff) // 100); note('downs', sum(e[0] == 'downs' for e in SAID) + 1); u.SetWindowTextW(w.HWND(ids.get('User name label')), 'Down'); text(h) == 'Busy' and time.sleep(3)
    elif m == 0x114: note('Limit', u.SendMessageW(b, 0x400, 0, 0))  # WM_HSCROLL, TBM_GETPOS
    elif m == 0x8002: note('hang'); time.sleep(a); note('awake')  # a test wants a window that does not answer
    elif m == 0x102: note('WM_CHAR', a)
    elif m == 0x117: note('menu opens')  # WM_INITMENUPOPUP
    elif m == 0x112 and a & 0xFFF0 == 0xF150: note('front to', b)  # WM_SYSCOMMAND, SC_HOTKEY
    elif m == 0x8003: twins(ids['Files'])
    elif m == 0x8004: DRAWN[h]['Swapped'] = DRAWN[h].pop('Render#1'); u.InvalidateRect(w.HWND(h), None, True)  # another sign at the same place
    elif m == 0x100: note('key down', a)
    elif m == 0x8001: u.SetActiveWindow(w.HWND(h)); u.SetFocus(w.HWND(FIELD[0]))  # a test asks for the keyboard of the user back
    elif m == 0x202: note('released')
    elif m == 0x200 and a & 1 and h == ids.get('Fragile'): u.DestroyWindow(h); drags(ids['Drags'])
    elif m == 0x113 and a == 7: u.KillTimer(h, 7); KIND == 'small' and u.SetWindowPos(w.HWND(h), None, 130, 120, 0, 0, 0x15); add(h, 'Static', 'The late text', 0, 420, 420)
    elif m == 0x113 and a in (9, 10, 11): u.KillTimer(h, a); modal(h) if a == 9 else u.EnableWindow(h, True) if a == 10 else (add(h, 'Button', 'Found late', 0x10000, 220, 330), add(h, 'Static', 'A late text', 0, 220, 360))
    elif m in (0x6, 0x7, 0x8, 0x1C, 0x86): note({0x6: 'WM_ACTIVATE', 0x7: 'WM_SETFOCUS', 0x8: 'WM_KILLFOCUS', 0x1C: 'WM_ACTIVATEAPP', 0x86: 'WM_NCACTIVATE'}[m], a & 0xffff)
    elif m == 0x10 and KIND == 'small' and h == TOP[0]:  # WM_CLOSE
        note('told to close'); way = text(h)
        if way == 'Asks later': u.ShowWindow(h, 0); return modal(h, 20) or 0
        if way == 'Asks': modal(h, 60); return u.DestroyWindow(h) if ['Confirm', 1] in SAID else 0
        if way == 'Inside': add(h, 'Static', 'Save the changes?', 0, 500, 300); add(h, 'Button', 'Throw away', 0x10000, 500, 330); return 0
        if way in ('Hides', 'Shrinks', 'Stays'): return u.ShowWindow(h, {'Hides': 0, 'Shrinks': 7, 'Stays': 4}[way])
    elif m == 2 and not u.GetWindow(h, 4) and h != ids.get('Fragile'): u.PostQuitMessage(0) if KIND != 'both' else None
    return u.DefWindowProcW(h, m, a, b)


class CLASS(ctypes.Structure): _fields_ = [('style', w.UINT), ('proc', proc), ('a', ctypes.c_int), ('b', ctypes.c_int)] + [(n, ctypes.c_void_p) for n in ('instance', 'icon', 'cursor', 'brush')] + [('menu', w.LPCWSTR), ('name', w.LPCWSTR)]
class TITLE(ctypes.Structure): _fields_ = [('cb', w.DWORD), ('style', w.DWORD), ('proc', ctypes.c_void_p), ('a', ctypes.c_int), ('b', ctypes.c_int)] + [(n, ctypes.c_void_p) for n in ('instance', 'icon', 'cursor', 'brush')] + [('menu', w.LPCWSTR), ('name', w.LPCWSTR), ('small', ctypes.c_void_p)]
kind = CLASS(proc=proc(on), name='AppTest', brush=16); u.RegisterClassW(ctypes.byref(kind))


def top(title, x=80, y=80, wide=1000, high=760, owner=None, menu=None, style=0x02CF0000):
    return u.CreateWindowExW(0, 'AppTest', title, style, x, y, wide, high, owner, menu, None, None)


def question(h):
    q = top('A question', 300, 300, 400, 200, h); add(q, 'Static', 'Keep the changes?', 0, 10, 10); add(q, 'Button', 'Confirm', 0x10000, 10, 60)
    for i in 0, 1: add(q, 'Button', 'Later', 0x10000, 10 + 190 * i, 100, key=f'Later{i}')
    u.ShowWindow(q, 4)


def modal(h, seconds=6):
    """A box as MessageBox makes it: the click that opens it ends only when the box has closed."""
    q = top('' if text(h) == 'Bare' else 'The box', 300, 300, 400, 200, h, style=0x02C80000); add(q, 'Button', 'Confirm', 0x10000, 10, 60); u.ShowWindow(q, 5); u.EnableWindow(h, False); m, end = w.MSG(), time.time() + (60 if text(h) in ('Bare', 'Slow') else seconds)
    if text(h) == 'Beside': u.ShowWindow(top('', 720, 300, 200, 100, h, style=0x80800000), 4)
    while u.IsWindow(q) and time.time() < end:
        if u.PeekMessageW(ctypes.byref(m), None, 0, 0, 1): u.DispatchMessageW(ctypes.byref(m))
        else: time.sleep(.01)
    u.EnableWindow(h, True); u.DestroyWindow(q)


def drags(h):
    """A window that makes itself new when the mouse moves over it with the button down."""
    add(h, 'AppTest', '', 0x800000, 480, 200, 180, 80, key='Fragile')


def small(title, name, *place):
    if name != 'AppTest': other = CLASS(proc=kind.proc, name=name, brush=16); u.RegisterClassW(ctypes.byref(other))
    menu = u.CreateMenu(); u.AppendMenuW(menu, 0, 903, 'About'); h = u.CreateWindowExW(0, name, title, 0x02CF0000, *map(int, place), None, menu if name == 'AppTest' else None, None, None)
    if title == 'pyt': return h
    if title == 'Slow':  # a question 0.7 s after the window has gone out of use, 3 s without a question, and a button 2 s after a text
        for i, name in enumerate(('Slow question', 'Work alone')): add(h, 'Button', name, 0x10000, 10, 200 + 30 * i)
        add(h, 'Static', 'Code', 0, 220, 300, 60, key='Code label'); add(h, 'Edit', '', 0x810000, 290, 300, key='Code')
    if title == 'Pages':  # two pages with the same controls at the same places, and a button for each that shows it instead of the other
        for i, name in enumerate(('Footer', 'Header')):
            add(h, 'Button', name, 0x10000, 500 + 190 * i, 10); page = add(h, 'AppTest', '', 0, 500, 50, 380, 200, key=name + ' page')
            for n, part in enumerate(('Font:', 'Color:')): add(page, 'Static', part, 0, 0, 30 * n, 90, key=f'{name} {part}'); add(page, 'Button', 'Choose', 0x10000, 100, 30 * n, key=f'{name} {n + 1}')
            fill(add(page, 'ListBox', '', 0x810001, 0, 70, 180, 70, key=name + ' list'), 0x180, 'Plain', 'Bold', 'Plain')
        u.ShowWindow(w.HWND(ids['Footer page']), 0)
    if title == 'Drags':
        field = u.CreateWindowExW(0, 'Edit', 'words that are chosen', 0x50800104, 220, 300, 220, 80, h, None, None, None); u.SendMessageW(field, 0xB1, 0, -1); add(h, 'Button', 'Late', 0x10000, 10, 300)  # the field has no name and no id
        page = CLASS(proc=kind.proc, name='Chrome_WidgetWin_1', brush=6); u.RegisterClassW(ctypes.byref(page)); add(h, page.name, '', 0x800000, 480, 300, 180, 80); ids['Drags'] = h; drags(h)
    add(h, 'Button', 'Close the window', 0x10000, 10, 10); add(h, 'Button', 'Box', 0x10000, 10, 40); add(h, 'Button', 'To the front', 0x10000, 10, 160); fill(add(h, 'ListBox', '', 0x810001, 10, 80, 180, 70, key='List'), 0x180, 'Speakers', 'Headset', 'Speakers')
    ctypes.windll.comctl32.InitCommonControlsEx(ctypes.byref((w.DWORD * 2)(8, 0xffff))); add(h, 'SysLink', 'See <a href="x">the terms</a> here', 0x10000, 220, 10); add(h, 'SysMonthCal32', 'Calendar', 0x10000, 220, 40, 250, 200)
    return h


def drawn():
    h = top('Drawn test'); DRAWN[h] = {'View': (40, 40), 'Render#1': (40, 100), 'Render#2': (40, 160), 'Save all files': (40, 220), 'Save': (40, 280), 'Open menu': (40, 340), 'Old failure': (40, 400), 'Loading now': (40, 460), 'FILE TOOLS HELP': (40, 520), 'Tools': (40, 580)}; by_id[0] = 'Files'
    field = u.CreateWindowExW(0, 'Edit', 'hunter', 0x50000000, 400, 40, 200, 40, h, None, None, None); FIELD[0] = field; u.SetWindowLongW(w.HWND(field), -16, 0x50000020); return h  # a password that can be read


def guide():
    """The letters of the dialog are as small as in most programs. The main window is out of use."""
    h = top('Guide test'); q = top('Getting started', 300, 300, 560, 442, h, style=0x90000000)
    for i, name in enumerate('Home Project Share Effects Record Play Stop Loop Undo Redo'.split()): add(h, 'Button', name, 0x10000, 10 + 95 * i, 10, 90)
    DRAWN[q] = {'Select a theme': (238, 68), 'Light': (206, 185), 'Dark': (318, 185), 'Follow system theme': (238, 234), 'Enable high-contrast': (238, 270), 'Next': (470, 410)}
    SMALL[q] = 12, (416, 404, 547, 432); u.ShowWindow(h, 4); u.EnableWindow(h, False); u.ShowWindow(q, 4); return h


def classic(title, app=None):
    menu, file = u.CreateMenu(), u.CreatePopupMenu(); u.AppendMenuW(file, 0, 901, 'New entry'); u.AppendMenuW(file, 0, 902, 'Save copy'); u.AppendMenuW(menu, 0x10, file, 'File'); u.AppendMenuW(menu, 0, 903, 'About')
    if title == 'Shell test': u.AppendMenuW(file, 0, 904, terminal() + '\tCtrl+T'); more = u.CreatePopupMenu(); u.AppendMenuW(more, 0, 905, 'Zoom'); u.AppendMenuW(menu, 0x10, more, 'More')
    h = top(title, menu=menu); tab = 0x10000; APPS.extend([app] if app else [])
    if title == 'Shell test': files = CLASS(proc=kind.proc, name='SHELLDLL_DefView'); u.RegisterClassW(ctypes.byref(files)); add(h, 'SHELLDLL_DefView', '', 0, 900, 700, 20, 20)  # as in a dialog for files
    for i, name in enumerate(('Apply', 'Remove', 'Remove', 'Hang', 'Close the window', 'Ask', 'Late')): add(h, 'Button', name, tab, 10, 10 + 30 * i, key=name + str(i) if name == 'Remove' else None)
    add(h, 'Button', 'Locked', tab | 0x8000000, 10, 220)
    add(h, 'Button', 'Enable cap', tab | 3, 10, 250); add(h, 'Button', 'Quiet', tab | 0x20009, 10, 280); add(h, 'Button', 'Loud', 9, 10, 310)
    add(h, 'Button', 'Closes it', tab | 3, 10, 340); add(h, 'Button', 'Proxy', tab | 0x20003, 10, 370, key='Proxy box'); add(h, 'Static', 'Proxy', 0, 210, 370, 90, key='Proxy label'); add(h, 'Edit', '', tab | 0x800000, 310, 370, key='Proxy')
    for i, (name, style) in enumerate((('User name', 0x80), ('Secret', 0xA0), ('Read only', 0x880))): add(h, 'Static', name, 0, 210, 10 + 30 * i, 90, key=name + ' label'); add(h, 'Edit', '', tab | 0x800000 | style, 310, 10 + 30 * i, key=name)
    add(h, 'Static', 'Notes', 0, 210, 100, 90, key='Notes label'); add(h, 'Edit', 'old', tab | 0x801044, 310, 100, 300, 80, key='Notes')
    add(h, 'Static', 'Quality', 0, 210, 190, 90, key='Quality label'); fill(add(h, 'ComboBox', '', tab | 0x200003, 310, 190, 180, 200, key='Quality'), 0x143, 'Low', 'Medium', 'High')
    add(h, 'Static', 'Size', 0, 210, 220, 90, key='Size label'); fill(add(h, 'ComboBox', '', tab | 0x200002, 310, 220, 180, 200, key='Size'), 0x143, 'Small', 'Large')
    add(h, 'Static', 'Color', 0, 210, 250, 90, key='Color label'); fill(add(h, 'ListBox', '', tab | 0x800001, 310, 250, 180, 70, key='Color'), 0x180, 'Red', 'Green', 'Blue')
    add(h, 'Static', 'Limit', 0, 210, 330, 90, key='Limit label'); s = add(h, 'msctls_trackbar32', 'Limit', tab, 310, 330, 200, 30); u.SendMessageW(s, 0x406, 1, 240 << 16 | 30); u.SendMessageW(s, 0x405, 1, 60)
    pages = add(h, 'SysTabControl32', '', tab, 640, 10, 300, 80, key='Pages')
    for i, name in enumerate(('Basic', 'Expert')): item = Item(1, 0, 0, name, 0, 0, 0); u.SendMessageW(pages, 0x133E, i, ctypes.addressof(item))
    files = add(h, 'SysListView32', '', tab | 0x800003, 640, 110, 300, 120, key='Files')  # LVS_LIST
    note('Files window', files)
    for i, name in enumerate(('first.txt', 'second.txt', 'third.txt')): row = Row(1, i, 0, 0, 0, name); u.SendMessageW(files, 0x104D, 0, ctypes.addressof(row))
    bar = add(h, 'ToolbarWindow32', '', 0x110C, 640, 380, 300, 40, key='Bar'); u.SendMessageW(bar, 0x41E, ctypes.sizeof(Key), 0)
    for i, name in enumerate(('Print', 'Send')): key = Key(-2, 951 + i, 4, 0x10, text=name); u.SendMessageW(bar, 0x444, 1, ctypes.addressof(key))
    tree, over = add(h, 'SysTreeView32', '', tab | 0x800007, 640, 240, 300, 120, key='Tree'), None
    for name in 'Folder', 'Inside': leaf = Leaf(over, None, 1, text=name); over = u.SendMessageW(tree, 0x1132, 0, ctypes.addressof(leaf))
    add(h, 'Static', 'City', 0, 640, 430, 90, key='City label'); fill(add(h, 'ComboBox', '', tab | 0x200002, 740, 430, 180, 200, key='City'), 0x143, 'Berlin', 'Paris')
    return h


ctypes.windll.comctl32.InitCommonControls()
if KIND == 'many':
    h = top('Many controls')
    for i in range(2000): add(h, 'Button', f'Entry {i}', 0x10000 if i % 4 else 0x10003, 5 + i % 20 * 48, 5 + i // 20 * 7, 46, 7)
else:
    h = small(*sys.argv[4:]) if KIND == 'small' else drawn() if KIND == 'drawn' else guide() if KIND == 'guide' else classic(*sys.argv[4:] or ['Classic test'])
    if sys.argv[5:6] == ['Progman']: u.ShowWindow(small('Folder', 'AppTest', 300, 300, 600, 400), 4)  # File Explorer has the desktop and the folders in one program
TOP[0] = h; u.ShowWindow(h, 4)
if KIND == 'both':
    mine = top('Desk of the user', 500, 300, 500, 300); field = u.CreateWindowExW(0, 'Edit', '', 0x50A00044, 10, 10, 460, 200, mine, 99, None, None); u.SendMessageW(field, 0xC5, 0, 0)  # 99: its messages are not told
    u.ShowWindow(mine, 5); u.SetActiveWindow(mine); u.SetFocus(field); FIELD[0] = field; note('field', field); note('window', mine)
threading.Timer(SECONDS, lambda: os._exit(0)).start()
note('ready', h); note('thread', k.GetCurrentThreadId())
m = w.MSG()
while u.GetMessageW(ctypes.byref(m), None, 0, 0) > 0:
    if m.message == 0x100 and loop(m.hWnd, m.wParam): continue
    u.TranslateMessage(ctypes.byref(m)); u.DispatchMessageW(ctypes.byref(m))
note('ended'); log.flush(); os._exit(0)
