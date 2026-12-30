"""Checks that the live view follows, survives and leaves a window that moves, is minimized and closes, and what it does with
messages that are not right. It needs no engine and no Chrome."""
from view_common import *
good = bad = 0


def check(name, ok, more=''):
    global good, bad
    good, bad = good + bool(ok), bad + (not ok)
    print('PASS' if ok else 'FAIL', name, more)


def within(seconds, test):
    end = time.perf_counter() + seconds
    while not test() and time.perf_counter() < end:
        time.sleep(.002)
    return test()


R.Guard().start()
page, other = window('page', 100, 100, 1100, 700), window('other', 800, 20, 200, 60)
p = start()
tell = lambda **m: send(p, job='a', steps=True, **m)
FRAME = ['Right', 'Left', 'Bottom', 'Top']
try:
    for line in b'no json', b'[1]', b'5', b'{}', b'{"op":"step"}', b'{"op":"rect","job":"a","n":9}', b'{"op":"what","job":"a"}', b'\xff\xfe':
        p.stdin.write(line + b'\n')
    p.stdin.flush()
    began = time.perf_counter()
    tell(op='job', window=page), tell(op='step', n=1, kind='type', verb='Type in', text='Title \U0001f600 title'), tell(op='rect', n=1, rect=[300, 200, 700, 240])
    for wrong in ([1, 2], 'x', [None] * 4, [1e30, 0, 0, 0]):
        tell(op='rect', n=1, rect=wrong)
    check('it shows after wrong messages', within(3, lambda: len(layers_there()) >= 7), f'{(time.perf_counter() - began) * 1000:.0f} ms {list(layers_there())}')
    time.sleep(.6)
    check('order from the top', list(layers_there()) == ['Cursor', 'Hand', 'Card', 'Box', *FRAME], list(layers_there()))
    names = [cls(h) for h in order()]
    check('directly above the window, under the other', names.index('Static') < names.index('OffhandyView_Cursor') and order().index(other) < order().index(layers_there()['Cursor']), names)
    check('no focus and no mouse', all(u.GetWindowLongW(h, -20) & 0x080800A0 == 0x080800A0 for h in layers_there().values()))
    front = u.GetForegroundWindow()
    old = rect(layers_there()['Top'])
    u.SetWindowPos(page, 0, 50, 160, 0, 0, 0x15)
    began = time.perf_counter()
    moved = within(1, lambda: rect(layers_there()['Top'])[:2] == (old[0] - 50, old[1] + 60))
    check('it follows the window', moved, f'after {(time.perf_counter() - began) * 1000:.0f} ms')
    time.sleep(.3)
    r = rect(layers_there()['Cursor'])
    check('the cursor follows', r[:2] == (250 + 26 - 5, 260 + 25 - 5), r)
    u.SetWindowPos(page, 0, 0, 0, 900, 600, 0x16)
    time.sleep(.4)
    check('a new size', 0 <= 50 + 900 + 5 - rect(layers_there()['Right'])[2] < 10,  # Windows adds an edge that nobody sees
          rect(layers_there()['Right']))
    tell(op='end', n=1, ok=True)
    time.sleep(.8)
    check('the box goes with its step', 'Box' not in layers_there(), list(layers_there()))
    over = window('over', 0, 100, 1100, 300)
    tell(op='step', n=2, kind='click', verb='Click', text='Covered')
    topmost = lambda: u.GetWindowLongW(layers_there()['Card'], -20) & 8
    check('covered: the card is in the corner, above all', within(1, lambda: in_corner(layers_there()['Card']) and topmost()), rect(layers_there()['Card']))
    u.SetWindowPos(over, 0, 0, 450, 0, 0, 0x15)  # off the title bar, and still above the page
    time.sleep(.5)
    o, card = order(), layers_there()['Card']
    check('in sight again: the card is in the title bar, under the windows of the user', not in_corner(card) and not topmost() and o.index(over) < o.index(card) < o.index(page), [cls(h) for h in o])
    u.DestroyWindow(over), tell(op='end', n=2, ok=True)
    time.sleep(.2)
    u.ShowWindow(page, 7)  # minimized, without activation
    time.sleep(.6)
    check('minimized: only the card and the hand on it', list(layers_there()) == ['Hand', 'Card'], list(layers_there()))
    u.ShowWindow(page, 4)
    time.sleep(.4)
    check('back again', set(FRAME) <= set(layers_there()), list(layers_there()))
    height = lambda: (lambda r: r[3] - r[1])(rect(layers_there()['Card']))
    tell(op='step', n=3, kind='click', verb='Click', text='Middle'), tell(op='rect', n=3, rect=[100, 500, 200, 530])
    check('the card opens to the steps before', within(2, lambda: height() > 70), height())
    tell(op='rect', n=3, rect=[600, 165, 660, 185])
    check('it stays one line while it would hide the control', within(2, lambda: height() < 60), height())
    tell(op='end', n=3, ok=True)
    u.DestroyWindow(page)
    tell(op='step', n=4, kind='click', verb='Click', text='Gone'), tell(op='rect', n=4, rect=[100, 300, 200, 330])
    time.sleep(.5)
    check('closed: only the card and the hand on it, in the corner', list(layers_there()) == ['Hand', 'Card'] and in_corner(layers_there()['Card']), [(n, rect(h)) for n, h in layers_there().items()])
    # a run that has no window yet
    late = window('late', 100, 100, 900, 600)
    tell(op='rest', state='done'), send(p, op='step', job='session', steps=True, n=5, kind='open', verb='Open', text='example.com')
    time.sleep(.5)
    send(p, op='move', job='session', steps=True, to=late), send(p, op='job', job=late, steps=True, window=late)
    time.sleep(.5)
    check('the steps go to the window that opened', set(FRAME) <= set(layers_there()), list(layers_there()))
    over = window('over', 0, 60, 1100, 300)
    check('covered without a cursor: the card is in the corner, above all', within(1, lambda: in_corner(layers_there()['Card']) and topmost()), rect(layers_there()['Card']))
    u.DestroyWindow(over)
    time.sleep(.5)
    check('nothing covers it: the card is not above the windows that come', not in_corner(layers_there()['Card']) and not topmost(), [cls(h) for h in order()])
    send(p, op='step', job=late, n=6, kind='click', verb='Click', text='Bare'), time.sleep(.5)
    r, bare = rect(late), layers_there()
    check('without the setting steps: the hand stands on the window, and there is no card', 'Card' not in bare and abs(rect(bare['Hand'])[3] - r[1]) < 5 and r[0] < rect(bare['Hand'])[0] < r[2], [(n, rect(h)) for n, h in bare.items()])
    over = window('over', 0, 60, 1100, 300); time.sleep(.6)
    bare = layers_there(); r = rect(bare['Hand']) if 'Hand' in bare else None
    check('covered: only the hand is in the corner, on the taskbar', 'Card' not in bare and r and in_corner(bare['Hand']), r)
    u.DestroyWindow(over); time.sleep(.5)
    # a menu of the app, which has no title bar and is larger than the window at the bottom
    hands = lambda: [rect(h) for h in order() if cls(h) == 'OffhandyView_Hand']
    menu = u.CreateWindowExW(0x08000080, 'Static', '', 0x90800000, 300, 200, 300, 700, late, None, None, None); u.SetWindowPos(menu, 0, 0, 0, 0, 0, 0x13)
    send(p, op='job', job=menu, window=menu), send(p, op='step', job=menu, n=7, kind='click', verb='Click', text='In the menu'), send(p, op='rect', job=menu, n=7, rect=[320, 820, 580, 850])
    there = lambda: (lambda r: r and 320 < r[0] + 5 < 580 and 820 < r[1] + 5 < 850)('Cursor' in layers_there() and rect(layers_there()['Cursor'])); arrived, few, r = within(2, there), hands(), rect(late)
    check('a menu: the one hand stays on the window, and its cursor goes into the menu', arrived and len(few) == 1 and abs(few[0][3] - r[1]) < 5, (few, r))
    o = order(); check('the cursor is above the menu', o.index(layers_there()['Cursor']) < o.index(menu), [cls(h) for h in o])
    u.DestroyWindow(menu), send(p, op='end', job=menu, n=7, ok=True), send(p, op='rest', job=menu, state='done')
    check('the menu has closed: the job ends all the same', within(4, lambda: not layers_there()), list(layers_there()))
    u.DestroyWindow(late)
    check('the front is as before', u.GetForegroundWindow() == front)
    check('it still runs', p.poll() is None)
    p.stdin.write(b'{"op":"quit"}\n'), p.stdin.flush()
    check('quit ends it', within(2, lambda: p.poll() is not None), p.poll())
    p = start()
    p.stdin.close()
    check('a closed stdin ends it', within(2, lambda: p.poll() is not None), p.poll())
finally:
    p.poll() is None and p.kill()
    print(f'{good} passed, {bad} failed')
sys.exit(bad > 0)
