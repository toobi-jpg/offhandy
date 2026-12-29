"""How long the tools take by themselves, without an agent. Every small action goes through the tool as an agent calls it: a command-line tool starts anew
for each call, an MCP server keeps running.
  python speed.py [--tools A,B] [--times 20]     runs in the test VM, one line of JSON for each tool and action
Each action takes as few calls as the tool allows, and "way" says what they do: some tools do more in a call than others.
After each action the page or the window is asked whether it really happened. The time of that is not counted."""
import argparse, ctypes, http.server, json, os, pathlib, queue, re, statistics, subprocess, sys, tempfile, threading, time, tomllib
from ctypes import wintypes

HERE = pathlib.Path(__file__).resolve().parent
HOME = pathlib.Path(os.environ.get('OFFHANDY_BENCH_HOME') or tempfile.mkdtemp())
FIELDS = ['First name', 'Last name', 'Street', 'City', 'Postcode', 'Country', 'Phone', 'E-mail', 'Company', 'Role', 'Reference', 'Remark']
LETTERS = 'The quick brown fox jumps over the lazy dog while the rain falls on the old stone bridge. Nobody in the village could say when it had been built, and nobody asked. It was there, and that was enough now.'
PAGE = 'http://127.0.0.1:8766/'
HTML = ('<!doctype html><html lang="en"><title>Speed</title><h1>Speed</h1>' + ''.join(f'<p><label>{name} <input></label>' for name in FIELDS) + '<p><button>Send</button><table>'
        + ''.join(f'<tr><td>Row {n}<td>Customer {n * 7}<td><a href="#{n}">Open {n}</a>' for n in range(1, 61))
        + '</table><script>document.querySelector("button").onclick = () => fetch("/", {method: "POST", body: JSON.stringify([...document.querySelectorAll("input")].map(i => i.value))})</script></html>')
WINDOW = '''using System; using System.Drawing; using System.Linq; using System.Windows.Forms;
[assembly: System.Reflection.AssemblyTitle("Speed Window")]
static class Program {
    [STAThread] static void Main() {
        var form = new Form { Text = "Speed Window", ClientSize = new Size(700, 460), StartPosition = FormStartPosition.Manual, Location = new Point(700, 60) };
        var note = new TextBox { Multiline = true, Bounds = new Rectangle(10, 30, 330, 200), AccessibleName = "Note" };
        var count = new Button { Text = "Count", Bounds = new Rectangle(10, 240, 120, 30) };
        var shown = new Label { Text = "0", Bounds = new Rectangle(150, 247, 100, 20) };
        var list = new ListBox { Bounds = new Rectangle(360, 30, 330, 420), AccessibleName = "Items" };
        list.Items.AddRange(Enumerable.Range(1, 30).Select(n => (object)("Item " + n)).ToArray());
        count.Click += (s, e) => shown.Text = (int.Parse(shown.Text) + 1).ToString();
        form.Controls.AddRange(new Control[] { new Label { Text = "Note:", Bounds = new Rectangle(10, 8, 100, 20) }, note, count, shown, list });
        Application.EnableVisualStyles(); Application.Run(form);
    }
}'''


class Cli:
    """A command-line tool: one new process for each call."""
    def __init__(self, tool): self.program, self.environment = [os.path.expandvars(part) for part in tool['command']], {**os.environ, **tool.get('env', {})}

    def __call__(self, *argv):
        with tempfile.TemporaryFile() as output:  # not a pipe: a helper that the tool leaves running would keep it open
            code = subprocess.run([*self.program, *argv], cwd=HOME, env=self.environment, stdin=subprocess.DEVNULL, stdout=output, stderr=subprocess.STDOUT, timeout=60).returncode
            output.seek(0); text = output.read().decode('utf-8', 'replace')
        if code: raise RuntimeError(f'{argv}: {text[:300]}')
        return text

    def end(self): pass


class Mcp:
    """An MCP server on stdin and stdout, which keeps running."""
    def __init__(self, tool):
        self.child = subprocess.Popen([os.path.expandvars(part) for part in tool['start']], cwd=HOME, env={**os.environ, **tool.get('env', {})}, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        self.inbox, self.number = queue.Queue(), 0
        threading.Thread(target=lambda: [self.inbox.put(json.loads(line)) for line in self.child.stdout if line.startswith(b'{')], daemon=True).start()
        self.ask('initialize', protocolVersion='2025-06-18', capabilities={}, clientInfo={'name': 'bench', 'version': '1'})
        self.send(method='notifications/initialized')

    def send(self, **message): self.child.stdin.write(json.dumps({'jsonrpc': '2.0', **message}).encode() + b'\n'); self.child.stdin.flush()

    def ask(self, method, **params):
        self.number += 1; self.send(id=self.number, method=method, params=params)
        while True:
            message = self.inbox.get(timeout=180)  # the very first start of a tool can take more than a minute
            if 'method' in message and 'id' in message: self.send(id=message['id'], result={})
            elif message.get('id') == self.number:
                if 'error' in message: raise RuntimeError(message['error'])
                return message['result']

    def __call__(self, name, /, **arguments):  # App of Windows-MCP has an argument with the same name
        answer = self.ask('tools/call', name=name, arguments=arguments)
        text = '\n'.join(part.get('text') or part['type'] for part in answer['content'])
        if answer.get('isError'): raise RuntimeError(f'{name}: {text[:300]}')
        return text

    def end(self): self.child.stdin.close(); subprocess.run(['taskkill', '/T', '/F', '/PID', str(self.child.pid)], capture_output=True)


def page_file(answer):
    """Playwright CLI writes the page into a file and names it. An agent reads it there."""
    return (HOME / re.search(r'\]\(([^)]+\.yml)\)', answer)[1]).read_text('utf-8')


def offhandy(t, *args): return t('offhandy', args=[*args])


# How each tool does each action. t is the tool; r gives the reference that its own list has for a name.
WEB = {
    'offhandy': dict(way='The server keeps running. One call for each action. Its list stops after 150 lines, so the same call also reads the text of the page', read=lambda t: offhandy(t, 'page', '--open', PAGE, '--list', '--read'),
                    fill=lambda t, r, values: offhandy(t, 'page', *(part for pair in values.items() for part in ('--set', *pair))),
                    click=lambda t, r: offhandy(t, 'page', '--click', 'Send'), picture=lambda t: offhandy(t, 'page', '--look')),
    'playwright-mcp': dict(way='The server keeps running. One call for each action, but two to open and read a page: opening it returns only the name of a file, which an agent cannot read through the server', read=lambda t: t('browser_navigate', url=PAGE) + t('browser_snapshot'),
                           refs=r'"(?P<name>[^"\n]*)"[^\n]*?\[ref=(?P<ref>\w+)',
                           fill=lambda t, r, values: t('browser_fill_form', fields=[{'target': r[name], 'name': name, 'type': 'textbox', 'value': value} for name, value in values.items()]),
                           click=lambda t, r: t('browser_click', target=r['Send']), picture=lambda t: t('browser_take_screenshot', scale='css')),
    'playwright-cli': dict(way='Node.js starts for each call, and the browser keeps running. Opening a page writes it into a file, which is read here too. 12 calls for the 12 fields, as its skill shows it',
                           read=lambda t: page_file(t('goto', PAGE)), refs=r'"(?P<name>[^"\n]*)"[^\n]*?\[ref=(?P<ref>\w+)', first=lambda t: t('open'),
                           fill=lambda t, r, values: [t('fill', r[name], value) for name, value in values.items()], click=lambda t, r: t('click', r['Send']), picture=lambda t: t('screenshot')),
    'chrome-devtools-mcp': dict(way='The server keeps running. One call for each action, but two to open and read a page', read=lambda t: t('navigate_page', pageId=1, type='url', url=PAGE) + t('take_snapshot', pageId=1), refs=r'uid=(?P<ref>\S+) \w+ "(?P<name>[^"\n]*)"',
                                fill=lambda t, r, values: t('fill_form', pageId=1, elements=[{'uid': r[name], 'value': value} for name, value in values.items()]),
                                click=lambda t, r: t('click', pageId=1, uid=r['Send']), picture=lambda t: t('take_screenshot', pageId=1)),
    'agent-browser': dict(way='A native program starts for each call, and the browser keeps running. One call for each action: its command batch opens and reads the page, and fills the 12 fields',
                          read=lambda t: t('batch', f'open {PAGE}', 'snapshot'), refs=r'"(?P<name>[^"\n]*)"[^\n]*?\bref=(?P<ref>e\d+)',
                          fill=lambda t, r, values: t('batch', *(f'fill @{r[name]} "{value}"' for name, value in values.items())), click=lambda t, r: t('click', '@' + r['Send']), picture=lambda t: t('screenshot')),
}


def cua(t, **arguments):
    """Cua Driver wants the number of the last view with each action."""
    if 'actions' in arguments: arguments['view'] = t.view
    answer = t('computer', **arguments); t.view = int(re.search(r'Current view (\d+)', answer)[1])
    return answer


DESKTOP = {
    'offhandy': dict(way='The server keeps running. It clicks and writes through the interface for screen readers (UI Automation), all letters at once', read=lambda t: offhandy(t, 'Speed Window', '--list'), click=lambda t, r: offhandy(t, 'Speed Window', '--click', 'Count'),
                    write=lambda t, r: offhandy(t, 'Speed Window', '--set', 'Note', LETTERS), picture=lambda t: offhandy(t, 'Speed Window', '--look')),
    'cua-driver': dict(way='The server keeps running. Each answer also holds the new state of the window. The text is set at once', first=lambda t, pid: t('apps', select=pid), read=lambda t: cua(t), click=lambda t, r: cua(t, actions=[{'click': {'name': 'Count'}}]),
                       write=lambda t, r: cua(t, actions=[{'set': {'name': 'Note', 'value': LETTERS}}]), picture=lambda t: cua(t, image_only=True)),
    'windows-mcp': dict(way='The server keeps running. It lists only the controls of the window in front, so the window was brought there before. It clicks with the real mouse, and types letter by letter with real keys', first=lambda t, pid: t('App', mode='switch', name='Speed Window'), read=lambda t: t('Snapshot'), refs=r'\[#(?P<ref>\d+)\] \(\d+,\d+\) [\w ]+ \\?"(?P<name>[^"\\]*)', click=lambda t, r: t('Click', label=int(r['Count'])),
                        write=lambda t, r: t('Type', label=int(r['Note']), text=LETTERS, clear=True), picture=lambda t: t('Screenshot')),
    'ok-use': dict(way='The server keeps running. It clicks and writes through the interface for screen readers or window messages. The text is set at once', read=lambda t: t('find_elements', window='Speed Window'), refs=r'(?P<ref>e\d+) \w+ \\?"(?P<name>[^"\\]*)',
                   click=lambda t, r: t('element_action', element=r['Count'], action='invoke'), write=lambda t, r: t('element_action', element=r['Note'], action='set_value', value=LETTERS), picture=lambda t: t('screenshot', window='Speed Window')),
    'openskydive': dict(way='The server keeps running. Each answer also holds all controls of the window. It has no step that sets a text at once, so it types letter by letter', read=lambda t: t('observe', app='speed-window'), click=lambda t, r: t('act', app='speed-window', steps=[{'click': 'Count'}]),
                        write=lambda t, r: t('act', app='speed-window', steps=[{'click': 'Note'}, {'type': LETTERS}]), picture=lambda t: t('observe', app='speed-window', screenshot=True)),
}


def happened(ready, what, seconds=3):
    """Waits a moment for the trace that the action leaves."""
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if ready(): return
        time.sleep(0.02)
    raise RuntimeError(f'did not happen: {what}')


def picture(text, since):
    """An image in the answer, or the path of one that is new."""
    paths = [HOME / path for path in re.findall(r'[^\s"\'()\[\]]+\.(?:png|jpe?g|webp)', text)]
    return 'image' in text.split('\n') or any(path.exists() and path.stat().st_mtime >= since for path in paths)


class Clock:
    def __init__(self, tool, kind, way): self.tool, self.kind, self.way, self.times, self.faults = tool, kind, way, {}, {}

    def __call__(self, action, work, check):
        if len(self.faults.get(action, [])) > 4: return None  # it does not work with this tool: no reason to wait for it 20 times
        begin = time.perf_counter()
        try:
            answer = work(); took = (time.perf_counter() - begin) * 1000
            check(answer); self.times.setdefault(action, []).append(round(took, 1)); return answer
        except (RuntimeError, KeyError, TypeError, OSError, queue.Empty, subprocess.TimeoutExpired) as problem:
            self.faults.setdefault(action, []).append(f'{type(problem).__name__}: {problem}'[:300])

    def undo(self, action, fault):
        """What looked done was not."""
        if self.times.get(action): self.times[action].pop(); self.faults.setdefault(action, []).append(fault[:300])

    def lines(self):
        for action in dict.fromkeys([*self.times, *self.faults]):
            times, faults = self.times.get(action, []), self.faults.get(action, [])
            numbers = {'median': round(statistics.median(times), 1), 'p95': round(statistics.quantiles(times, n=20, method='inclusive')[-1], 1)} if len(times) > 1 else {}
            yield json.dumps({'tool': self.tool, 'kind': self.kind, 'action': action, **numbers, 'done': len(times), 'failed': len(faults), 'fault': faults[0] if faults else None, 'way': self.way, 'ms': times})


def sees(text, *words):
    if missing := [word for word in words if word not in text]: raise RuntimeError(f'not in the answer: {missing} {text[:200]}')


def references(how, text): return {m['name']: m['ref'] for m in re.finditer(how['refs'], text)} if 'refs' in how else None


def web(name, tool, times):
    how, sent = WEB[name], queue.Queue(); clock = Clock(name, 'web', how['way'])

    class Page(http.server.BaseHTTPRequestHandler):
        def do_GET(self): self.send_response(200); self.send_header('Content-Type', 'text/html; charset=utf-8'); self.end_headers(); self.wfile.write(HTML.encode())
        def do_POST(self): sent.put(json.loads(self.rfile.read(int(self.headers['Content-Length'])))); self.send_response(204); self.end_headers()
        def log_message(self, *_): pass
    server = http.server.ThreadingHTTPServer(('127.0.0.1', 8766), Page); threading.Thread(target=server.serve_forever, daemon=True).start()
    if 'first' in how: clock('start', lambda: how['first'](tool), lambda _: None)
    for n in range(-1, times):  # the first round starts the browser: it does not count
        if n == 0: clock = Clock(name, 'web', how['way'])
        values, got, since = {field: f'{field} {n}' for field in FIELDS}, [], time.time()
        text = clock('open and read a page', lambda: how['read'](tool), lambda text: sees(text, 'Row 60', *FIELDS)) or ''
        refs = references(how, text)
        clock('fill 12 fields', lambda: how['fill'](tool, refs, values), lambda _: None)
        clock('click a button', lambda: how['click'](tool, refs), lambda _: got.append(sent.get(timeout=3)))  # the page sends what its fields hold
        if got and got[0] != [*values.values()]: clock.undo('fill 12 fields', f'the page got {got[0]}')
        clock('picture', lambda: how['picture'](tool), lambda text: happened(lambda: picture(text, since), text[:200]))
    server.shutdown(); server.server_close()
    return clock


def controls(title):
    """The controls of the window with this title, asked for outside of the tool."""
    user32, found = ctypes.windll.user32, []
    user32.EnumChildWindows(wintypes.HWND(user32.FindWindowW(None, title)), ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)(lambda control, _: found.append(wintypes.HWND(control)) or True), 0)
    return found


def text_of(control):
    text = ctypes.create_unicode_buffer(4000); ctypes.windll.user32.SendMessageW(control, 0x0D, 4000, text); return text.value  # WM_GETTEXT


def desktop(name, tool, times):
    source, program = HOME / 'speed-window.cs', HOME / 'speed-window.exe'; source.write_text(WINDOW, 'utf-8')
    compiler = pathlib.Path(os.environ['SystemRoot'], r'Microsoft.NET\Framework64\v4.0.30319\csc.exe')
    subprocess.run([compiler, '/nologo', '/target:winexe', f'/out:{program}', source], check=True, capture_output=True)
    child = subprocess.Popen([program]); happened(lambda: len(controls('Speed Window')) == 5, 'the window', 60); time.sleep(1)  # the first start of a new program takes long
    how = DESKTOP[name]; clock = Clock(name, 'desktop', how['way']); _, note, _, count, _ = controls('Speed Window')
    if 'first' in how: clock('start', lambda: how['first'](tool, child.pid), lambda _: None)
    for n in range(-1, times):  # the first round does not count, as for the websites
        if n == 0: clock = Clock(name, 'desktop', how['way'])
        ctypes.windll.user32.SendMessageW(note, 0x0C, 0, ''); before, since = int(text_of(count)), time.time()  # WM_SETTEXT
        refs = references(how, clock('list the controls of a window', lambda: how['read'](tool), lambda text: sees(text, 'Count', 'Note', 'Item 1')) or '')
        clock('click a button', lambda: how['click'](tool, refs), lambda _: happened(lambda: int(text_of(count)) == before + 1, 'the click'))
        clock('write 200 letters', lambda: how['write'](tool, refs), lambda _: happened(lambda: text_of(note) == LETTERS, 'the text'))
        clock('picture', lambda: how['picture'](tool), lambda text: happened(lambda: picture(text, since), text[:200]))
    child.kill()
    return clock


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--tools'); parser.add_argument('--times', type=int, default=20); options = parser.parse_args()
    sys.stdout.reconfigure(encoding='utf-8'); HOME.mkdir(parents=True, exist_ok=True)
    sweep = lambda *argv: subprocess.run([sys.executable, HERE / 'vm' / 'sweep.py', *argv], check=True, stdout=subprocess.DEVNULL)
    sweep('mark')
    for kind, how, work in ('web', WEB, web), ('desktop', DESKTOP, desktop):
        for name in how:
            if options.tools and name not in options.tools.split(','): continue
            definition = tomllib.loads((HERE / 'tools' / f'{name}.toml').read_text('utf-8')); tool = (Cli if 'command' in definition else Mcp)(definition)
            for line in work(name, tool, options.times).lines(): print(line, flush=True)
            tool.end(); sweep('sweep', json.dumps({str(HOME): [], **definition.get('fresh', {})}))


if __name__ == '__main__': main()
