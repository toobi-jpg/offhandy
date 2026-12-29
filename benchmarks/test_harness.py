"""Tests of the harness that need no VM and no agent: python test_harness.py"""
import contextlib, datetime, io, json, math, os, pathlib, subprocess, sys, tempfile, time, types, unittest

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import run


class Shell(unittest.TestCase):
    """tools/shell.py with a tool that prints its arguments, writes the file that --save names, and fails with --fail."""
    TOOL = ("import json, pathlib, sys; a = sys.argv[1:]; print(json.dumps(a, ensure_ascii=False)); "
            "[pathlib.Path(name).write_text('saved') for flag, name in zip(a, a[1:]) if flag == '--save']; sys.exit(3 if '--fail' in a else 0)")

    def setUp(self):
        folder = tempfile.TemporaryDirectory(); self.addCleanup(folder.cleanup)
        self.work = pathlib.Path(folder.name, 'work'); guide = pathlib.Path(folder.name, 'guide')
        for path in (self.work / 'files', guide): path.mkdir(parents=True)
        (guide / 'more.md').write_text('more about it'); (self.work / 'old.txt').write_text('old'); os.utime(self.work / 'old.txt', (1, 1))
        self.guide, self.number = guide, 0
        self.child = subprocess.Popen([sys.executable, HERE / 'tools' / 'shell.py', 'tool', guide, sys.executable, '-X', 'utf8', '-c', self.TOOL], cwd=self.work, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.addCleanup(lambda: (self.child.stdin.close(), self.child.wait(), self.child.stdout.close()))

    def ask(self, name, **arguments):
        self.number += 1
        self.child.stdin.write(json.dumps({'id': self.number, 'method': 'tools/call', 'params': {'name': name, 'arguments': arguments}}).encode() + b'\n'); self.child.stdin.flush()
        result = json.loads(self.child.stdout.readline())['result']
        return result['content'][0].get('text', result['content'][0]['type']), result['isError']

    def words(self, command):
        """The arguments that each call of the tool got."""
        said, failed = self.ask('Bash', command=command); self.assertFalse(failed, said)
        return [json.loads(line) if line.startswith('[') else line for line in said.splitlines()]

    def test_words_as_in_bash(self):
        for command, words in {
            r'''tool fill "red & blue" 'a "b" $x' plain\ word''': ['fill', 'red & blue', 'a "b" $x', 'plain word'],
            r'''tool "C:\Users\you\new.txt" "say \"hi\" \$5 \\ $5"''': [r'C:\Users\you\new.txt', r'say "hi" $5 \ $5'],
            r'''tool $'one\ntwo\'s \u20ac \d' ''': ['one\ntwo\'s € \\d'],
            'tool "one\ntwo" \\\n  three # a remark': ['one\ntwo', 'three'],
            'tool input[type=search] @e12 a=b --x="1 2"\'3\'': ['input[type=search]', '@e12', 'a=b', '--x=1 23'],
            'S=task-1; tool --session $S "${S}x" "" $NOT_SET_AT_ALL.': ['--session', 'task-1', 'task-1x', '', '.'],
            'tool /c/Users/you/a.png https://example.com/c/': ['C:/Users/you/a.png', 'https://example.com/c/'],
        }.items():
            with self.subTest(command): self.assertEqual(self.words(command), [words])

    def test_order(self):
        self.assertEqual(self.words('tool a && tool b; echo --- ; tool c 2>&1\ntool d > /dev/null || tool e'), [['a'], ['b'], '---', ['c']])
        self.assertEqual(self.ask('Bash', command='tool --fail && tool b || tool c'), ('["--fail"]\n["c"]', False))
        self.assertEqual(self.ask('Bash', command='tool a; tool --fail'), ('Exit code 3\n["a"]\n["--fail"]', True))
        self.assertEqual(self.words('tool a &&\n  tool b'), [['a'], ['b']])

    def test_nothing_else_runs(self):
        for command in ('ls', 'cat files/x', 'tool a; ls', 'PATH=/usr/bin curl x', '/usr/bin/ls', 'tool a | head -3', 'tool a > x.txt', 'tool "$(tool b)"', 'tool `ls`', 'tool $(<x)', '(tool a)', 'tool a &',
                        'for i in 1 2; do tool $i; done', 'cat <<EOF\nx\nEOF', '"tool', 'tool a; . x', 'eval tool a', 'tool.exe a'):
            with self.subTest(command):
                said, failed = self.ask('Bash', command=command); self.assertTrue(said.startswith('Nothing was run: '), said); self.assertFalse(failed)
        self.assertEqual([path.name for path in self.work.iterdir() if path.name not in ('files', 'old.txt')], [])

    def test_read(self):
        self.words(r'tool --save page.yml; tool --save shot.png; tool --save files/note.txt; tool --save program.exe')
        self.assertEqual(self.ask('Read', file_path='page.yml'), ('saved', False))
        self.assertEqual(self.ask('Read', file_path=str(self.work / 'shot.png')), ('image', False))
        self.assertEqual(self.ask('Read', file_path=str(self.guide / 'more.md')), ('more about it', False))
        for path in ('files/note.txt', 'old.txt', 'program.exe', r'files\..\files\note.txt', r'C:\Windows\win.ini'):
            with self.subTest(path): self.assertIn('cannot be shown', self.ask('Read', file_path=path)[0])

    def test_time_limit(self): self.assertEqual(self.ask('Bash', command='sleep 9; tool a', timeout=300), ('Command timed out', True))


class List(unittest.TestCase):
    """The list of runs of run.py, with a VM that does nothing."""
    TASKS = [{'name': f'{kind}-{n}', 'kind': kind} for kind in ('web', 'desktop') for n in range(4)]
    TOOLS = {name: {'version': '1', 'kinds': kinds} for name, kinds in {'a': ['web'], 'b': ['web'], 'c': ['desktop'], 'd': ['web', 'desktop']}.items()}

    def setUp(self):
        folder = tempfile.TemporaryDirectory(); self.addCleanup(folder.cleanup)
        self.out, self.all = pathlib.Path(folder.name, 'runs.jsonl'), run.order(self.TOOLS, self.TASKS, [1, 2, 3])

    def work(self, one, until=math.inf, second=False):
        vm = types.SimpleNamespace(port=7777, one=one, wait=lambda seconds: None, sweep=lambda what: None, restart=lambda: None); runs = run.left(self.all, self.out)
        with contextlib.redirect_stdout(io.StringIO()): run.work(vm, runs, self.TOOLS, types.SimpleNamespace(out=self.out, until=until, typing=False, second=second), None)
        return [json.loads(line) for line in self.out.read_text('utf-8').splitlines()] if self.out.exists() else []

    def test_order(self):
        self.assertEqual(self.all, run.order(self.TOOLS, self.TASKS, [1, 2, 3])); self.assertEqual(len(self.all), 3 * 4 * (3 + 2))
        tasks = [(repeat, task['name']) for repeat, task, _ in self.all]
        self.assertEqual(len([n for n, task in enumerate(tasks) if tasks[n - 1] != task]), 3 * 8)  # all tools do a task before the next one begins
        self.assertGreater(len({name for n, (*_, name) in enumerate(self.all) if tasks[n - 1] != tasks[n]}), 2)  # and not always the same one is first

    def test_goes_on_after_a_break(self):
        count = iter(range(100))

        def one(*_):
            if next(count) == 7: raise KeyboardInterrupt
            return {'done': True}
        with self.assertRaises(KeyboardInterrupt): self.work(one)
        rows = self.work(one); self.assertEqual([(row['repeat'], row['task'], row['tool']) for row in rows], [(repeat, task['name'], name) for repeat, task, name in self.all])

    def test_repeats_only_its_own_faults(self):
        count = iter(range(1000))

        def one(*_):
            if next(count) in (3, 4): raise run.Harness('the VM does not answer')
            return {'done': False}
        rows = self.work(one); self.assertEqual((len(rows), sum('harness' in row for row in rows)), (len(self.all) + 2, 2)); self.assertEqual(run.left(self.all, self.out), [])

    def test_second_time(self):
        count = iter(range(1000))

        def one(*given):
            if next(count) == 5: raise run.Harness('the VM does not answer')  # the second time of the third job: both times come again
            return {'done': True, 'kept': given[-1]}
        rows = self.work(one, second=True); good = [row for row in rows if 'harness' not in row]; self.assertEqual((len(rows), len(good)), (2 * len(self.all) + 1, 2 * len(self.all)))
        self.assertEqual([(row['kept'], row.get('second', False)) for row in good], [(False, False), (True, True)] * len(self.all)); self.assertEqual(run.left(self.all, self.out), [])

    def test_leaves_a_website_that_is_down(self):
        def one(*_): raise run.Harness('not testable now: https://example.com')
        self.assertEqual(len(self.work(one)), len(self.all)); self.assertEqual(run.left(self.all, self.out), self.all)

    def test_stops_by_the_clock(self):
        self.assertEqual(self.work(lambda *_: {'done': True}, until=time.time() - 1), [])
        for now, until, hours in (('08:00', '08:20', 1 / 3), ('08:23', '08:20', -0.05), ('07:00', '22:00', 15), ('23:00', '06:00', 7)):
            now = datetime.datetime.fromisoformat(f'2026-12-27 {now}')
            with self.subTest(until): self.assertAlmostEqual((run.end(until, now) - now.timestamp()) / 3600, hours)


if __name__ == '__main__': unittest.main()
