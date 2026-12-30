"""The pictures of the README, as if cut in lino like the logo: ink and cream, flat, with slightly uneven edges.
report.py calls this. The letters are outlines of the font Schibsted Grotesk (letters.json, its licence is in letters.OFL.txt), so a picture looks the same on every computer."""
import json, math, pathlib, random
from html import escape

HERE = pathlib.Path(__file__).parent
INK, CREAM, GREY = '#1e1c20', '#f2edd5', '#8a867b'
LETTERS = json.loads((HERE / 'letters.json').read_text('utf-8'))
FACES = {True: '800', False: '500'}
WIDTH, EDGE = 880, 44  # as wide as a README on GitHub, and what stays free beside the content. On a phone all is 2.4 times smaller, so no letter is below 26


def number(value): return f'{value:.1f}'.rstrip('0').rstrip('.')
def outline(points): return 'M' + ' '.join(f'{number(x)} {number(y)}' for x, y in points) + 'z'


def logo():
    """The logo with its colours changed over, for a ground of ink."""
    drawn = (HERE.parent / 'assets' / 'logo.svg').read_text('utf-8')
    return drawn[drawn.index('>') + 1:drawn.rindex('</svg>')].replace(INK, '#swap').replace(CREAM, INK).replace('#swap', CREAM)


class Picture:
    """A card of ink with an edge of cream, which is clear on a light page and on a dark one."""
    def __init__(self, height, seed):
        self.height, self.random, self.shapes, self.letters = height, random.Random(seed), [], {}
        self.outside, self.inside = (self.box(gap, gap, WIDTH - gap, height - gap, 1.6) for gap in (1, 8))

    def box(self, left, top, right, bottom, wobble=1.1):
        """The outline of a rectangle, cut by hand: straight pieces that miss the line by a little."""
        corners, points = [(left, top), (right, top), (right, bottom), (left, bottom)], []
        miss = lambda: self.random.uniform(-wobble, wobble)
        for (ax, ay), (bx, by) in zip(corners, corners[1:] + corners[:1]):
            long, at = abs(bx - ax) + abs(by - ay), 0; points.append((ax + miss(), ay + miss()))
            while (at := at + self.random.uniform(.35, 1) * min(70, max(24, long / 2.2))) < long - 14:
                off = miss(); points.append((ax + (bx - ax) * at / long + off * (ax == bx), ay + (by - ay) * at / long + off * (ay == by)))
        return points

    def shape(self, points, fill): self.shapes.append(f'<path fill="{fill}" d="{outline(points)}"/>')
    def block(self, left, top, right, bottom, fill=CREAM, wobble=1.1): self.shape(self.box(left, top, right, bottom, wobble), fill)
    def frame(self, left, top, right, bottom, line=3): self.block(left, top, right, bottom); self.block(left + line, top + line, right - line, bottom - line, INK, .7)

    def cut(self, ax, ay, bx, by, wide, ends=(.3, .3)):
        """One stroke of the knife, thinner at its ends."""
        long = math.hypot(bx - ax, by - ay); nx, ny, one, other = (ay - by) / long, (bx - ax) / long, [], []
        for t in (i / 6 for i in range(7)):
            half = wide / 2 * min(1, ends[0] + t * 3, ends[1] + (1 - t) * 3) * self.random.uniform(.88, 1.1); x, y = ax + (bx - ax) * t, ay + (by - ay) * t
            one.append((x + nx * half, y + ny * half)); other.append((x - nx * half, y - ny * half))
        self.shape(one + other[::-1], CREAM)

    def strokes(self, left, top, right, bottom):
        """A bar in a lighter tone, as a cutter makes one: strokes beside each other."""
        if right <= left: return  # the value is 0
        lean = (bottom - top) * .45; n = max(1, round((right - left - lean) / 11))
        for i in range(n + 1):
            x = left + (right - left - lean) * i / n; self.cut(x, bottom + self.random.uniform(-1, 1), x + lean, top + self.random.uniform(-1, 1), 4.2 * self.random.uniform(.85, 1.15), (.45, .3))

    def dot(self, x, y, size, fill=CREAM):
        turn = self.random.random(); far = lambda: size * self.random.uniform(.94, 1.06)
        self.shape([(x + far() * math.cos(turn + i * math.tau / 13), y + far() * math.sin(turn + i * math.tau / 13)) for i in range(13)], fill)

    def text(self, words, x, y, size, bold=True, fill=CREAM, end=False, tight=0):
        """Writes from x on, or up to it, and says where the words end."""
        font = LETTERS[FACES[bold]]; at, uses = 0, []
        for letter, after in zip(words, words[1:] + ' '):
            wide, drawn = font['glyphs'][letter]
            if drawn: uses.append((self.letters.setdefault((bold, letter), f'l{len(self.letters)}'), at))
            at += wide - tight + font['kern'].get(letter + after, 0)
        scale = size / 1000; x -= at * scale * end
        self.shapes.append(f'<g fill="{fill}" transform="translate({number(x)} {number(y)}) scale({scale:g})">' + ''.join(f'<use href="#{name}" x="{place}"/>' for name, place in uses) + '</g>')
        return x + at * scale

    def logo(self, x, y, high):
        """The hand of the logo with its cursor. This is its left end, and where its wrist ends."""
        self.shapes.append(f'<svg x="{number(x)}" y="{number(y - high)}" width="{number(high * 416 / 540)}" height="{number(high)}" viewBox="46 -12 416 540" stroke-width="0" stroke-linejoin="round" stroke-linecap="round">{logo()}</svg>')

    def svg(self, label):
        letters = ''.join(f'<path id="{name}" d="{LETTERS[FACES[bold]]["glyphs"][letter][1]}"/>' for (bold, letter), name in self.letters.items())
        return '\n'.join([f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {WIDTH} {self.height}" role="img" aria-label="{escape(label)}">', f'<defs>{letters}<clipPath id="card"><path d="{outline(self.inside)}"/></clipPath></defs>',
                          f'<path fill="{CREAM}" d="{outline(self.outside)}"/><path fill="{INK}" d="{outline(self.inside)}"/>', '<g clip-path="url(#card)">', *self.shapes, '</g>', '</svg>', ''])


def chart(title, rows, again=None):
    """One message. Each row is a tool: its name, how much of the most, the words for that, and the number of jobs. Up to ten jobs are dots, everything else is a bar. The first row is ours.
    again: how much our bar needs when the job comes a second time, and the words for that. They stand above the bar."""
    top, step, start = 116 + 50 * bool(again), 62, 380; picture = Picture(top + step * len(rows) + 24, 4); picture.text(title, EDGE, 74, 42, tight=6)
    for row, (name, share, words, jobs) in enumerate(rows):
        y = top + step * row; ours = row == 0; picture.text(name, EDGE, y + 32, 30, ours)
        if jobs <= 10:
            end = start + 35 * jobs
            for job in range(jobs):
                picture.dot(start + 15 + job * 35, y + 21, 14)
                if job >= round(share * jobs): picture.dot(start + 15 + job * 35, y + 21, 11, INK)
        else:
            end = start + (WIDTH - EDGE - 100 - start) * share; (picture.block if ours else picture.strokes)(start, y + 4, end, y + 39)
            if ours and again:
                less = start + (WIDTH - EDGE - 100 - start) * again[0]; picture.block(less, y + 4, end, y + 39, GREY); picture.block(less - 3, y - 27, less, y + 4, wobble=.4); picture.block(less - 3, y - 27, less + 26, y - 24, wobble=.4)
                picture.text(again[2], picture.text(again[1], less + 38, y - 16, 30) + 12, y - 16, 27, False)
        picture.text(words, end + 14, y + 32, 30, ours)
    return picture


def hero(about, numbers):
    """What it saves: a large line for each number, so that it reads well on a phone too, and above them what they are about."""
    picture = Picture(130 + 104 * len(numbers), 9); picture.text(about, EDGE, 80, 38, False)
    words = EDGE + max(Picture(9, 1).text(value, 0, 0, 92) for value, _ in numbers) + 26
    for i, (value, name) in enumerate(numbers): picture.text(value, EDGE, 186 + 104 * i, 92); picture.text(name, words, 186 + 104 * i, 80, False)
    return picture


def chat(ask, line, steps):
    """Claude Code: what the user asked, and above the prompt the bar of Offhandy, open to its steps."""
    bar = 186 + 46 * len(steps); picture = Picture(bar + 130, 6); wide = Picture(9, 1).text(ask, 0, 0, 30, False)
    picture.block(WIDTH - EDGE - wide - 56, 44, WIDTH - EDGE, 104); picture.text(ask, WIDTH - EDGE - 28, 84, 30, False, INK, True); picture.logo(EDGE + 14, bar + 16, 84)
    end = picture.text('Offhandy', EDGE + 112, bar - 2, 32); picture.text(line, end + 18, bar - 2, 30, False); picture.frame(EDGE, bar + 28, WIDTH - EDGE, bar + 98); picture.block(EDGE + 26, bar + 46, EDGE + 30, bar + 80, wobble=.4)
    for i, step in enumerate(steps):
        y = 160 + 46 * i; picture.cut(EDGE + 112, y - 10, EDGE + 119, y - 1, 4); picture.cut(EDGE + 118, y - 1, EDGE + 132, y - 21, 4); picture.text(step, EDGE + 148, y, 30, False)
    return picture


def ladder(title, rungs):
    """Steps in their order: the question, and what happens."""
    picture = Picture(144 + 66 * len(rungs), 3); picture.text(title, EDGE, 78, 42, tight=6)
    for i, (question, answer) in enumerate(rungs):
        y = 122 + 66 * i; picture.cut(EDGE - 4, y, WIDTH - EDGE + 4, y + picture.random.uniform(-2, 2), 3.4)
        picture.text(str(i + 1), EDGE + 4, y + 45, 32); picture.text(question, EDGE + 58, y + 45, 32); picture.text(answer, WIDTH - EDGE, y + 45, 32, False, end=True)
    return picture


def pairs(title, jobs, names):
    """For each job two bars: before, in strokes, and after."""
    picture = Picture(116 + 158 * len(jobs) + 6, 7); picture.text(title, EDGE, 78, 42, tight=6); most = max(value for _, *values in jobs for value in values)
    for i, (job, *values) in enumerate(jobs):
        y = 116 + 158 * i; picture.text(job, EDGE, y + 30, 32)
        for j, (value, name) in enumerate(zip(values, names)):
            top = y + 48 + 48 * j; end = 300 + 410 * value / most; picture.text(name, EDGE, top + 29, 30, j == 1); (picture.block if j else picture.strokes)(300, top, end, top + 36); picture.text(f'{value:g} calls', end + 14, top + 29, 30, j == 1)
    return picture
