"""Checks and prints the messages that the engine sends to the live view in a real run. A small program that the engine starts as the
view writes them down and passes them on."""
from view_engine import *

SPY = """using System; using System.Diagnostics; using System.IO;
class Spy { static void Main() {
  string here = AppDomain.CurrentDomain.BaseDirectory; byte[] b = new byte[65536]; int n;
  ProcessStartInfo start = new ProcessStartInfo(here + "real.exe", "--view") { UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true };
  Stream input = Console.OpenStandardInput(), view = Process.Start(start).StandardInput.BaseStream;
  using (FileStream log = new FileStream(here + "view.log", FileMode.Append, FileAccess.Write, FileShare.Read))
    while ((n = input.Read(b, 0, b.Length)) > 0) { log.Write(b, 0, n); log.Flush(); view.Write(b, 0, n); view.Flush(); }
} }"""


def spy():
    """The engine starts its own file as the view. So the spy takes the place of that file when Windows has loaded the engine, but before it runs: later that
    would be an update, and the engine would end."""
    file, real, made = R.exe(), os.path.join(os.path.dirname(R.exe()), 'real.exe'), os.path.join(R.WORK, 'spy.exe')
    subprocess.run(['powershell', '-NoProfile', '-Command', f"Add-Type -OutputType ConsoleApplication -OutputAssembly '{made}' -TypeDefinition ([Console]::In.ReadToEnd())"], input=SPY, text=True, check=True, creationflags=R.HIDE)
    engine = subprocess.Popen([file, '--engine'], env=ENV, creationflags=R.HIDE | 4)  # 4: it does not run yet
    os.rename(file, real); shutil.move(made, file); ctypes.windll.ntdll.NtResumeProcess(ctypes.c_void_p(int(engine._handle)))


def tell(*steps):
    """A run as the client does it. The client itself would look for an engine that runs from its own file, and that has another name now."""
    pipe, end = R.pipe_of(), time.time() + 5
    while pipe not in os.listdir('//./pipe/') and time.time() < end: time.sleep(.02)
    with open('//./pipe/' + pipe, 'r+b', buffering=0) as engine:
        engine.write(json.dumps(dict(session='view-test', argv=steps, chrome=[R.hidden.NO_GPU, '--disable-sync', '--lang=en-US'])).encode() + b'\n')
        return b''.join(iter(lambda: engine.read(9999), b'')).decode()


def test():
    print(tell('--open', URL, '--set', 'Full name', 'Ada Lovelace', '--type', 'Email address', 'ada@example.com', '--set', 'Newsletter', 'on', '--click', 'Strict button'))
    time.sleep(1.5); page = state()[1]
    print([(name, rect(h)) for name, h in layers_there().items()])
    log = open(os.path.join(R.HOME, 'bin', 'view.log'), encoding='utf-8').read(); print(log)
    sent = [json.loads(line) for line in log.splitlines()]; steps = [m for m in sent if m['op'] == 'step']; ends = {m['n']: m['ok'] for m in sent if m['op'] == 'end'}
    check('a message for each step', [m['kind'] for m in steps] == ['open', 'type', 'type', 'type', 'click'] and [m['verb'] for m in steps] == ['Open', 'Set', 'Type in', 'Set', 'Click'], steps)
    check('each step ends well', ends == {m['n']: True for m in steps}, ends)
    check('a place for each control', {m['n'] for m in sent if m['op'] == 'rect'} == {m['n'] for m in steps[1:]})
    check('the steps go to the page when it is open', [m['to'] for m in sent if m['op'] == 'move'] == [page] and all(m['job'] == page for m in steps[1:]), page)
    check('the last message is the rest', sent[-1]['op'] == 'rest' and sent[-1]['state'] == 'idle', sent[-1])
    check('the live view shows it', {'Top', 'Bottom', 'Left', 'Right', 'Card', 'Cursor'} <= set(layers_there()), sorted(layers_there()))
    print(tell('page', '--wait', 'Never shown', '1')); time.sleep(.5); last = json.loads(open(os.path.join(R.HOME, 'bin', 'view.log'), encoding='utf-8').read().splitlines()[-1])
    check('the last message after a wait that runs out is the rest too', last['op'] == 'rest' and last['state'] == 'stopped', last)


run(test, spy)
