"""python tests/all.py [PROGRAM.EXE] [SUITE[:CASE] ...] [--part 1/4] [--jobs 4]

Tests Offhandy on Windows desktops that no screen shows, several cases at the same time. A SUITE is app, web, mcp or view, a CASE a pattern
such as rows_.* Without a PROGRAM.EXE it builds one. Without a SUITE it runs all of them, and before them the other checks of a pull request.
A case that fails runs once more alone at the end. FLAKY: it passed then."""
import concurrent.futures, ctypes, os, re, shutil, subprocess, sys, tempfile, time

SUITES = {'app': ['app_tests'], 'web': ['web_tests'], 'mcp': ['mcp_tests'], 'view': ['view_move', 'view_check', 'view_cover', 'view_log']}
CHECKS = 'python tests/links.py', 'cargo fmt --check', 'cargo clippy --locked --all-targets -- -D warnings', 'cargo test --locked'
SKIP = {}  # cases that cannot work on this PC, and why
if ctypes.windll.user32.GetSystemMetrics(80) < 2: SKIP |= dict.fromkeys(['app:side_screen', 'app:side_beside', 'app:size_stays', 'app:hangs_at_done', 'app:goes_back_during_every'], 'it needs a second screen')
if 'GITHUB_ACTIONS' in os.environ: SKIP |= {'app:own_key_tab_kept': 'on a machine as slow as those of GitHub, a late event of the page counts as the effect of the Tab key',
                                          'web:slow_form_fast': 'a machine as slow as those of GitHub makes a fast page a slow one, which gets words in one piece'}

sys.stdout.reconfigure(encoding='utf-8')
here, args, began = os.path.dirname(os.path.abspath(__file__)), sys.argv[1:], time.time()
options = {'--part': '1/1', '--jobs': max(2, os.cpu_count() // 2)}
for name in options:
    if name in args: at = args.index(name); options[name] = args[at + 1]; del args[at:at + 2]
part, parts = map(int, options['--part'].split('/')); jobs = int(options['--jobs'])
exe = args.pop(0) if args and args[0].endswith('.exe') else None
if any(a.split(':')[0] not in SUITES for a in args): sys.exit(__doc__)
if not exe:
    for command in *(() if args else CHECKS), 'cargo build --locked':
        print('====', command, flush=True)
        if subprocess.call(command.split(), cwd=os.path.dirname(here)): sys.exit(f'failed: {command}')
    exe = os.path.join(os.path.dirname(here), 'target', 'debug', 'offhandy.exe')


def python(script, *more, **env):
    return subprocess.Popen([sys.executable, os.path.join(here, script + '.py'), *more], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, encoding='utf-8', errors='replace', env={**os.environ, 'PYTHONIOENCODING': 'utf-8', **env})


def run(number, script, names):
    """Runs some cases on a desktop and in a folder of their own. Returns those that failed, each with what it said."""
    folder = os.path.join(os.environ.get('OFFHANDY_TEST_FOLDER') or tempfile.gettempdir(), f'offhandy-tests-{number}'); out = ''
    process = python(script, '--hidden', exe, *filter(None, names), OFFHANDY_TEST_FOLDER=folder)
    for line in process.stdout: print(line, end='', flush=True); out += line
    code = process.wait(); shutil.rmtree(folder, ignore_errors=True)
    if names == ['']: return {(script, ''): out} if code else {}  # a script of the live view: it has no single cases
    said = {m[1]: m[0] for m in re.finditer(r'^(?:PASS|FAIL) (\S+).*\n(?:     .*\n)*', out, re.M)}
    return {(script, name): said.get(name, f'no result: the run ended with {code}\n{out[-1500:]}') for name in names if not said.get(name, '').startswith('PASS')}


work, count, skipped = [], 0, 0
for suite, scripts in SUITES.items():
    patterns = [a.partition(':')[2] or '.*' for a in args if a.split(':')[0] == suite]
    if args and not patterns: continue
    cases = [(script, name) for script in scripts for name in ([''] if suite == 'view' else python(script, '--cases').communicate()[0].split())]
    for p in patterns:
        if not any(re.fullmatch(p, name or script) for script, name in cases): sys.exit(f'no case has the name {suite}:{p}')
    cases = [c for c in cases if not patterns or any(re.fullmatch(p, c[1] or c[0]) for p in patterns)][part - 1::parts]
    for case in list(cases):
        if why := SKIP.get(name := f'{suite}:{case[1] or case[0]}'): cases.remove(case); skipped += 1; print(f'SKIP {name}: {why}')
    count += len(cases)
    work += [(script, ['']) for script, _ in cases] if suite == 'view' else [(scripts[0], group) for i in range(jobs) if (group := [name for _, name in cases[i::jobs]])]
if not count + skipped: sys.exit('this part has no case')

with concurrent.futures.ThreadPoolExecutor(jobs) as pool:
    failed = {case: said for found in pool.map(lambda job: run(job[0], *job[1]), enumerate(work)) for case, said in found.items()}
flaky = []
if len(failed) <= 25:
    for script in {script for script, _ in failed}:
        names = [name for s, name in failed if s == script]; still = run('again', script, names)
        flaky += [(script, name) for name in names if (script, name) not in still]
print('\n====')
suite_of = {script: suite for suite, scripts in SUITES.items() for script in scripts}
for case, said in failed.items(): print('FLAKY' if case in flaky else 'FAILED', f'{suite_of[case[0]]}:{case[1] or case[0]}', '\n' + said)
print(f'{count - len(failed)} passed, {len(flaky)} flaky, {len(failed) - len(flaky)} failed, {skipped} skipped, {time.time() - began:.0f} s')
sys.exit(len(failed) > len(flaky))
