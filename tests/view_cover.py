"""A window of the user covers the page before and during a run: every step works, and the page stays where it is."""
from view_engine import *


def heard():
    """What the page has understood last."""
    return {e['k']: e['v'] for e in sorted((e for e in list(R.LOG) if e['c'] == 'view'), key=lambda e: e['n'])}


def test():
    ui('--open', URL, '--click', 'Strict button'); o, page, h = state(); p = rect(page)
    def look(name, out, c, **want):
        time.sleep(.2); o, now, _ = state(); told = {k: heard().get(k) for k in want}
        check(name, 'FAILED' not in out and 'steps in' in out and told == want, (out[-160:], told)); check('   the page stays under the window of the user', now == page and rect(page) == p and o.index(c) < o.index(page), rect(page))
    c = cover(p); time.sleep(.4)
    for n in range(3): look('covered before', ui('page', '--click', 'Bottom button', '--tap', 'Nickname', '--type', 'Post text', f'The new release {n}'), c, bottom='clicked', editor=f'The new release {n}')
    u.DestroyWindow(c); time.sleep(.3)
    for n, d in enumerate((.1, .25, .4, .6)):
        job = ui('page', '--click', 'Bottom button', '--tap', 'Nickname', '--type', 'Post text', f'The new release {d}', '--click', 'Follow', '--type', 'Nickname', f'x{d}', wait=False); time.sleep(d); c = cover(p)
        look(f'covered after {d} s', job.communicate()[0], c, editor=f'The new release {d}', nickname=f'x{d}', follow=n + 1); u.DestroyWindow(c); time.sleep(.3)


run(test)
