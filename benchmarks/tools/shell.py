"""Gives an agent one command-line tool in the test VM. As in Claude Code, Bash runs it and Read shows a picture or a text that it has saved.
  python shell.py NAME GUIDE PROGRAM ARGS...     an MCP server on stdin and stdout. The agent types NAME, which starts PROGRAM ARGS.
                                                 GUIDE is the folder of the tool's skill, or "-". %VARIABLES% are replaced
There is no real bash behind it. So no other program runs here, and the files of the task cannot be read: the agents whose tool is an MCP server cannot look at the disk either."""
import base64, json, os, pathlib, re, subprocess, sys, tempfile, time

NAME, GUIDE, *PROGRAM = map(os.path.expandvars, sys.argv[1:])
START, WORK, USER = time.time() - 1, pathlib.Path.cwd().resolve(), pathlib.Path.home().resolve()
PICTURES = {'.png': 'image/png', '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg', '.webp': 'image/webp', '.gif': 'image/gif'}
TEXTS = {'.yml', '.yaml', '.md', '.txt', '.json', '.html', '.log'}
LONGEST = 30_000  # characters of an answer, as in Claude Code

# The parts of a command line, as bash reads them
JOINT = re.compile(r'&&|\|\||;|\n')
SILENT = re.compile(r'[1&]?>\s*/dev/null')
GAP = re.compile(r'[ \t\r]+|\\\r?\n|2>&1|2>\s*/dev/null|#[^\n]*')
PIECE = re.compile(r'''\$'(?P<codes>(?:\\.|[^'\\])*)'|'(?P<raw>[^']*)'|"(?P<text>(?:\\.|[^"\\`$]|\$(?!\())*)"|\\(?P<one>.)|(?P<plain>(?:[^\s;&|<>()`$'"\\]|\$(?![('"]))+)''', re.S)
INNER = re.compile(r'\\([$`"\\])|\\\n|\$(?:([A-Za-z_]\w*)|\{([A-Za-z_]\w*)\})')
CODE = re.compile(r'\\(?:x([0-9a-fA-F]{1,2})|u([0-9a-fA-F]{1,4})|(.))', re.S)
CODES = {'n': '\n', 'r': '\r', 't': '\t', '\\': '\\', "'": "'", '"': '"'}

TOOLS = [
    {'name': 'Bash', 'description': f"Runs command lines of {NAME} on the PC and returns their output. Quotes, $'...', variables, new lines, ;, && and || work as in bash. "
                                    f'Only {NAME}, echo and sleep can be used: no other programs, and no pipes, loops, $(...) or files with > and <.', 'inputSchema': {
        'type': 'object', 'required': ['command'], 'properties': {
            'command': {'type': 'string'}, 'timeout': {'type': 'number', 'description': 'Milliseconds, at most 120000, which is also the default'}}}},
    {'name': 'Read', 'description': f'Shows a picture (PNG, JPEG, WebP, GIF) or a text file that {NAME} has saved on the PC since you began, or a file of its guide.', 'inputSchema': {
        'type': 'object', 'required': ['file_path'], 'properties': {
            'file_path': {'type': 'string'}, 'offset': {'type': 'number', 'description': 'The first line to show'}, 'limit': {'type': 'number', 'description': 'How many lines to show'}}}}]


def native(path): return re.sub(r'^/([a-zA-Z])/', lambda m: f'{m[1].upper()}:/', path)  # /c/... is how bash writes C:\..., and it changes that for each program


def value(piece, known):
    """What a part of a word stands for."""
    kind, words = piece.lastgroup, piece[piece.lastgroup]
    if kind == 'codes': return CODE.sub(lambda m: chr(int(m[1] or m[2], 16)) if m[1] or m[2] else CODES.get(m[3], m[0]), words)
    return words if kind in ('raw', 'one') else INNER.sub(lambda m: m[1] or known.get(m[2] or m[3], ''), words)


def parse(line):
    """[(what stands before the command, its words, whether its output is thrown away)]"""
    line += '\n'; commands, words, joint, silent, known, at = [], [], ';', False, {**os.environ, 'HOME': str(USER)}, 0
    while at < len(line):
        if found := JOINT.match(line, at):
            while words and (name := re.match(r'([A-Za-z_]\w*)=', words[0])): known[name[1]] = words.pop(0)[name.end():]
            if words: commands.append((joint, words, silent))
            if words or joint in ';\n': joint = found[0]
            words, silent = [], False
        elif found := SILENT.match(line, at): silent = True
        elif not (found := GAP.match(line, at)):
            word, begin = '', at
            while piece := PIECE.match(line, at): word += value(piece, known); at = piece.end()
            if at == begin: raise ValueError(f'this part does not work here: {line[at:at + 30].strip()}')
            words.append(native(word)); continue
        at = found.end()
    for _, words, _ in commands:
        if words[0] not in (NAME, 'echo', 'sleep'): raise ValueError(f'{words[0]} cannot be used here, only {NAME}')
    return commands


def start(arguments, seconds):
    """(exit code, output) of the tool. Without a code it did not end in time."""
    with tempfile.TemporaryFile() as output:  # not a pipe: a helper that the tool leaves running would keep a pipe open
        child = subprocess.Popen([*PROGRAM, *arguments], stdin=subprocess.DEVNULL, stdout=output, stderr=subprocess.STDOUT)
        try: code = child.wait(max(seconds, 0))
        except subprocess.TimeoutExpired: subprocess.run(['taskkill', '/T', '/F', '/PID', str(child.pid)], capture_output=True); code = None
        output.seek(0); return code, output.read().decode('utf-8', 'replace').replace('\r\n', '\n')


def text(words, failed=False):
    if len(words) > LONGEST: words = f'{words[:LONGEST // 2]}\n\n... [{len(words) - LONGEST} characters left out] ...\n\n{words[-LONGEST // 2:]}'
    return {'content': [{'type': 'text', 'text': words}], 'isError': failed}


def bash(command, timeout=120_000):
    try: commands = parse(command)
    except ValueError as problem: return text(f'Nothing was run: {problem}')  # our rule, not a failure of the tool
    end, code, shown = time.monotonic() + min(timeout, 120_000) / 1000, 0, ''
    for joint, (name, *arguments), silent in commands:
        if joint == '&&' and code or joint == '||' and not code: continue
        left = end - time.monotonic()
        if name == 'echo': code, output = 0, ' '.join(arguments) + '\n'
        elif name == 'sleep': long = float(arguments[0].rstrip('s')); time.sleep(max(0, min(left, long))); code, output = 0 if long < left else None, ''
        else: code, output = start(arguments, left)
        if not silent: shown += output
        if code is None: return text(f'Command timed out\n{shown}'.strip(), True)
    return text(f'Exit code {code}\n{shown}'.strip(), True) if code else text(shown.strip() or '(no output)')


def read(file_path, offset=1, limit=2000):
    path = pathlib.Path(native(file_path)).resolve(); kind = PICTURES.get(path.suffix.lower())
    guide = GUIDE != '-' and path.is_relative_to(pathlib.Path(GUIDE).resolve())
    inside = lambda *folders: any(path.is_relative_to(folder) for folder in folders)
    saved = path.stat().st_mtime >= START and (kind or path.suffix.lower() in TEXTS) and inside(WORK, USER) and not inside(WORK / 'files', USER / 'Downloads')
    if not guide and not saved: return text(f'{file_path} cannot be shown: Read is only for the pictures and texts that {NAME} has saved since you began')
    if kind: return {'content': [{'type': 'image', 'mimeType': kind, 'data': base64.b64encode(path.read_bytes()).decode()}], 'isError': False}
    return text('\n'.join(path.read_text('utf-8', 'replace').splitlines()[int(offset) - 1:][:int(limit)]))


def answer(method, params):
    if method == 'initialize':
        return {'protocolVersion': params['protocolVersion'], 'capabilities': {'tools': {}}, 'serverInfo': {'name': 'shell', 'version': '1'}}
    if method == 'tools/list': return {'tools': TOOLS}
    if method == 'tools/call':
        try: return {'Bash': bash, 'Read': read}[params['name']](**params['arguments'])
        except (OSError, TypeError, KeyError, ValueError, IndexError) as problem: return text(repr(problem), True)
    return {}


for line in sys.stdin.buffer:
    message = json.loads(line)
    if 'id' in message and 'method' in message:
        sys.stdout.buffer.write(json.dumps({'jsonrpc': '2.0', 'id': message['id'], 'result': answer(message['method'], message.get('params') or {})}).encode() + b'\n')
        sys.stdout.buffer.flush()
