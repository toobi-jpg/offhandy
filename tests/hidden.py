"""Runs a test program on a Windows desktop of its own that no monitor shows: nothing there can reach the focus, the cursor or the screen of
the user."""
import ctypes, json, msvcrt, os, shutil, subprocess, sys, time, zlib
from ctypes import wintypes as w

NO_GPU = '--disable-gpu'  # for every Chrome and Edge of the tests: a graphics driver crashed the whole PC while many of them started side by side


class Start(ctypes.Structure):
    _fields_ = [('cb', w.DWORD), ('r', w.LPWSTR), ('desktop', w.LPWSTR), ('title', w.LPWSTR)] + [(f'n{i}', w.DWORD) for i in range(8)] + [
        ('w', w.WORD), ('c', w.WORD), ('p', ctypes.c_void_p), ('i', ctypes.c_void_p), ('o', ctypes.c_void_p), ('e', ctypes.c_void_p)]


def own_name(name, folder):
    """The name of something that a run has outside of its folder. Runs with different folders never meet there."""
    return f'offhandy_{name}_{zlib.crc32(os.path.abspath(folder).lower().encode()):08x}'


def no_sign_in(profile):
    """Prepares a new profile, so that Chrome or Edge never tries to sign in to Windows. In each new one it does that once with an empty
    password, to learn whether the user has a password. Windows counts these as wrong passwords: ten in 30 minutes lock the user out of the PC.
    Here the browser finds the answer from before, not older than the password, and does not ask."""
    file = os.path.join(profile, 'Local State')
    if not os.path.exists(file):
        os.makedirs(profile, exist_ok=True); since_1601 = int((time.time() + 11644473600) * 1e6)
        with open(file, 'w') as f: json.dump({'password_manager': {'os_password_blank': False, 'os_password_last_changed': str(since_1601)}}, f)
    return profile


def no_sign_in_outside(profile, folder):
    """The same for a browser that a packaged app does not start. What this program writes in AppData then goes to a private copy when it runs in
    a packaged app, and that browser never sees it: a program outside of the package brings the file there from this folder."""
    there = os.path.join(no_sign_in(profile), 'Local State')
    if 'Packages' not in os.path.realpath(there): return profile
    shutil.rmtree(profile); here = os.path.join(no_sign_in(folder), 'Local State')
    line = f'cmd /c mkdir "{profile}" & copy /y "{here}" "{there}"'
    subprocess.run(['powershell', '-NoProfile', '-Command', "Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{CommandLine = $env:LINE; "
                    'ProcessStartupInformation = New-CimInstance -ClassName Win32_ProcessStartup -ClientOnly -Property @{ShowWindow = [uint16]0}}'],
                   env={**os.environ, 'LINE': line}, capture_output=True, creationflags=0x08000000)
    end = time.time() + 10
    while not os.path.exists(there) and time.time() < end: time.sleep(.05)
    if not os.path.exists(there) or 'Packages' in os.path.realpath(there): sys.exit(f'{profile} is not prepared: its browser would try to sign in to Windows')
    return profile


def run(script, args, folder, seconds):
    """Starts the script there with --log FILE and the arguments, prints what it writes to that file, and ends this program with its exit
    code. The time limit ends it too."""
    u, k = ctypes.windll.user32, ctypes.windll.kernel32
    program = os.path.abspath(next(a for a in args if a.endswith('.exe')))
    version = subprocess.run([program, '--version'], capture_output=True, text=True, creationflags=0x08000000).stdout
    if not version.strip().endswith('built for tests'):
        sys.exit(f'{program} takes no orders from tests: build one that does with "cargo build" or "scripts\\build.ps1 --features test-hooks"')
    os.makedirs(folder, exist_ok=True)
    lock = open(os.path.join(folder, 'lock'), 'a')
    try:
        msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
    except OSError:
        sys.exit(f'another test run works in {folder}: name another folder in OFFHANDY_TEST_FOLDER')
    script_name = os.path.basename(script).split('.')[0]
    name, log = own_name(script_name, folder), os.path.join(folder, script_name + '.txt')
    open(log, 'w').close()
    u.CreateDesktopW.restype, u.CreateDesktopW.argtypes = ctypes.c_void_p, [w.LPCWSTR, ctypes.c_void_p, ctypes.c_void_p, w.DWORD, w.DWORD, ctypes.c_void_p]
    if not u.CreateDesktopW(name, None, None, 0, 0x10000000, None):
        sys.exit('no hidden desktop')
    start, process = Start(desktop=name), (ctypes.c_void_p * 3)()
    start.cb = ctypes.sizeof(start)
    line = ctypes.create_unicode_buffer(subprocess.list2cmdline([sys.executable, os.path.abspath(script), '--log', log, *args]))
    if not k.CreateProcessW(None, line, None, None, False, 0x08000000, None, None, ctypes.byref(start), process):
        sys.exit(f'did not start: {k.GetLastError()}')
    handle, end, at, done = w.HANDLE(process[0]), time.time() + seconds, 0, False
    sys.stdout.reconfigure(encoding='utf-8')
    while not done and time.time() < end:
        done = k.WaitForSingleObject(handle, 100) == 0
        with open(log, encoding='utf-8') as f:
            f.seek(at)
            print(f.read(), end='', flush=True)
            at = f.tell()
    if not done:
        print(f'not done after {seconds} s, so it was ended')
        k.TerminateProcess(handle, 9)
    code = w.DWORD()
    k.GetExitCodeProcess(handle, ctypes.byref(code))
    sys.exit(code.value)
