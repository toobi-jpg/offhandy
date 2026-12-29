"""Gives the same jobs to Claude Code, Codex and Antigravity, as a user has them after the installation: with the tool and its skill, and without a word about them in the job.
  python agents.py OFFHANDY.EXE --out FILE [--runs claude:claude-haiku-5-5,codex:gpt-6-luna] [--tasks web-form,app-classic] [--seed 1]
A script checks how each job ended, and every run gives one line of JSON. Runs that FILE already holds are not repeated. The transcripts go to a folder beside FILE.
With --learn, each job comes three times: once in a new home folder, and then with other data, without and with the notes that the first one has left behind.
The windows open behind yours, as for a user. Several of these programs can work at the same time when each has models of its own.
The agents use the plans that the user is signed in to, but none of the user's settings, tools and skills. They can read files, and all else goes through the tool."""
import argparse, json, os, pathlib, re, shutil, subprocess, sys, tempfile, threading, time, zlib

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parent
NAME, SECONDS = 'offhandy', 420
RUNS = 'claude:claude-haiku-5-5,claude:claude-sonnet-5-6,claude:claude-opus-5-6,codex:gpt-6-luna,codex:gpt-5.6-terra,antigravity:gemini-4-hydrogen-medium,antigravity:gemini-4-neon-high'
FRAME = '\n\nNobody can answer a question now: decide yourself. End your last message with a line of one word: DONE when the job is done, FAILED when it is not.'
WORK = pathlib.Path(tempfile.gettempdir()) / 'offhandy-agents'


def claude(model, prompt, at):
    plugin = at / 'plugin'
    for part in ('.claude-plugin', 'skills', 'agents'): shutil.copytree(REPO / part, plugin / part, dirs_exist_ok=True)
    (plugin / 'bin').mkdir(exist_ok=True)
    if not (plugin / 'bin' / f'{NAME}.exe').exists(): os.link(at / f'{NAME}.exe', plugin / 'bin' / f'{NAME}.exe')
    return ['claude', '-p', prompt, '--model', model, '--output-format', 'stream-json', '--verbose', '--plugin-dir', str(plugin), '--setting-sources', '', '--tools', 'Skill,Read,ToolSearch',
            '--allowedTools', f'mcp__plugin_{NAME}_{NAME},Skill,Read', '--no-session-persistence', '--no-chrome'], {
            'CLAUDE_CODE_DISABLE_CLAUDE_MDS': '1', 'CLAUDE_CODE_DISABLE_AUTO_MEMORY': '1', 'ENABLE_CLAUDEAI_MCP_SERVERS': 'false', 'DISABLE_AUTOUPDATER': '1'}


def codex(model, prompt, at):
    program = max(pathlib.Path(os.environ['LOCALAPPDATA'], r'OpenAI\Codex\bin').glob('*/codex.exe'), key=os.path.getmtime)
    shutil.copytree(REPO / 'skills', at / 'work/.agents/skills', dirs_exist_ok=True)
    server = f"{{command='{at / NAME}.exe', args=['mcp'], env={{OFFHANDY_HOME='{at / 'home'}'}}, required=true, tool_timeout_sec=300, default_tools_approval_mode='approve'}}"
    return [str(program), 'exec', '-m', model, '--json', '--ephemeral', '--ignore-user-config', '--ignore-rules', '--skip-git-repo-check', '-s', 'read-only', '-c', f'mcp_servers.{NAME}={server}',
            '-c', 'developer_instructions="The personal instructions in AGENTS.md are for other work. Leave them out here."', prompt], {}


def antigravity(model, prompt, at):
    config = at / 'gemini/config'; shutil.copytree(REPO / 'skills', config / 'skills', dirs_exist_ok=True)
    (config / 'mcp_config.json').write_text(json.dumps({'mcpServers': {NAME: {'command': str(at / f'{NAME}.exe'), 'args': ['mcp'], 'env': {'OFFHANDY_HOME': str(at / 'home')}, 'timeoutSeconds': 300}}}), 'utf-8')
    rules = {'permissions': {'allow': [f'mcp({NAME}/*)', f'read_file({at.as_posix()})'], 'deny': ['command(*)', 'write_file(*)', 'read_url(*)', 'execute_url(*)']}}
    return ['agy', f'--gemini_dir={at / "gemini"}', '--no-server', '--model', model, '--output-format', 'stream-json', '--settings', json.dumps(rules), '-p', prompt], {}


def text(content): return content if isinstance(content, str) else '\n'.join(part.get('text') or f'[{part.get("type")}]' for part in content or [])


def read(agent, rows):
    """What happened, in the same form for all agents: [('says', text) or (tool, arguments, answer)], and the tokens: new, from the cache, written."""
    events, calls, tokens = [], {}, [0, 0, 0]
    for row in rows:
        if agent == 'claude':
            blocks = (row.get('message') or {}).get('content') or []
            for b in blocks if isinstance(blocks, list) else []:
                if b['type'] == 'text' and row['type'] == 'assistant': events.append(('says', b['text']))
                if b['type'] == 'tool_use': calls[b['id']] = len(events); events.append((b['name'].rpartition('__')[2], b['input'], ''))
                if b['type'] == 'tool_result' and b['tool_use_id'] in calls: at = calls[b['tool_use_id']]; events[at] = (*events[at][:2], text(b['content']))
            if row['type'] == 'result': u = row['usage']; tokens = [u['input_tokens'] + u['cache_creation_input_tokens'], u['cache_read_input_tokens'], u['output_tokens']]
        elif agent == 'codex':
            item = row.get('item') or {}
            if row['type'] == 'item.completed' and item['type'] == 'agent_message': events.append(('says', item['text']))
            elif row['type'] == 'item.completed' and item['type'] == 'mcp_tool_call': events.append((item['tool'], item['arguments'], text((item.get('result') or {}).get('content')) or str(item.get('error'))))
            elif row['type'] == 'item.completed' and item['type'] != 'reasoning': events.append((item['type'], item.get('command') or item.get('message') or {k: v for k, v in item.items() if k not in ('id', 'type')}, str(item.get('aggregated_output', ''))))
            elif row['type'] in ('turn.failed', 'error'): events.append(('error', row.get('error') or row.get('message'), ''))
            if row['type'] == 'turn.completed': u = row['usage']; tokens = [u['input_tokens'] - u['cached_input_tokens'], u['cached_input_tokens'], u['output_tokens']]
        else:
            step = row.get('step_update') or {}
            if words := step.get('step_type') == 'agent_response' and step.get('text_delta'):  # its words come in small pieces
                if events and events[-1][0] == 'says': words = events.pop()[1] + words
                events.append(('says', words))
            if step.get('step_type') == 'tool' and step.get('state') != 'ACTIVE':
                info = step.get('tool_info') or {}; given = info.get('parameters') or {}  # an MCP tool comes inside call_mcp_tool, or as mcp_SERVER_TOOL when it is always loaded
                events.append((given.get('ToolName') or step.get('tool_name').removeprefix(f'mcp_{NAME}_'), given.get('Arguments') or given, str(info.get('output') or (info.get('error') or {}).get('message', ''))))
            if row.get('result'): u = row['result']['usage']; tokens = [u['input_tokens'], u['cache_read_tokens'], u['output_tokens']]
    return events, tokens


def one(agent, model, task, seed, at, transcript, notes=None, left=None):
    """One run, from an empty folder to the check. notes: what an earlier job has left behind. left: a list for what this one leaves behind."""
    end_engine(at)
    for folder in ('home', 'work', 'gemini/config'): shutil.rmtree(at / folder, ignore_errors=True)
    (at / 'work').mkdir(parents=True)
    if notes: (at / 'home').mkdir(); (at / 'home/notes.md').write_text(notes, 'utf-8')
    environment = {**os.environ, 'OFFHANDY_HOME': str(at / 'home'), 'OFFHANDY_BENCH_HOME': str(at / 'bench'), 'OFFHANDY_BENCH_STATE': str(at / 'state'), 'OFFHANDY_BENCH_PORT': str(8800 + zlib.crc32(model.encode()) % 190),
                   'OFFHANDY_BENCH_DOWNLOADS': str(at)}
    for name in [name for name in environment if name.startswith(('CLAUDE', 'ANTHROPIC'))]: del environment[name]  # when an agent has started this program
    tasks = lambda *argv: json.loads(subprocess.run([sys.executable, REPO / 'benchmarks/tasks.py', *argv], env=environment, capture_output=True, text=True, encoding='utf-8', check=True, timeout=120).stdout)
    try:
        argv, more = AGENTS[agent](model, tasks('prepare', task, '--seed', str(seed))['prompt'] + FRAME, at); begin = time.monotonic()
        child = subprocess.Popen(argv, cwd=at / 'work', env=environment | more, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        late = threading.Timer(SECONDS, lambda: subprocess.run(['taskkill', '/T', '/F', '/PID', str(child.pid)], capture_output=True)); late.start()
        out = child.stdout.read().decode('utf-8', 'replace'); child.wait(); ended = 'time' if not late.is_alive() else 'itself'; late.cancel()
        seconds = round(time.monotonic() - begin, 1); result = tasks('check', task)
        if left is not None: left.append(saved(at))
    finally: tasks('cleanup'); end_engine(at)
    pathlib.Path(f'{transcript}.jsonl').write_text(out, 'utf-8')
    events, (new, cached, written) = read(agent, [json.loads(line) for line in out.splitlines() if line.startswith('{')])
    pathlib.Path(f'{transcript}.txt').write_text('\n'.join(f'SAYS {e[1]}' if e[0] == 'says' else f'CALL {e[0]} {json.dumps(e[1], ensure_ascii=False)}\n{e[2]}' for e in events) or out, 'utf-8')
    ours = [e for e in events if e[0] == NAME]; said = [e[1] for e in events if e[0] == 'says' and e[1].strip()]
    return {'done': result['ok'], 'said': (re.findall(r'\b(DONE|FAILED)\b', said[-1]) or [None])[-1] if said else None, 'ended': ended, 'seconds': seconds, 'calls': len(ours),
            'failed_calls': sum(bool(re.search('^(FAILED|REFUSED)', e[2], re.M)) for e in ours), 'other_calls': [e[0] for e in events if e[0] != 'says' and e not in ours],
            'tokens_new': new, 'tokens_cached': cached, 'tokens_out': written, 'why': result['why']}


def saved(at):
    """The notes of the job that is over. An agent that forgets --done gets its steps written 45 seconds later."""
    file, end = at / 'home/notes.md', time.monotonic() + 60; text = lambda: file.read_text('utf-8') if file.exists() else ''
    while 'worked:' not in text() and time.monotonic() < end: time.sleep(1)
    return text()


def end_engine(at):
    """The engine of this folder and its Chrome: the next run begins with a program that has seen nothing yet."""
    subprocess.run(['powershell', '-NoProfile', '-Command', f"Get-Process {NAME} -ErrorAction SilentlyContinue | Where-Object Path -like '{at}\\*' | Stop-Process -Force"], capture_output=True)
    while (at / 'home/notes.md').exists(): shutil.rmtree(at / 'home', ignore_errors=True); time.sleep(0.2)


AGENTS = {'claude': claude, 'codex': codex, 'antigravity': antigravity}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('exe', type=pathlib.Path); parser.add_argument('--out', type=pathlib.Path, required=True); parser.add_argument('--runs', default=RUNS)
    parser.add_argument('--tasks', default='web-form,web-message,web-stay,web-documents,app-classic,app-modern'); parser.add_argument('--seed', default=1, type=int); parser.add_argument('--learn', type=int, metavar='PAIRS')
    options = parser.parse_args(); folder = options.out.with_suffix(''); folder.mkdir(parents=True, exist_ok=True); sys.stdout.reconfigure(encoding='utf-8')
    old = [json.loads(line) for line in options.out.read_text('utf-8').splitlines()] if options.out.exists() else []; ready = {(r['agent'], r['model'], r['task'], r['seed'], r.get('notes')): r for r in old}
    rounds = [(options.seed, None)] + [(options.seed + pair, notes) for pair in range(1, (options.learn or 0) + 1) for notes in (False, True)]
    for task in options.tasks.split(','):
        for run in options.runs.split(','):
            agent, _, model = run.partition(':'); at, notes = WORK / model, None
            for seed, with_notes in rounds:
                if with_notes and not notes: continue  # nothing was left behind
                row = ready.get((agent, model, task, seed, with_notes))
                if not row:
                    at.mkdir(parents=True, exist_ok=True); end_engine(at); shutil.copy(options.exe, at / f'{NAME}.exe'); left = [] if options.learn and with_notes is None else None
                    row = {'agent': agent, 'model': model, 'task': task, 'seed': seed} | ({'notes': with_notes} if options.learn else {})
                    row |= one(agent, model, task, seed, at, folder / f'{agent}.{model}.{task}.{seed}{"" if with_notes is None else ".with" if with_notes else ".without"}', notes if with_notes else None, left)
                    if left: row['left'] = left[0]
                    with options.out.open('a', encoding='utf-8') as file: file.write(json.dumps(row) + '\n')
                    print(json.dumps(row), flush=True)
                if with_notes is None: notes = row.get('left')


if __name__ == '__main__': main()
