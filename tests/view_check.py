"""Checks the live view during real runs: where the cursor points, what lies on what, when it goes away."""
from view_engine import *
FRAME = {'Top', 'Bottom', 'Left', 'Right'}


def layers(name, o, page, h):
    check(f'{name}: all layers there', FRAME | {'Card', 'Cursor'} <= set(h), sorted(h))
    above = o[:o.index(page)]; check(f'{name}: layers lie directly above the window', h and all(cls(x).startswith('OffhandyView_') for x in above[-len(h):]), [cls(x) for x in above])
    check(f'{name}: no layer is always on top', not any(u.GetWindowLongW(x, -20) & 8 for x in h.values()))


def off():
    ui('config', 'view', 'off'); out = ui('--open', URL, '--click', 'Strict button'); time.sleep(.6); h = state()[2]; views = [line for _, file, line in R.programs(0x1000) if file.startswith(R.WORK.lower()) and '--view' in line]
    check('view = off shows nothing, and no program of the view runs', 'Strict' in out and not h and not views, (out, sorted(h), views)); ui('page', '--done'); ui('config', 'view', 'default')
    ui('config', 'steps', 'default'); ui('--open', URL, '--click', 'Strict button'); time.sleep(.6); h = state()[2]; check('without the setting steps there is a hand and a cursor, and no card', FRAME | {'Hand', 'Cursor'} <= set(h) and 'Card' not in h, sorted(h)); ui('page', '--done'); time.sleep(3.5); ui('config', 'steps', 'on')


def website():
    print(ui('--open', URL, '--click', 'Strict button')); time.sleep(.6)
    o, page, h = state(); p = rect(page); print('page', p, 'layers', {k: rect(v) for k, v in h.items()})
    check('cursor on a control in sight', *points_at('Strict button')); layers('page', o, page, h)
    ui('page', '--click', 'Bottom button'); time.sleep(.7); check('cursor on a control that was far down the page', *points_at('Bottom button'))
    ui('page', '--type', 'Nickname', 'Grace'); time.sleep(.7); check('cursor in a field', *points_at('Nickname'))
    # the user puts a window over it
    c = cover(p); time.sleep(.5); o, page, h = state(); check('a window of the user covers frame and cursor', FRAME <= set(h) and all(o.index(c) < o.index(x) for k, x in h.items() if k not in ('Card', 'Hand')), [cls(x) for x in o][:12])
    job = ui('page', '--wait', 'Never shown', '9', wait=False); time.sleep(2)
    o, page, h = state(); card = h.get('Card'); check('one line in the corner while the window is covered', card and in_corner(card) and rect(card)[3] - rect(card)[1] < 80, card and rect(card)); print('   others', sorted(h))
    time.sleep(5); o, page, h = state(); check('a wait of more than 5 s in a covered window shows nothing', not h, sorted(h)); job.communicate(); time.sleep(.3)
    ui('page', '--type', 'Nickname', 'Ada'); o = order(); check('the next run with a step leaves the page under the window of the user', o.index(c) < o.index(page) and rect(page) == p, (rect(page), p))
    u.DestroyWindow(c); time.sleep(.5)
    job = ui('page', '--wait', 'Never shown', '9', wait=False); time.sleep(1.5); o, page, h = state(); check('a wait shows the frame at first', FRAME | {'Card'} <= set(h), sorted(h)); time.sleep(5.5)
    o, page, h = state(); check('a long wait keeps only the card', set(h) == {'Card'}, sorted(h)); c = rect(h['Card']) if 'Card' in h else None; check('and it is one line in the title bar', c and c[3] - c[1] < 80 and c[1] < p[1] + 10, (c, p)); print(job.communicate()[0][-300:])
    ui('page', '--list', 'Nickname', '--done'); time.sleep(4); o, page, h = state(); check('nothing is left after --done', not h, sorted(h))


def looks():
    """--every looks again in the background."""
    job = ui('--open', BASE + '?case=later', '--wait', 'Never shown', '1', '--every', '2', '.3', wait=False); time.sleep(10)
    h = state()[2]; check('later looks show nothing', job.poll() is None and not h, sorted(h)); job.communicate(); ui('page', '--done')


def app():
    """A window of an app: the engine shows it to the user again when they have covered it."""
    p = A.Program('classic'); was = p.rect(); ui(A.C, '--click', 'Apply'); time.sleep(.6)
    try:
        o, _, h = state(p.h); check('app: cursor on the control', *points_at('Apply', p.h)); layers('app', o, p.h, h); check('app: a window in sight stays in its place', p.rect() == was, (was, p.rect()))
        ui(A.C, '--click', 'Apply', '--done'); time.sleep(1.7); h = state(p.h)[2]; check('app: at the end the hand has the cursor again, and no box is left', 'Card' in h and not {'Cursor', 'Box', 'Ripple'} & set(h), sorted(h))
        c = cover(was); time.sleep(.3); ui(A.C, '--click', 'Apply'); time.sleep(.6); o, _, h = state(p.h)
        check('app: a window of the user covers frame and cursor', FRAME <= set(h) and all(o.index(c) < o.index(x) for k, x in h.items() if k not in ('Card', 'Hand')), [cls(x) for x in o][:12])
        ui('--done'); time.sleep(4); o, _, h = state(p.h); check('app: nothing is left after --done', not h, sorted(h))
        if u.GetSystemMetrics(80) < 2: print('SKIP app: a covered window goes where the user can watch it: this needs a second screen'); return
        out = ui(A.C, '--click', 'Apply', hidden=True); there = p.rect(); check('app: a covered window goes where the user can watch it', 'the user can watch this window' in out and there != was, (was, there))
        d = cover(there); ui(A.C, '--click', 'Apply', hidden=True); o = order(); check('app: the next run with a step shows the window again', o.index(p.h) < o.index(d) and p.rect() == there, (there, p.rect()))
        ui('--done'); o = order(); check('app: --done brings it back behind the others', p.rect() == was and o.index(c) < o.index(p.h), (was, p.rect())); u.DestroyWindow(c), u.DestroyWindow(d)
    finally: p.end()


def test(): off(), website(), looks(), app()


run(test)
