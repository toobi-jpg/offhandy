"""The live view together with the real engine, a test Chrome and the windows of app_tests.py, on the hidden desktop of view_common."""
from view_common import *
import app_tests as A

BASE = R.BASE + 'hard.html'
URL = BASE + '?case=view'
ENV = dict(os.environ, CLAUDE_CODE_SESSION_ID='view-test', OFFHANDY_VIEW_CAPTURE='1')
good = bad = 0


def ui(*a, wait=True, hidden=False):
    """hidden switches the live view off. Only then is there a place for a covered app here: Windows calls this desktop busy, so the engine sees no side screen."""
    ENV['OFFHANDY_CHROME_ARGS'] = json.dumps([R.hidden.NO_GPU, '--disable-sync', '--lang=en-US'] + ['--offhandy-hidden'] * hidden)
    p = subprocess.Popen([R.exe(), *a], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding='utf-8', env=ENV, creationflags=R.HIDE)
    return p.communicate(timeout=60)[0].strip() if wait else p


def state(window=None):
    """All windows from the top to the bottom, the page or this window of an app, and the layers of the live view."""
    o, pages = order(), R.chrome_windows()
    return o, window or next((h for h in o if h in pages), None), layers_there()


def cover(r):
    """The user puts a window over this place."""
    return u.CreateWindowExW(0x80, '#32770', 'user window', 0x10CF0000, r[0] - 100, r[1] - 10, r[2] - r[0] + 100, r[3] - r[1] + 30, None, None, None, None)


def check(name, ok, more=''):
    global good, bad
    good, bad = good + bool(ok), bad + (not ok)
    print('PASS' if ok else 'FAIL', name, more)


def real(name, window=None):
    """Where the control is, from a fresh look of its own. Chrome names its controls only after the first question."""
    code = f"""Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes; $end = (Get-Date).AddSeconds(5)
$window = [Windows.Automation.AutomationElement]::FromHandle({state(window)[1]}); $named = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::NameProperty), '{name}'
while (-not ($control = $window.FindFirst('Descendants', $named)) -and (Get-Date) -lt $end) {{ Start-Sleep -Milliseconds 50 }}
$r = $control.Current.BoundingRectangle; $r.Left; $r.Top; $r.Right; $r.Bottom"""
    out = subprocess.run(['powershell', '-NoProfile', '-Command', code], capture_output=True, text=True, creationflags=R.HIDE)
    return tuple(map(int, out.stdout.split())) or sys.exit(f'no control "{name}": {out.stderr[-300:]}')


def tip():
    h = layers_there().get('Cursor')
    r = rect(h) if h else None
    return (r[0] + 5, r[1] + 5) if r else None


def rests():
    """Where the cursor points when it has arrived. Soon after the call it goes back into the hand."""
    last, end = None, time.time() + 3
    while time.time() < end:
        t = tip()
        if t and t == last: break
        last = t; time.sleep(.08)
    return t


def points_at(name, window=None):
    t = rests(); r = real(name, window)  # in this order: a fresh look takes longer than the cursor stays
    return t and r[0] <= t[0] <= r[2] and r[1] <= t[1] <= r[3], (t, r)


def run(test, prepare=lambda: None):
    try:
        R.install(EXE); ui('config', 'steps', 'on')
        prepare()
        test()
    finally:
        R.stop()
        print(f'{good} passed, {bad} failed')
    sys.exit(bad > 0)
