# python mcp_tests.py --hidden OFFHANDY.EXE [CASE...]     tests the MCP server of a built offhandy.exe, first with raw messages, then on the pages in web/
# Everything runs on a Windows desktop of its own that no monitor shows, with a home folder of its own.
import base64, json, os, queue, re, shutil, struct, subprocess, sys, tempfile, threading, time
from multiprocessing.connection import Listener
import hidden
os.environ.setdefault('OFFHANDY_TEST_FOLDER', os.path.join(tempfile.gettempdir(), 'offhandy-mcp-tests'))
import web_tests as R

NEW, OLD = '2026-07-28', ['2025-11-25', '2025-06-18', '2025-03-26', '2024-11-05']
META = {'io.modelcontextprotocol/protocolVersion': NEW, 'io.modelcontextprotocol/clientCapabilities': {}}
SWITCHES = json.dumps([hidden.NO_GPU, '--disable-sync', '--lang=en-US', '--offhandy-hidden'])


class Client:
    """A program that uses the server. It speaks the newest version, or begins with initialize for an old one."""
    def __init__(self, session=None, old=None, more=()):
        env = dict(os.environ, OFFHANDY_CHROME_ARGS=json.dumps([*json.loads(SWITCHES), *more])); env.pop('CLAUDE_CODE_SESSION_ID', None)
        if session: env['CLAUDE_CODE_SESSION_ID'] = session
        self.server = subprocess.Popen([R.exe(), 'mcp'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env, creationflags=R.HIDE)
        self.lines, self.waiting, self.last, self.old = queue.Queue(), {}, 0, old
        threading.Thread(target=self.read, daemon=True).start()
        if old: self.ask('initialize', protocolVersion=old, capabilities={}, clientInfo={'name': 'test', 'version': '1'}); self.write({'jsonrpc': '2.0', 'method': 'notifications/initialized'})

    def read(self):
        for line in self.server.stdout: self.lines.put(line)

    def write(self, message):
        data = message if isinstance(message, bytes) else json.dumps(message).encode()
        self.server.stdin.write(data + b'\n'); self.server.stdin.flush()

    def next(self, seconds=5):
        """The next message of the server, or None. It must be a right one, whatever came in."""
        try: line = self.lines.get(timeout=seconds)
        except queue.Empty: return None
        message = json.loads(line.decode('utf-8'))
        assert line.endswith(b'\n') and message['jsonrpc'] == '2.0' and ('result' in message) != ('error' in message) and message.get('id', '') is not None, line
        return message

    def start(self, method, **params):
        self.last += 1
        if not self.old: params['_meta'] = META
        self.write({'jsonrpc': '2.0', 'id': self.last, 'method': method, 'params': params}); return self.last

    def wait(self, number, seconds=30):
        end = time.time() + seconds
        while number not in self.waiting:
            message = self.next(max(0.01, end - time.time()))
            if message is None: raise TimeoutError(f'no answer to request {number} in {seconds} s')
            self.waiting[message.get('id')] = message
        return self.waiting.pop(number)

    def ask(self, method, **params): return self.wait(self.start(method, **params))
    def begin(self, *args): return self.start('tools/call', name='offhandy', arguments={'args': [*args]})
    def call(self, *args): return done(self.wait(self.begin(*args)))
    def end(self):
        """Closes stdin. Returns the exit code and the seconds until the server has ended."""
        start = time.time(); self.server.stdin.close()
        return self.server.wait(10), time.time() - start


def done(answer):
    """Whether a call has failed, and its text."""
    content = answer['result']['content']
    return answer['result']['isError'], '\n'.join(part['text'] for part in content if part['type'] == 'text')


class Check:
    def __init__(self): self.bad = []
    def __call__(self, ok, what):
        if not ok: self.bad.append(str(what)[:600])


def protocol(check):
    """What a client asks before the first call, in the way of today and in the old one."""
    new = Client(); answer = new.ask('server/discover')['result']
    check(answer['supportedVersions'] == [NEW, *OLD] and 'tools' in answer['capabilities'] and answer['resultType'] == 'complete' and answer['cacheScope'] == 'private' and answer['instructions'].startswith('By default, take Offhandy first') and answer['ttlMs'] == 0, answer)
    check(answer['_meta']['io.modelcontextprotocol/serverInfo']['name'] == 'offhandy', answer)
    listed = new.ask('tools/list')['result']; tool, = listed['tools']
    check(listed['resultType'] == 'complete' and listed['cacheScope'] == 'private' and listed['ttlMs'] == 0, listed)
    check(tool['name'] == 'offhandy' and tool['inputSchema']['type'] == 'object' and tool['annotations'] == {'readOnlyHint': False, 'destructiveHint': True, 'idempotentHint': False, 'openWorldHint': True}, tool)
    check(200 < len(tool['description']) <= 2048, f'the description has {len(tool["description"])} characters, and some clients cut it after 2,048')
    check(new.ask('tools/call', name='other', arguments={})['error']['code'] == -32602, 'an unknown tool')
    check(new.ask('resources/list')['error']['code'] == -32601, 'an unknown method')
    for meta, code in ({**META, 'io.modelcontextprotocol/protocolVersion': '1900-01-01'}, -32022), ({**META, 'io.modelcontextprotocol/protocolVersion': 5}, -32022), ({'io.modelcontextprotocol/protocolVersion': NEW}, -32602), ({}, -32602):
        new.write({'jsonrpc': '2.0', 'id': 'x', 'method': 'tools/list', 'params': {'_meta': meta}}); answer = new.next()
        check(answer['id'] == 'x' and answer['error']['code'] == code, f'{meta}: {answer}')
        if code == -32022: check(answer['error']['data'] == {'supported': [NEW, *OLD], 'requested': meta['io.modelcontextprotocol/protocolVersion']}, answer)
    for wanted in *OLD, '1.0', NEW:
        old = Client(); old.old = wanted; answer = old.ask('initialize', protocolVersion=wanted, capabilities={}, clientInfo={'name': 'test', 'version': '1'})['result']
        check(answer['protocolVersion'] == (wanted if wanted in OLD else OLD[0]) and answer['serverInfo']['name'] == 'offhandy' and 'tools' in answer['capabilities'] and answer['instructions'].startswith('By default, take Offhandy first'), answer)
        old.write({'jsonrpc': '2.0', 'method': 'notifications/initialized'}); check(old.ask('ping')['result'] == {}, 'ping'); listed = old.ask('tools/list')['result']
        check(len(listed['tools']) == 1 and 'resultType' not in listed, listed); check(old.end()[0] == 0, 'the exit code')
    old = Client(); old.old = OLD[0]
    check(old.ask('ping')['result'] == {}, 'a ping before initialize'); check(old.ask('tools/list')['error']['code'] == -32602, 'no version at all')
    check(old.ask('initialize')['error']['code'] == -32602, 'initialize without a version'); old.end()
    code, seconds = new.end(); check(code == 0 and seconds < 0.3, f'it ended with {code} after {seconds:.2f} s')
    check(new.server.stderr.read() == b'', 'something on stderr')


def broken(check):
    """Whatever comes in, the server says what is wrong and goes on."""
    client = Client(); request = lambda **more: {'jsonrpc': '2.0', 'id': 7, 'method': 'tools/list', 'params': {'_meta': META}, **more}
    for line, code, id in [(b'{', -32700, None), (b'no json', -32700, None), (b'{"jsonrpc":"2.0","id":1,"method":"\xff"}', -32700, None), (b'[' * 100_000, -32700, None), (b'"text"', -32600, None), (b'5', -32600, None), (b'[]', -32600, None), (b'{}', -32600, None), (b'null', -32600, None),
                           (request(jsonrpc='1.0'), -32600, 7), (request(method=5), -32600, 7), (request(method=None), -32600, 7), (request(id=None), -32600, None), (request(id=True), -32600, None), (request(id=[1]), -32600, None), (request(id={'a': 1}), -32600, None),
                           (request(params=[1]), -32602, 7), (request(params='x'), -32602, 7), (request(id=1.5, method='x'), -32601, 1.5), (b' ' * (1 << 20) + b'{}', -32600, None), (b'{"jsonrpc":"2.0","id":1,"method":"' + b'x' * (3 << 20) + b'"}', -32600, None)]:
        client.write(line); answer = client.next(); what = str(line)[:80]
        check(answer and answer['error']['code'] == code and answer.get('id') == id and answer['error']['message'], f'{what}: {answer}')
    for line in b'', b'   ', b'\r', {'jsonrpc': '2.0', 'method': 'notifications/unknown'}, {'jsonrpc': '2.0', 'method': 'notifications/cancelled'}, {'jsonrpc': '2.0', 'method': 'notifications/cancelled', 'params': {'requestId': 99}}, {'jsonrpc': '2.0', 'id': 3, 'result': {}}:
        client.write(line)
    check(client.next(0.3) is None, 'an answer where none belongs')
    client.write([request(id='a'), request(id='b')]); check([client.next()['id'], client.next()['id']] == ['a', 'b'], 'two messages in one line')
    for arguments in {'args': 'page --list'}, {'args': None}, {'args': [None]}, {'args': [{'a': 1}]}, {'args': [['--list', True]]}, {'steps': ['page']}, [], 'page':
        client.write(request(method='tools/call', params={'name': 'offhandy', 'arguments': arguments, '_meta': META})); failed, text = done(client.next())
        check(failed and 'must be a list of words' in text and 'Nothing was done' in text, f'{arguments}: {text}')
    for more in {}, {'arguments': {}}, {'arguments': {'args': []}}: failed, text = done(client.ask('tools/call', name='offhandy', **more)); check(not failed and text == 'done (no output)', f'no args, and no window is open: {text}')
    failed, text = client.call('page', '--clik', 'x'); check(failed and 'unrecognized arguments: --clik' in text, text)
    settings = os.path.join(R.HOME, 'settings')
    with open(settings, 'w') as file: file.write('order = built-in\n')
    failed, text = client.call('page', '--list'); os.remove(settings); check(failed and text.startswith('REFUSED: The user has switched Offhandy off'), text)
    for more in [], ['xyz']: failed, text = client.call('--help', *more); check(not failed and '--wait' in text and len(text) > 5000, text)
    failed, text = client.call('--help', 'key'); check(not failed and '--key NAME' in text and 'alt+f4' in text and len(text) < 2000, text)
    check(client.ask('tools/list')['result']['tools'], 'it went on'); check(client.end()[0] == 0, 'the exit code')


def page(check):
    """A job on a page. A failed step is an error of the tool, and the page is the one of the command in Bash with the same session."""
    R.LOG.clear(); client = Client(session='test-page'); url = R.BASE + 'hard.html?case=mcp'; state = lambda: {e['k']: e['v'] for e in list(R.LOG)}
    failed, text = client.call('--open', url, '--list', 'Follow'); check(not failed and 'Button "Follow"' in text, text)
    failed, text = client.call('page', '--set', 'Full name', 'Zoë "Ada" \\ Lovelace', '--set', 'Email address', 'ada@example.com', '--click', 'Send form', '--wait', 'sent:|!error', 5)
    check(not failed and '4 steps in' in text, text); check(state().get('sent', {}).get('name') == 'Zoë "Ada" \\ Lovelace', state())
    failed, text = client.call('page', '--click', 'Nothing with this name', '--click', 'Follow'); check(failed and 'FAILED: no usable control' in text and 'follow' not in state(), text)
    code, out, _ = R.ui('page', 'page', '--list', 'Follow'); check(code == 0 and 'Button "Follow"' in out, f'the command: {out}')
    check(client.call('page', '--close') == (False, 'done (no output)'), 'a call without any text')
    failed, text = client.call('page', '--list'); check(failed and 'this session has no open page' in text, text); client.end()


def picture(check):
    """--look gives the picture itself, and a click at a place in it works. No file stays. The command gives the path of a file."""
    R.LOG.clear(); client = Client(session='test-picture'); folder = os.path.join(R.HOME, 'pictures'); shutil.rmtree(folder, ignore_errors=True)
    check(client.call('--open', R.BASE + 'hard.html?case=picture')[0] is False, 'opening'); answer = client.wait(client.begin('page', '--look'))
    failed, text = done(answer); images = [part for part in answer['result']['content'] if part['type'] != 'text']
    check(not failed and 'picture of the page: in this answer (--click "X,Y"' in text and [part['type'] for part in images] == ['image'] and images[0]['mimeType'] == 'image/png', text)
    data = base64.b64decode(images[0]['data'], validate=True); size = struct.unpack('>II', data[16:24])
    check(data[:8] == b'\x89PNG\r\n\x1a\n' and data[-8:-4] == b'IEND' and 300 < max(size) <= 1400 and len(data) > 3000, f'{len(data)} bytes, {size}'); check(not os.listdir(folder), os.listdir(folder))
    failed, text = client.call('page', '--click', f'{size[0] // 2},{size[1] // 2}'); check(not failed, text)
    code, out, _ = R.ui('picture', 'page', '--look'); file = re.search(r'picture of the page: (.+?\.png) ', out); check(code == 0 and file and os.path.getsize(file[1]) > 3000, out)
    client.call('page', '--close'); client.end()


def named(check):
    """Two agents of one conversation at the same time. With --as each has a page of its own, in the tool and in the command. Without it they share one, and the answer says so."""
    session, note = 'named', 'another run of this session is still at work'; client = Client(session='test-' + session); url = R.BASE + 'more.html?case=named'
    begun = [client.begin('--as', name, '--open', f'{url}&title={name}', '--set', 'Amount', 10 + i, '--wait', 'Never shown', 2) for i, name in enumerate(('One', 'two'))]
    for number in begun: failed, text = done(client.wait(number)); check(failed and 'Never shown' in text and note not in text, text)
    for i, name in enumerate(('one', 'two')):
        failed, text = client.call(f'--as={name}', 'page', '--list', 'Amount'); check(not failed and f'= {10 + i}' in text, text)
        code, out, _ = R.ui(session, '--as', name.upper(), 'page', '--list', 'Amount'); check(code == 0 and f'= {10 + i}' in out, out)
    failed, text = client.call('page', '--list'); check(failed and 'this session has no open page' in text, f'without a name: {text}')
    for name in 'one', 'two': client.call('--as', name, 'page', '--close')
    check(client.call('--open', url)[0] is False, 'opening'); first = client.begin('page', '--wait', 'Never shown', 2); time.sleep(.5)
    failed, text = client.call('page', '--list', 'Amount'); check(not failed and text.startswith(note) and '--as NAME' in text and text.count(note) == 1, text)
    check(note not in done(client.wait(first))[1], 'the first run got the note too'); check(note not in client.call('page', '--list', 'Amount')[1], 'nobody else is at work any more')
    every = client.begin('page', '--wait', 'Never shown', 2, '--every', 1, 0.05); time.sleep(.5)
    check(note not in client.call('page', '--list', 'Amount')[1], '--every leaves the session to others'); client.wait(every); client.call('page', '--close')
    for thread in 'a', 'b': code, out, _ = R.ui(session, '--open', f'{url}&title={thread}', '--set', 'Amount', '2' + str(ord(thread)), CODEX_THREAD_ID=thread); check(code == 0, out)
    for thread in 'a', 'b': code, out, _ = R.ui(session, 'page', '--list', 'Amount', '--close', CODEX_THREAD_ID=thread); check(code == 0 and f'= 2{ord(thread)}' in out, f'conversation {thread} of Codex has no page of its own: {out}')
    for wrong in ['--as'], ['--as', '--list'], ['--as', ' '], ['--as='], ['--as', '-x']:
        failed, text = client.call(*wrong); check(failed and text == 'FAILED: argument --as: a name must follow, and then the window and the steps', f'{wrong}: {text}')
        code, out, _ = R.ui(session, *wrong); check(code == 1 and out.strip() == text, f'{wrong}: {out}')
    check('unrecognized arguments: --as' in client.call('page', '--as', 'one')[1], 'not at the front'); check(client.call('--as', 'one', '--version')[1].startswith('offhandy '), 'the version'); client.end()


def doctor(check):
    """What it says when all is well, with a home folder that is a file, without an engine that starts, and next to another copy."""
    def installed(program):  # as the program looks for it: for all users first, then for this one
        for root in R.winreg.HKEY_LOCAL_MACHINE, R.winreg.HKEY_CURRENT_USER:
            try: return os.path.isfile(R.winreg.QueryValue(root, rf'SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{program}.exe'))
            except OSError: pass
    browsers = [name for name, program in (('Chrome', 'chrome'), ('Edge', 'msedge'), ('Brave', 'brave')) if installed(program)]
    def ask(program=R.exe(), **env):
        run = subprocess.run([program, 'doctor'], capture_output=True, text=True, encoding='utf-8', env={**os.environ, **env}, timeout=40, creationflags=R.HIDE); lines = run.stdout.splitlines()
        theirs = re.findall(r"^ok       the user's own (\w+): remote debugging is (?:on|off), ", run.stdout, re.M); check(theirs == browsers, f'a line for each of {browsers}, not for {theirs}')
        rest = len(lines) - len(theirs); check(6 <= rest <= 8, f'{rest} lines beside those of the browsers, not 6 and at most 2 notes')
        check(max(map(len, lines)) < 260 and not run.stderr and re.match(r'offhandy \d+\.\d+\.\d+, built for tests: .*offhandy\.exe$', lines[0], re.I), f'{run.stdout} {run.stderr}'); return run.returncode, run.stdout
    before = sorted(os.listdir(R.HOME)); code, out = ask(); client = Client(); failed, text = client.call('doctor'); client.end()
    check(not failed and len(text.splitlines()) == len(out.splitlines()) and 'ok       the engine answers' in text, f'through the tool: {text}')
    check(code == 0 and re.search(r'^ok       the engine answers, after \d', out, re.M) and re.search(r'^ok       Chrome \d+\.\d+\.\d+\.\d+ for Offhandy.s own window$', out, re.M) and f'ok       {R.HOME} can be written' in out and re.search(r'^ok       .*screen', out, re.M) and re.search(r'^ok       the real mouse and keyboard \(offhandy hands\): (not )?allowed.* the empty file .*\\hands$', out, re.M) and 'PROBLEM' not in out, out)
    check(sorted(os.listdir(R.HOME)) == before, f'it left something: {os.listdir(R.HOME)}'); copy = R.copy('doctor-copy'); code, out = ask(R.exe(copy), OFFHANDY_HOME=copy)
    check(code == 0 and re.search(r'^note     another version runs too: .*offhandy\.exe( and \d+ more)?\. Only one', out, re.M), out); R.end_engines(copy)
    broken = os.path.join(R.WORK, 'home-is-a-file'); open(broken, 'w').close(); code, out = ask(OFFHANDY_HOME=broken)
    check(code == 1 and re.search(r'^PROBLEM  cannot write in .*home-is-a-file: .*OFFHANDY_HOME$', out, re.M) and 'ok       the engine answers' in out, out)
    copy = R.copy('doctor-copy')
    for _ in range(5):  # this pipe takes one caller, and the doctor of a test beside this one also looks at every pipe
        with Listener(r'\\.\pipe\\' + R.pipe_of(copy)): code, out = ask(R.exe(copy), OFFHANDY_HOME=copy)
        if 'the engine is busy' not in out: break
    check(code == 1 and re.search(r'^PROBLEM  another program has made the pipe of the engine.* Task Manager', out, re.M) and f'ok       {copy} can be written' in out, out)


def config(check):
    """An agent sees the settings, and only the user changes them. The order stands in the text of the tool."""
    client = Client(); failed, text = client.call('config'); check(not failed and all(f'\n{key} = ' in text for key in ('order', 'browser', 'own-browser', 'learn', 'view')), text)
    failed, text = client.call('config', 'own-browser', R.exe()); check(failed and 'only the user changes a setting' in text and 'auto' in client.call('config', 'own-browser')[1], text)
    failed, text = client.call('config', 'where', 'front'); check(not failed and text.strip() == 'where = front', text); check(client.call('config', 'where', 'default')[0] is False, 'where = default')
    code, out, _ = R.ui('config', 'config', 'order', 'built-in,', 'offhandy'); check(code == 0 and out.strip() == 'order = built-in, offhandy', out)
    tool, = client.ask('tools/list')['result']['tools']; first = tool['description'].splitlines()[0]; check(first.startswith('Take the built-in') and len(tool['description']) <= 2048 and client.call('config', 'order')[1] == first and first in R.ui('config', 'config', 'order')[1], first)
    R.ui('config', 'config', 'order', 'built-in'); code, out, _ = R.ui('config', '--open', R.BASE + 'events.html'); failed, text = client.call(); check(code == 1 and failed and out.strip() == text and text.startswith('REFUSED: The user has switched Offhandy off'), out + text)
    R.ui('config', 'config', 'order', 'built-in,', 'offhandy'); open(os.path.join(R.HOME, 'settings'), 'a').write('browser: edge\n'); code, out, _ = R.ui('config', 'page', '--list'); check('note: the settings hold "browser: edge"' in out and 'settings hold' not in R.ui('config', 'page', '--list')[1], out)
    failed, text = client.call('doctor'); check(re.search(r'^note     settings that are not the default: order = built-in, offhandy; "browser: edge" counts as the default$', text, re.M), text); os.remove(os.path.join(R.HOME, 'settings')); client.end()


def asks_where(check):
    """The question where Offhandy works is no error for the client. It comes once, and no more after the answer."""
    client = Client(more=['--offhandy-asks']); failed, text = client.call('--open', R.BASE + 'more.html'); check(not failed and text.startswith('ASK THE USER FIRST') and 'In front:' in text, text)
    failed, text = client.call('config', 'where', 'background'); check(not failed and text.strip() == 'where = background', text)
    failed, text = client.call('--open', R.BASE + 'more.html'); check(not failed and 'ASK THE USER' not in text, text); client.call('page', '--close'); client.end()
    other = Client(more=['--offhandy-asks']); failed, text = other.call('--open', R.BASE + 'more.html'); check(not failed and 'ASK THE USER' not in text, text); other.call('page', '--close'); other.call('config', 'where', 'default')
    failed, text = other.call('--open', R.BASE + 'more.html'); check('ASK THE USER FIRST' in text, text); other.end()


def two(check):
    """Two servers without a session never share a page."""
    clients = Client(), Client(old=OLD[0]); url = R.BASE + 'more.html?case=two'
    for i, client in enumerate(clients): failed, text = client.call('--open', f'{url}&title={i}', '--set', 'Amount', 10 + i); check(not failed, text)
    begun = [client.begin('page', '--list', 'Amount') for client in clients]
    for i, client in enumerate(clients): failed, text = done(client.wait(begun[i])); check(not failed and f'= {10 + i}' in text, text)
    for client in clients: check(client.call('page', '--close')[0] is False, 'closing'); client.end()


def cancelled(check):
    """During a long wait the server answers a ping. A cancelled call gets no answer, its later steps do not happen, and the session is free at once."""
    R.LOG.clear(); client = Client(old=OLD[1]); check(client.call('--open', R.BASE + 'hard.html?case=cancel')[0] is False, 'opening')
    number = client.begin('page', '--wait', 'Never shown', 20, '--click', 'Follow'); time.sleep(.5); start = time.time()
    check(client.ask('ping')['result'] == {} and time.time() - start < .2, f'the ping took {time.time() - start:.2f} s')
    start = time.time(); client.write({'jsonrpc': '2.0', 'method': 'notifications/cancelled', 'params': {'requestId': number, 'reason': 'test'}})
    failed, text = client.call('page', '--list', 'Follow'); seconds = time.time() - start
    check(not failed and seconds < 2, f'the next call needed {seconds:.2f} s: {text}'); check(client.next(1) is None and not client.waiting, 'the cancelled call got an answer')
    check('follow' not in [e['k'] for e in R.LOG], 'a step after the cancelled one'); client.call('page', '--close'); client.end()


def ended(check):
    """The client closes stdin during a wait: the server ends at once, and the later steps do not happen."""
    R.LOG.clear(); client = Client(session='test-ended'); check(client.call('--open', R.BASE + 'hard.html?case=ended')[0] is False, 'opening')
    client.begin('page', '--wait', 'Never shown', 20, '--click', 'Follow'); time.sleep(.5); code, seconds = client.end()
    check(code == 0 and seconds < 2, f'it ended with {code} after {seconds:.2f} s')
    start = time.time(); code, out, _ = R.ui('ended', 'page', '--list', 'Follow'); check(code == 0 and time.time() - start < 2, f'the session is not free: {time.time() - start:.1f} s, {out}')
    check('follow' not in [e['k'] for e in R.LOG], 'a step after the end'); R.ui('ended', '--close')


def many(check):
    """More calls at the same time than the server takes: the others are refused, and all get an answer."""
    client = Client(); check(client.call('--open', R.BASE + 'hard.html?case=many')[0] is False, 'opening')
    numbers = [client.begin('page', '--wait', 'Never shown', 0.2) for _ in range(20)]; texts = [done(client.wait(number, 40))[1] for number in numbers]
    refused = sum('too many calls' in text for text in texts); check(refused == 4, f'{refused} of 20 were refused'); client.call('page', '--close'); client.end()


CASES = {f.__name__: f for f in (protocol, broken, page, picture, named, two, cancelled, ended, many, doctor, config, asks_where)}

if __name__ == '__main__':
    a = sys.argv[1:]
    if a == ['--cases']: print(*CASES); sys.exit()
    if '--hidden' in a: a.remove('--hidden'); hidden.run(__file__, a, R.WORK, 600)
    if a[:1] != ['--log']: sys.exit('only with --hidden: nothing may appear on the screen of the user')
    sys.stdout = sys.stderr = open(a[1], 'a', encoding='utf-8', buffering=1); tool, *names = a[2:]; good = 0
    names = [n for n in CASES if not names or any(re.fullmatch(p, n) for p in names)]; R.install(tool)
    try:
        R.ui('keeper', '--open', R.BASE + 'keeper.html')  # a Chrome with a new profile needs up to 36 s to end, so it stays for all cases
        for name in names:
            check, start = Check(), time.time()
            try: CASES[name](check)
            except Exception as error: check(False, f'{type(error).__name__}: {error}')
            good += not check.bad; print(f'{"FAIL" if check.bad else "PASS"} {name} {1000 * (time.time() - start):.0f} ms' + ''.join(f'\n     - {what}' for what in check.bad), flush=True)
    finally: R.stop()
    print(f'{good} passed, {len(names) - good} failed'); sys.exit(good != len(names))
