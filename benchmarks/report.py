"""Turns the lines of run.py into tables and pictures.
  python report.py RUNS.jsonl... [--speed SPEED.jsonl] [--out DIR]     writes the results in README.md of this folder, the pictures in assets, and the numbers and what each picture shows in the README of the project.
                                                                       With --out it writes DIR/results.md and the charts of these runs into DIR instead
A run that failed through our own fault does not count: it was repeated. The runs with a user who types have a table of their own, from results/typing.jsonl.
Each place where agents ran gets tables and charts of its own: the VM, and the PC for lines that do not say where (sub-agents, read by metrics.py)."""
import argparse, collections, datetime, difflib, json, math, pathlib, re, statistics, tomllib
import draw

TOOLS = {path.stem: tomllib.loads(path.read_text('utf-8')) for path in (pathlib.Path(__file__).parent / 'tools').glob('*.toml')}
BUILT_IN = {'builtin-browser': "Claude's built-in browser", 'builtin-computer': "Claude's built-in computer use"}
OURS = 'offhandy'
PROJECT = pathlib.Path(__file__).resolve().parents[1]
KINDS = {'web': 'Websites', 'desktop': 'Desktop apps'}
PLACES = {'VM': '', 'PC': ', on a PC outside of the VM'}
TAKEN = {'front window': ['front_changes'], 'mouse': ['mouse_events', 'pointer_moves'], 'keyboard': ['key_events'], 'clipboard': ['clipboard_changed']}


def seconds(value): return f'{value:.0f} s'
def dollars(value): return f'${value:.2f}' if value < 9.995 else f'${value:.0f}'
def thousands(value): return f'{value / 1000:.1f}K' if value < 9950 else f'{value / 1000:.0f}K'


def half(values):
    """Where the middle half of the runs begins, their median, and where that half ends."""
    return statistics.quantiles(values, n=4, method='inclusive') if len(values) > 1 else [*values] * 3


def spread(values, form):
    """12 s (9 to 17)"""
    if not values: return '–'
    low, middle, high = half(values)
    return f'{form(middle)} ({form(low).strip(" $s")} to {form(high).strip(" $s")})'


def middle(values, form): return form(statistics.median(values)) if values else '–'


class Result:
    """What one tool did in one kind of tasks at one place."""
    def __init__(self, tool, rows):
        self.tool, self.about = tool, TOOLS.get(tool, {})
        self.rows = [r for r in rows if 'harness' not in r and not r.get('second')]
        again = [r for r in rows if 'harness' not in r and r.get('second')]; self.again = [r['seconds'] for r in again if r['done']], [r['cost'] for r in again if r['cost']]  # the same jobs a second time
        self.name, self.version = self.about.get('name') or BUILT_IN.get(tool, tool), rows[0].get('version') or ''
        done, self.broken = [r for r in self.rows if r['done']], sum('harness' in r for r in rows)
        self.n, self.done, self.wrong = len(self.rows), len(done), sum(r['said'] == 'DONE' and not r['done'] for r in self.rows)
        self.held = [r['done'] for r in self.rows if r.get('held_out')]
        self.seconds, self.dollars = [r['seconds'] for r in done], [r['cost'] for r in self.rows if r['cost']]
        self.tokens = [r['tokens_in'] + r['tokens_cached'] + r['tokens_out'] for r in self.rows if r['tokens_in'] is not None]
        self.times = {task: statistics.median(r['seconds'] for r in done if r['task'] == task) for task in {r['task'] for r in done}}
        self.costs = {task: statistics.median(r['cost'] for r in done if r['task'] == task and r['cost']) for task in {r['task'] for r in done if r['cost']}}
        self.failed = statistics.mean(r['failed_calls'] for r in self.rows)
        self.ends = collections.Counter(r.get('ended') for r in self.rows)
        watched = [r for r in self.rows if 'front_changes' in r]; taken = lambda r, what: any(r.get(key) for key in TAKEN[what])
        self.watched, self.disturbed = len(watched), sum(any(taken(r, what) for what in TAKEN) for r in watched)
        self.taken = {what: [r for r in watched if taken(r, what)] for what in TAKEN}
        self.tasks = {r['task'] for r in watched}; self.quiet = len(self.tasks - {r['task'] for r in watched if not r['done'] or any(taken(r, what) for what in TAKEN)})

    def order(self): return -self.done / self.n, statistics.median(self.seconds) if self.seconds else math.inf

    def user(self):
        if not self.watched: return 'not measured'
        long = f' ({statistics.median(r.get("front_seconds", 0) for r in self.taken["front window"]):.1f} s)' if self.taken['front window'] else ''
        words = ', '.join(f'{what} {len(rows)}/{self.watched}' + (long if what == 'front window' else '') for what, rows in self.taken.items() if rows) or 'nothing'
        return words + ('; no window to watch' if self.about.get('window') is False else '')


def against(result, ours):
    """The time for one round of the tasks that both tools did."""
    if not ours or result is ours or not (both := result.times.keys() & ours.times.keys()): return '–'
    return f'{seconds(sum(result.times[t] for t in both))} against {seconds(sum(ours.times[t] for t in both))} ({len(both)} task{"s" * (len(both) > 1)})'


def same(results):
    """One round of the tasks that another tool and ours both did, added up: a typical job hides that ours was slow in a few."""
    ours, rows = next(r for r in results if r.tool == OURS), []
    for r in sorted(results, key=lambda r: statistics.median(r.seconds or [math.inf])):
        both = r.costs.keys() & ours.costs.keys(); total = lambda one: f'{seconds(sum(one.times[t] for t in both))}, {dollars(sum(one.costs[t] for t in both))}'
        if r is not ours: rows.append([f'{r.name}, {len(both)} jobs', total(r), total(ours)])
    return lines(['All jobs that both did', 'The other tool', ours.name], rows)


def mark(result, words): return f'**{words}**' if result.tool == OURS else words
def lines(head, rows): return ['| ' + ' | '.join(head) + ' |', '|---' * len(head) + '|', *('| ' + ' | '.join(map(str, row)) + ' |' for row in rows), '']


def table(results):
    ours = next((r for r in results if r.tool == OURS), None); held = any(r.held for r in results)
    head = ['Tool', 'Done', *(['Of these, held-out tasks'] if held else []), 'Said done, but was not', 'Time', 'Same tasks, against Offhandy', 'Cost', 'Failed calls per task', 'Taken from the user']
    return lines(head, [[f'{mark(r, r.name)} {r.version}'.strip(), mark(r, f'{r.done}/{r.n}'), *([f'{sum(r.held)}/{len(r.held)}'] if held else []), r.wrong, spread(r.seconds, seconds), against(r, ours),
                         spread(r.dollars, dollars), f'{r.failed:.1f}', r.user()] for r in results])


def each_task(results):
    held = {row['task']: row.get('held_out') for r in results for row in r.rows}; rows = []
    for name in sorted(held):
        cells = [[row for row in r.rows if row['task'] == name] for r in results]
        rows.append([name + ' (held out)' * bool(held[name]), *(f'{sum(row["done"] for row in cell)}/{len(cell)}' + (f', {seconds(r.times[name])}' if name in r.times else '') if cell else '' for r, cell in zip(results, cells))])
    return lines(['Task', *(mark(r, r.name) for r in results)], rows)


def more(results):
    number = lambda r, key: (lambda known: thousands(statistics.median(known)) if known else '–')([row[key] for row in r.rows if row[key] is not None])
    return lines(['Tool', 'Turns', 'Calls', 'New tokens', 'Tokens from the cache', 'Tokens written', 'Stopped after 5 minutes', 'Stopped after 40 turns', 'Its own server did not start', 'Repeated, because the test itself broke'],
                 [[mark(r, r.name), *(f'{statistics.median(row[key] for row in r.rows):g}' for key in ('turns', 'calls')), *(number(r, key) for key in ('tokens_in', 'tokens_cached', 'tokens_out')),
                   r.ends['time'], r.ends['turns'], r.ends['server'], r.broken] for r in results])


def used(rows):
    known = sorted((TOOLS[name] for name in {r['tool'] for r in rows} if name in TOOLS), key=lambda t: t['name'].lower())
    agents = sorted({f'{r["model"]} in Claude Code {r["claude_code"]}' for r in rows if r.get('claude_code')})
    return ['## The tools', '', *([f'The agent: {" and ".join(agents)}.', ''] if agents else []), *lines(['Tool', 'Licence', 'How it was used'], [[f'[{t["name"]}]({t["home"]}) {t["version"]}', t['licence'], t['mode']] for t in known])]


def speed(rows):
    """The lines of speed.py: one table for each kind, one column for each action."""
    out = ['## Speed without an agent', '', 'Milliseconds: the median of the calls, and in brackets the time that 95 of 100 calls stay below.', '']
    for kind, title in KINDS.items():
        actions = list(dict.fromkeys(r['action'] for r in rows if r['kind'] == kind)); cells = {(r['tool'], r['action']): r for r in rows if r['kind'] == kind}
        cell = lambda r: '–' if not r or 'median' not in r else f'{r["median"]:.0f} ({r["p95"]:.0f})' + (f', {r["failed"]} failed' if r['failed'] else '')
        names = sorted({tool for tool, _ in cells}, key=lambda tool: sum(cells.get((tool, a), {}).get('median', math.inf) for a in actions))
        if names: out += [f'### {title}', '', *lines(['Tool', *actions, 'What each call really does'], [[f'**{TOOLS[n]["name"]}**' if n == OURS else TOOLS[n]['name'], *(cell(cells.get((n, a))) for a in actions),
                                                                                                         next(r['way'] for r in rows if r['tool'] == n and r['kind'] == kind)] for n in names])]
    return out


def in_words(title, rows, again=None):
    """What a picture shows, for those who cannot see it."""
    return f'{title}. ' + ' '.join(f'{name}: {words}' + (f', {again[2]} {again[1]}.' if again and not row else '.') for row, (name, _, words, _) in enumerate(rows))


def typical(title, results, values, form, second=0):
    """The time or the cost of a typical job, the lowest first. second: which of the two in Result.again. It is only in the picture when the second time took less."""
    middles = {r: statistics.median(values(r)) if values(r) else 0 for r in results}; most = max(middles.values()) or 1
    return title, [(r.name, middles[r] / most, middle(values(r), form), math.inf) for r in sorted(results, key=lambda r: middles[r] or math.inf)], again(next((r for r in results if r.tool == OURS), None), values, form, second, most)


def again(ours, values, form, second, most):
    """What our bar shows about the second time: other tools keep nothing from the first one."""
    if not ours or not ours.again[second] or (less := statistics.median(ours.again[second])) >= statistics.median(values(ours)): return None
    return less / most, form(less), 'the second time'


def quiet(results):
    """The jobs in which the user could go on working, each time."""
    return 'App jobs done without disturbing you', [(r.name, r.quiet / len(r.tasks), f'{r.quiet} of {len(r.tasks)}', len(r.tasks)) for r in sorted(results, key=lambda r: -r.quiet / len(r.tasks))]


def built_in():
    """The chart against the built-in computer use of Claude, which runs only on a PC with a user who allows it."""
    rows = raw('builtin-computer')
    tools = [[r for r in rows if r['tool'] == tool] for tool in (OURS, 'builtin-computer')]; n = len(tools[0])
    return f'{n} app jobs in the background', [(name, sum(r['done'] for r in runs) / n, f'{sum(r["done"] for r in runs)} done for {dollars(sum(r["cost"] for r in runs))}', n) for name, runs in zip((TOOLS[OURS]['name'], "Claude's computer use"), tools)]


def better(tools):
    """How much less than the next best tool a typical job on a website takes with ours."""
    ours, others, middle = next(t for t in tools if t.tool == OURS), [t for t in tools if t.tool != OURS], statistics.median
    share = lambda values: middle(values(ours)) / min(middle(values(t)) for t in others) - 1
    return [(f'{share(values):+.0%}'.replace('-', '−'), name) for name, values in (('time', lambda t: t.seconds), ('cost', lambda t: t.dollars), ('tokens', lambda t: t.tokens))]


def arrived(row):
    """What the user typed, with None for each letter that did not arrive. It begins with the word in which the first one got lost, and has three lines."""
    there = {i for block in difflib.SequenceMatcher(None, row['typed'], row['written'], autojunk=False).get_matching_blocks() for i in range(block.a, block.a + block.size)}
    first = next((i for i in range(len(row['typed'])) if i not in there), 0); at, lines = row['typed'].rfind(' ', 0, first) + 1, []
    for _ in range(3): end = max(row['typed'].rfind(' ', at, at + 31), at); lines.append([row['typed'][i] if i in there else None for i in range(at, end)]); at = end + 1
    return lines


def typing():
    """The tool that took the largest share of the letters from the user, and ours: the sum of all runs, and what arrived in the run in which the most got lost."""
    rows = [r for r in raw('typing') if 'written' in r]; runs = {tool: [r for r in rows if r['tool'] == tool] for tool in {r['tool'] for r in rows}}
    total = lambda tool, key: sum(r[key] for r in runs[tool]); share = lambda tool: total(tool, 'letters_lost') / total(tool, 'letters_typed')
    return 'You type. Your agent works.', [(TOOLS[tool]['name'], f'{total(tool, "letters_lost"):,} of {total(tool, "letters_typed"):,} letters lost', arrived(max(runs[tool], key=lambda r: r['letters_lost'] / r['letters_typed'])))
                                           for tool in (max(runs.keys() - {OURS}, key=share), OURS)]


def while_typing():
    """The jobs in apps while a script types in the place of the user: how many each tool did, in what time, and what that took from the user."""
    rows, table = [r for r in raw('typing') if r['kind'] == 'desktop'], []
    for tool in {r['tool'] for r in rows}:
        runs = [r for r in rows if r['tool'] == tool]; done = [r['seconds'] for r in runs if r['done']]; name = TOOLS[tool]['name']
        lost = sum(r['letters_lost'] for r in runs) / sum(r['letters_typed'] for r in runs)
        table.append((-len(done), statistics.median(done or [0]), [f'**{name}**' if tool == OURS else name, f'{len(done)} of {len(runs)}', middle(done, seconds), f'{lost:.0%}' if lost else 'none']))
    return lines(['While you type', 'Jobs done', 'Time', 'Your letters lost'], [cells for *_, cells in sorted(table, key=lambda row: row[:2])])


def notes():
    """The calls that an agent needs in an app without and with the note of an earlier session: the mean of the pairs."""
    rows = [r for r in raw('notes') if r['seed'] != 11 and 'sonnet' in r['model']]; calls = lambda task, noted: round(statistics.mean(r['calls'] for r in rows if r['task'] == task and r['notes'] == noted), 1)
    return 'With a note, half the calls', [(name, calls(task, False), calls(task, True)) for task, name in (('app-classic', 'Change a setting and a list'), ('app-modern', 'Edit a project'))], ('First time', 'With its note')


LADDER = 'By name first. A picture last.', [('Does it have a name?', 'press it by name'), ('Has it learned the place?', 'click there'), ('Can it read the word?', 'click on it'), ('Is it only a picture?', 'the agent looks')]
CHAT = 'Switch Windows to dark mode', '2 steps in Settings, 1.8 s', ['Start ms-settings:colors', 'Set Choose your mode: Dark']


def short(results):
    """The table in the README of the project."""
    twice = any(r.again[0] for r in results)
    return lines(['Tool', 'Jobs done', 'Time', *['Second time'] * twice, 'Cost', *['Second time'] * twice, 'Disturbed the user'],
                 [[mark(r, r.name), f'{r.done} of {r.n}', middle(r.seconds, seconds), *[middle(r.again[0], seconds)] * twice, middle(r.dollars, dollars), *[middle(r.again[1], dollars)] * twice, f'{r.disturbed} of {r.watched}'] for r in results])


def read(paths): return [json.loads(line) for path in paths for line in path.read_text('utf-8').splitlines()]
def raw(name): return read([pathlib.Path(__file__).parent / 'results' / f'{name}.jsonl'])


def change(file, place, new):
    text, found = re.subn(place, lambda _: new, file.read_text('utf-8'))
    if found != 1: raise SystemExit(f'{file} has {found} places for {new[:60]!r}, not 1')
    file.write_text(text, 'utf-8', newline='\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('runs', nargs='+', type=pathlib.Path); parser.add_argument('--speed', nargs='+', type=pathlib.Path, default=[]); parser.add_argument('--out', type=pathlib.Path)
    options = parser.parse_args(); charts = options.out or PROJECT / 'assets'; charts.mkdir(parents=True, exist_ok=True)
    rows, text, pictures, numbers = [{'where': 'PC', 'kind': 'web' if r['task'].startswith('web-') else 'desktop', **r} for r in read(options.runs)], [], {}, []
    for place, words in PLACES.items():
        for kind, title in KINDS.items():
            here = [r for r in rows if r['where'] == place and r['kind'] == kind]; names = {r['tool'] for r in here if 'harness' not in r}
            if not names: continue
            results = sorted((Result(name, [r for r in here if r['tool'] == name]) for name in sorted(names)), key=Result.order)
            tasks, most = len({row['task'] for r in results for row in r.rows}), max(r.n for r in results)
            title = f'{title}{words}: {len(results)} tools, {tasks} tasks, {"up to " * (min(r.n for r in results) < most)}{most} runs for each tool'
            name = 'benchmark-' * (not options.out) + kind + '-pc' * (place == 'PC'); time = lambda r: r.seconds; numbers += [f'**{KINDS[kind]}**', '', *short(results)]
            if kind == 'web': found = {'': typical('Time for a job on a website', results, time, seconds)}
            else: found = {'-time': typical('Time for a job in an app', results, time, seconds), '-cost': typical('Cost of a job in an app', results, lambda r: r.dollars, dollars, 1)}
            if kind == 'desktop' and all(r.watched for r in results): found[''] = quiet(results)  # only in the VM does somebody watch
            pictures |= {f'{name}{what}.svg': (draw.chart(*one), in_words(*one)) for what, one in found.items()}
            if name == 'benchmark-web': headline = better(results)
            if name == 'benchmark-desktop': both = same(results)
            text += [f'## {title}', '', *table(results), *each_task(results), *more(results)]
    if not options.out:
        found, lost, say = built_in(), sum(r['letters_lost'] for r in raw('typing') if r['tool'] == OURS), ' '.join
        pictures['benchmark-built-in.svg'] = draw.chart(*found), in_words(*found)
        lines, found = ('You write the next feature.', 'Your agent ships the last one.'), [(*headline[0], 'Websites, against the next best tool'), *((*one, '') for one in headline[1:]), (str(lost), 'letters lost', 'While you type')]
        pictures['hero.svg'] = draw.hero(lines, found), f'{say(lines)} In front, an editor with code. In the window behind it, a hand submits a release. {" ".join(f"{about}: {value} {name}." if about else f"{value} {name}." for value, name, about in found)}'
        title, found = typing(); pictures['before-after.svg'] = draw.typed(title, found), say([title, *(f'{name}: {words}.' for name, words, _ in found)])
        title, found = LADDER; pictures['how-it-works.svg'] = draw.ladder(title, found), say([title, *(f'{i}. {question} {answer.capitalize()}.' for i, (question, answer) in enumerate(found, 1))])
        title, found, (first, later) = notes(); pictures['notes.svg'] = draw.pairs(title, found, (first, later)), say([f'{title}.', *(f'{name}: {before:g} calls, {later.lower()} {after:g}.' for name, before, after in found)])
        pictures['steps.svg'] = draw.chat(*CHAT), f'The chat of Claude Code. The user asks: {CHAT[0]}. One line says: Offhandy, {CHAT[1]}. Opened, it lists the two steps.'
    for name, (picture, words) in pictures.items(): (charts / name).write_text(picture.svg(words), 'utf-8', newline='\n')
    if options.speed: text += speed(read(options.speed))
    text += ['## Desktop apps, while a user types', '', *while_typing()]
    text += used(rows)
    if options.out: return (options.out / 'results.md').write_text('\n'.join(text), 'utf-8', newline='\n')
    days = [datetime.date.fromisoformat(day) for day in sorted({r['at'][:10] for r in rows if 'at' in r})]
    said = ' to '.join(dict.fromkeys(f'{day.day} {day:%B %Y}' for day in (days[0], days[-1])))
    text = '\n'.join([f'The numbers of the tasks are from {said}. The raw lines of these runs are in [results](results).', '', *('#' * line.startswith('#') + line for line in text)])
    change(PROJECT / 'benchmarks' / 'README.md', r'(?s)(?<=<!-- tables -->\n).*(?=<!-- /tables -->)', text)
    change(PROJECT / 'README.md', r'(?s)(?<=<!-- numbers -->\n).*(?=<!-- /numbers -->)', '\n'.join(['', *numbers, '']))
    change(PROJECT / 'README.md', r'(?s)(?<=<!-- same -->\n).*(?=<!-- /same -->)', '\n'.join(['', *both, '']))
    change(PROJECT / 'README.md', r'(?s)(?<=<!-- typing -->\n).*(?=<!-- /typing -->)', '\n'.join(['', *while_typing(), '']))
    for name, (_, words) in pictures.items(): change(PROJECT / 'README.md', rf'(?<=<img src="assets/{re.escape(name)}" width="880" alt=")[^"]*', words)


if __name__ == '__main__': main()
