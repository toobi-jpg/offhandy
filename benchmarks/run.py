"""Runs the benchmark. An agent gets one tool and one task, a script checks how it ended, and each run gives one line of JSON.
  python run.py --install [--tools A,B] [--vms 7777,7778]     installs the programs of the desktop tasks and the tools in the VM, starts it again, and tries each tool once
  python run.py --out FILE [--tools A,B] [--tasks X,Y] [--repeats 1,2,3] [--until 18:30] [--vms 7777,7778] [--typing] [--second] [--more DIR]
--tools and --tasks take names (the files in tools/, the list of tasks.py); all of them when left out. Each tool gets only tasks of its own kind. Held-out tasks always run
--repeats which ones, 1 to 5 when left out. All tools get the same data in the same repeat
--until   a time of day: after it no run starts. Those that run then need up to 6 minutes more. When it has passed in the last 12 hours, no run starts at all
--vms     the ports of the VMs, 7777 when left out. Two VMs share one list, and need half the time
--typing  a user types in another window while the agent works, and letters that get lost are counted
--second  each job comes twice in a row for the same tool: the second time with other data, and with all that the tool has kept from the first time
--more    a folder with more tasks
Runs that FILE already holds are not repeated, so a stopped benchmark goes on where it was. The transcripts go to a folder beside FILE.

The agent runs on this PC, but has no tool here: all that it can do goes through one MCP server into the test VM.
It starts without the settings, instructions, memory, skills, hooks and plugins of the user, and that is checked in each run."""
import argparse, concurrent.futures, datetime, json, math, os, pathlib, random, re, subprocess, sys, threading, time, tomllib

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE / 'vm'))
import vmrun
from metrics import metrics

MODEL, EFFORT, TURNS, SECONDS = 'claude-sonnet-5-6', 'medium', 40, 300
LAB = r'C:\lab\bench'                      # this folder, in the VM
HOME = r'C:\Users\Public\offhandy-bench'    # the working folder of the tool in the VM. The agent here starts in an empty folder with the same name, because it tells its MCP server that name
FRAME = '''You work for the owner of a Windows PC. You reach that PC only through the tools you have here; the system and the folder that your environment names are not that PC.
Do the job in the windows of the programs and websites themselves, as a person would, and only with these tools. Do not go around them with scripts, with requests of your own to a server, or by changing files directly.
Nobody can answer a question: decide yourself. Before you stop, make sure that the job is really done.
End your last message with a line of one word: DONE when the job is done, FAILED when it is not.'''
ADDRESS = re.compile(rb'[\w.+-]+@(?!example\.)[\w-]+\.[a-z]{2,}')  # Claude Code tells every agent the e-mail address of the account, and no switch turns that off. It must not get into a transcript
INSTALLED = "$env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('Path', 'User'); "  # with what the step before has added
DOCKER = os.environ.get('BENCH_VM_DOCKER', 'docker').split()  # what starts the Docker of the VM, for example "wsl -d Ubuntu -- docker"
lock = threading.Lock()


class Harness(Exception): """Our own fault, or that of the VM or the API: the run does not count and is repeated."""


def claude(folder, server, prompt, without=()):
    """What starts the agent, and its environment: nothing of the user but the login. ToolSearch is how Claude Code loads the tools of an MCP server when they are needed."""
    system = ('SYSTEMROOT WINDIR SYSTEMDRIVE COMSPEC PATH PATHEXT USERPROFILE HOMEDRIVE HOMEPATH APPDATA LOCALAPPDATA PROGRAMDATA PROGRAMFILES PROGRAMFILES(X86) TEMP TMP USERNAME '
              'PROCESSOR_ARCHITECTURE NUMBER_OF_PROCESSORS').split()
    environment = {k: v for k, v in os.environ.items() if k.upper() in system}
    environment |= {'ENABLE_MCP_LARGE_OUTPUT_FILES': 'false', 'MCP_TIMEOUT': '60000', 'DISABLE_AUTOUPDATER': '1', 'CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC': '1'}
    return ['claude', '-p', prompt, '--model', MODEL, '--effort', EFFORT, '--max-turns', str(TURNS), '--system-prompt-file', str(folder / 'system.txt'), '--output-format', 'stream-json', '--verbose',
            '--tools', 'ToolSearch', '--strict-mcp-config', '--mcp-config', str(folder / 'mcp.json'), '--allowedTools', f'mcp__{server}', *(['--disallowedTools', *(f'mcp__{server}__{name}' for name in without)] if without else []), '--permission-prompts', 'none',
            '--restricted', '--setting-sources', '', '--disable-slash-commands', '--no-session-persistence', '--no-chrome'], environment


def alone(init, server):
    """The agent must have the tools of its one server and nothing else. False when that server did not start."""
    strange = [name for name in init['tools'] if name != 'ToolSearch' and not name.startswith(f'mcp__{server}__')] + init['slash_commands'] + init['skills'] + [p['name'] for p in init['plugins'] if p['path'] != 'builtin']
    if strange or [s['name'] for s in init['mcp_servers']] != [server]: sys.exit(f'The agent is not alone with its tool: {strange} {init["mcp_servers"]}')
    return init['mcp_servers'][0]['status'] == 'connected' and any(name != 'ToolSearch' for name in init['tools'])


def agent(folder, server, prompt, transcript, without=()):
    """Lets the agent work. Says how it ended: itself, time, turns, or server when the MCP server of the tool did not start."""
    argv, environment = claude(folder, server, prompt, without)
    work = pathlib.Path(HOME); work.mkdir(exist_ok=True)
    child = subprocess.Popen(argv, cwd=work, env=environment, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    stop, late = [time.monotonic() + 90], threading.Event()  # the clock of the agent starts when it has its tools

    def watch():
        while child.poll() is None:
            if time.monotonic() > stop[0]: late.set(); subprocess.run(['taskkill', '/T', '/F', '/PID', str(child.pid)], capture_output=True)
            time.sleep(0.2)
    threading.Thread(target=watch, daemon=True).start()
    ready, result, rest = None, {}, ''
    try:
        with open(transcript, 'wb') as file:
            for line in child.stdout:
                if not line.startswith(b'{'): rest += line.decode('utf-8', 'replace'); continue
                file.write(ADDRESS.sub(b'<address>', line)); row = json.loads(line)
                if row.get('subtype') == 'init':
                    stop[0] = time.monotonic() + SECONDS; ready = alone(row, server)
                    if not ready: return 'server'
                if row['type'] == 'result': result = row
                limit = row.get('rate_limit_info') or {}
                if limit.get('status') == 'rejected': raise Harness(f'usage limit until {limit.get("resetsAt")}')
        child.wait()
        if ready is None: raise Harness(f'the agent did not start: {rest[-300:]}')
        if late.is_set(): return 'time'
        if result.get('subtype') == 'error_max_turns': return 'turns'
        if result.get('is_error') or not result: raise Harness(f'API: {result.get("subtype")} {result.get("api_error_status")} {str(result.get("result"))[:200]} {rest[-200:]}')
        return 'itself'
    finally: stop[0] = 0  # however this ends, the agent does not go on


class VM:
    """One test VM. The programs and folders are those in it."""
    def __init__(self, port): self.port, self.more = port, []

    def __call__(self, *argv, timeout=120):
        """What a program prints."""
        answer = vmrun.run(list(argv), timeout, port=self.port, cwd=r'C:\lab', env={'OFFHANDY_BENCH_HOME': HOME, 'OFFHANDY_BENCH_DOWNLOADS': HOME, 'OFFHANDY_BENCH_ALONE': '1'})
        if answer['code'] != 0: raise Harness(f'{" ".join(argv)[:80]}: {answer["code"]} {answer["err"][-300:]}')
        return answer['out']

    def tasks(self, *argv): return json.loads(self('python', LAB + r'\tasks.py', *argv, *self.more).splitlines()[-1])
    def sweep(self, what='sweep', fresh=()): return json.loads(self('python', LAB + r'\vm\sweep.py', what, json.dumps({HOME: [], **dict(fresh)})))['held']

    def wait(self, seconds):
        """Waits until the VM answers."""
        end = time.monotonic() + seconds
        while True:
            try: return self('cmd', '/c', 'ver', timeout=20)
            except (Harness, OSError, ValueError):
                if time.monotonic() > end: raise Harness(f'the VM at port {self.port} does not answer') from None
                time.sleep(3)

    def restart(self): self('shutdown', '/r', '/t', '1'); time.sleep(20); self.wait(300); time.sleep(20)  # right after its start Windows is still busy

    def begin(self, tools, more):
        """Brings everything that the runs need into the VM, onto a clean desktop."""
        self.wait(60); vmrun.push(HERE, LAB, port=self.port); self.sweep('mark')
        for source, folder in [pair for tool in tools for pair in tool.get('bring', {}).items()]:
            if not (HERE.parent / source).exists(): sys.exit(f'{source} is missing. Make it first: powershell -File scripts/build.ps1')
            vmrun.push(HERE.parent / source, folder, port=self.port)
        if more: self.more = ['--tasks', r'C:\lab\more']; vmrun.push(more, r'C:\lab\more', port=self.port)

    def skill(self, tool):
        """The instructions that the tool ships for agents, from the installed version itself."""
        if 'skill_file' in tool: return f'Base directory for this skill: {self.guide(tool)}\n\n' + self('cmd', '/c', 'type', tool['skill_file'])
        texts = [self('cmd', '/c', *command) for command in tool.get('skill_commands', [])]
        return '\n\n'.join(json.loads(t)['data']['content'] if t.startswith('{') else t for t in texts)

    def guide(self, tool): return self('cmd', '/c', 'echo', tool['skill_file']).strip().rpartition('\\')[0] if 'skill_file' in tool else '-'

    def keyboard(self, notes):
        """Presses the keys that the user in the VM asks for, on its keyboard: through the monitor of QEMU. Returns the first line that asks for none."""
        monitor = [*DOCKER, 'exec', '-i', {7777: 'windows', 7778: 'windows-2'}[self.port], 'nc', '-N', '-U', '/run/shm/monitor.sock']  # -N: it ends with us. The monitor listens to one at a time
        with subprocess.Popen(monitor, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL).stdin as keys:
            for line in notes:
                if not line.startswith(b'key '): return line
                keys.write(b'sendkey ' + line[4:].strip() + b' 30\n'); keys.flush()
        return b''  # it has stopped: observe.err.txt in the VM says why

    def one(self, name, tool, task, repeat, typing, transcripts, second=False):
        """One run, from a clean desktop to the check. The second time the tool still has what it kept."""
        if second: time.sleep(tool.get('keeps_after', 0))
        held = self.sweep(fresh={} if second else tool.get('fresh', {}))
        try:
            job = self.tasks('prepare', task['name'], '--seed', str(repeat + 10 * second))
            server, ours = tool.get('server', 'pc'), 'start' not in tool
            start = ['python', LAB + r'\tools\shell.py', tool['program'], tool['guide'], *tool['command']] if ours else tool['typing_start'] if typing and 'typing_start' in tool else tool['start']
            variables = [part for key, value in tool.get('env', {}).items() for part in ('--env', f'{key}={value}')]
            folder = transcripts / 'start' / f'{name}-{self.port}'; folder.mkdir(parents=True, exist_ok=True)
            bridge = {'command': sys.executable, 'args': [str(HERE / 'vm' / 'vmrun.py'), 'pipe', '--log', name, '--cwd', HOME, *variables, '--', *start],
                      'env': {'BENCH_VM_SECRET': str(vmrun.SECRET), 'BENCH_VM_PORT': str(self.port)}, 'alwaysLoad': ours or tool.get('always_load', False)}  # Bash and Read are always there in Claude Code
            (folder / 'mcp.json').write_text(json.dumps({'mcpServers': {server: bridge}}), 'utf-8')
            (folder / 'system.txt').write_text(FRAME + tool['skill'], 'utf-8')
            transcript = transcripts / f'{name}.{task["name"]}.{repeat}{".second" * second}.jsonl'
            with vmrun.connect('pipe', ['python', LAB + r'\observe.py', *(['--type', '--device'] if typing else [])], port=self.port, log='observe') as user:
                user.settimeout(60); notes = user.makefile('rb')
                if notes.readline().strip() != b'ready': raise Harness('the observer did not start')
                last = concurrent.futures.ThreadPoolExecutor(1).submit(self.keyboard, notes) if typing else None
                begin = time.monotonic()
                ended = agent(folder, server, job['prompt'], transcript, tool.get('without', ()))
                wall = round(time.monotonic() - begin, 1)
                if ended == 'server' and ours: raise Harness('our own shell.py did not start')
                user.sendall(b'stop\n'); seen = json.loads(last.result(60) if typing else notes.readline())
            with open(transcript, encoding='utf-8') as file: numbers = metrics(file)
            checked = self.tasks('check', task['name'], '--answer=' + numbers.pop('answer')[-2000:])
        finally: self.tasks('cleanup')
        return {'done': checked['ok'], 'ended': ended, 'parts': checked['parts'], 'why': checked['why'], 'wall': wall, **numbers, **seen, **({'held_before': held} if held else {})}


def order(tools, tasks, repeats):
    """The list of runs. All tools do a task one after the other, each time in another order: so no tool always comes first, and when the list stops early, all tools have done the same tasks."""
    runs = []
    for repeat in repeats:
        dice = random.Random(repeat)
        for task in dice.sample(tasks, len(tasks)):
            able = [name for name, tool in tools.items() if task['kind'] in tool['kinds']]
            runs += [(repeat, task, name) for name in dice.sample(able, len(able))]
    return runs


def left(runs, out):
    """The runs that the file does not hold yet."""
    old = [json.loads(line) for line in out.read_text('utf-8').splitlines()] if out.exists() else []
    ready = {(row['repeat'], row['task'], row['tool']) for row in old if 'harness' not in row}
    return [(repeat, task, name) for repeat, task, name in runs if (repeat, task['name'], name) not in ready]


def end(words, now):
    """When --until is. A time that has just passed is over: it does not mean tomorrow, or a benchmark of several commands would never end."""
    until = datetime.datetime.combine(now, datetime.time.fromisoformat(words))
    return (until + datetime.timedelta(days=now - until > datetime.timedelta(hours=12))).timestamp()


def work(vm, runs, tools, options, transcripts):
    """Takes one run after the other from the list, until it is empty or the time is over."""
    while True:
        with lock:
            if not runs or time.time() > options.until: return
            run = repeat, task, name = runs.pop(0)
        for attempt in range(3):
            row = {'tool': name, 'version': tools[name]['version'], 'task': task['name'], 'kind': task['kind'], 'held_out': task.get('held_out', False), 'repeat': repeat, 'where': 'VM', 'port': vm.port,
                   'at': datetime.datetime.now(datetime.UTC).isoformat(timespec='seconds')}
            try: rows = [row | ({'second': True} if second else {}) | vm.one(name, tools[name], task, repeat, options.typing, transcripts, second) for second in (False, True)[:1 + options.second]]
            except (Harness, OSError, ValueError, KeyError) as problem: row['harness'] = f'{type(problem).__name__}: {problem}'; rows = [row]
            with lock:
                with options.out.open('a', encoding='utf-8') as file: file.writelines(json.dumps(row) + '\n' for row in rows)
                for row in rows: print(json.dumps({k: row[k] for k in ('at', 'port', 'tool', 'task', 'repeat', 'second', 'done', 'said', 'ended', 'parts', 'seconds', 'cost', 'turns', 'calls', 'failed_calls', 'harness', 'why') if k in row}), f'{len(runs)} left', flush=True)
            if 'harness' not in row or 'not testable now' in row['harness']: break  # a public website is down: the next start of the same command tries it again
            if 'usage limit until' in row['harness']:
                again = int(row['harness'].split()[-1]) + 60
                if again > options.until: runs.clear(); return
                time.sleep(max(0, again - time.time()))
            elif attempt < 2:
                try: vm.restart() if attempt else vm.wait(300); vm.sweep('mark')
                except (Harness, OSError, ValueError) as problem:
                    with lock: runs.insert(0, run)
                    return print(f'The VM at port {vm.port} is lost: {problem}', flush=True)  # another one goes on with the list


def main():
    sys.stdout.reconfigure(encoding='utf-8')  # installers print check marks, which a file in the code page of Windows cannot hold
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    what = parser.add_mutually_exclusive_group(required=True); what.add_argument('--out', type=pathlib.Path); what.add_argument('--install', action='store_true')
    parser.add_argument('--tools'); parser.add_argument('--tasks'); parser.add_argument('--more'); parser.add_argument('--repeats', default='1,2,3,4,5'); parser.add_argument('--typing', action='store_true'); parser.add_argument('--second', action='store_true')
    parser.add_argument('--vms', default=str(vmrun.PORT)); parser.add_argument('--until')
    options = parser.parse_args(); vms = [VM(int(port)) for port in options.vms.split(',')]
    tools = {path.stem: tomllib.loads(path.read_text('utf-8')) for path in sorted((HERE / 'tools').glob('*.toml'))}
    if options.tools: tools = {name: tools[name] for name in options.tools.split(',')}
    if options.install:
        for vm in vms:
            vmrun.push(HERE, LAB, port=vm.port); vm('python', LAB + r'\tasks.py', 'install', timeout=1800)
            for name, tool in tools.items():
                for command in tool.get('install', []): print(name, vm('powershell', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-Command', INSTALLED + command, timeout=900).strip()[-200:], flush=True)
            vm.restart(); vm.begin(tools.values(), None)
            for row in map(json.loads, vm('python', LAB + r'\speed.py', '--times', '1', '--tools', ','.join(tools), timeout=1800).splitlines()):
                print(row['tool'], f'{row["action"]}:', row['fault'] if row['failed'] else f'{row["ms"][0]:.0f} ms', flush=True)
        return
    options.until = end(options.until, datetime.datetime.now()) if options.until else math.inf
    for vm in vms: vm.begin(tools.values(), options.more)
    for tool in tools.values(): text = vms[0].skill(tool); tool |= {'skill': f'\n\n{text}' if text else '', 'guide': vms[0].guide(tool)}
    tasks = [task for task in vms[0].tasks('list') if not options.tasks or task.get('held_out') or task['name'] in options.tasks.split(',')]
    transcripts = options.out.with_suffix(''); transcripts.mkdir(parents=True, exist_ok=True)
    every = order(tools, tasks, map(int, options.repeats.split(','))); runs = left(every, options.out)
    print(f'{len(runs)} runs to do, {len(every) - len(runs)} are ready', flush=True); faults = []

    def worker(vm):
        try: work(vm, runs, tools, options, transcripts); vm.sweep()
        except BaseException as problem: runs.clear(); faults.append(problem)
    threads = [threading.Thread(target=worker, args=(vm,), daemon=True) for vm in vms]
    for thread in threads: thread.start()
    for thread in threads:
        while thread.is_alive(): thread.join(1)  # not one long wait: Ctrl+C has to get through
    print(f'{len(runs)} runs are left' if runs else 'the list is done', flush=True)
    if faults: raise faults[0]


if __name__ == '__main__': main()
