"""Runs programs on the desktop of the test VM, from the PC that hosts it.
  python vmrun.py run [--timeout S] -- PROGRAM ARGS...     prints its output and ends with its exit code
  python vmrun.py pipe [--log NAME] [--cwd DIR] [--env NAME=VALUE]... -- PROGRAM ARGS...     connects stdin and stdout with it (for MCP servers)
  python vmrun.py push SOURCE FOLDER                       copies a folder of this PC, or one file, into a folder of the VM
  python vmrun.py wait MINUTES                             ends when the VM answers
The token of the VM is in the folder secret beside this file (made by setup.sh), or in the folder that BENCH_VM_SECRET names. BENCH_VM_PORT names a second VM."""
import io, json, os, pathlib, socket, sys, tarfile, threading, time

PORT = int(os.environ.get('BENCH_VM_PORT', 7777))
SECRET = pathlib.Path(os.environ.get('BENCH_VM_SECRET') or pathlib.Path(__file__).parent / 'secret')
UNPACK = "import sys, tarfile; tarfile.open(fileobj=sys.stdin.buffer, mode='r|').extractall(sys.argv[1], filter='data'); print('done')"


def connect(mode, argv, port=PORT, **more):
    s = socket.create_connection(('127.0.0.1', port), 10)
    s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    s.sendall(json.dumps({'token': (SECRET / 'token').read_text().strip(), 'mode': mode, 'argv': argv, **more}).encode() + b'\n')
    return s


def run(argv, timeout=600, **more):
    """{"code", "out", "err", "ms"} of a program that ran in the VM. more: port, cwd, env."""
    with connect('run', argv, timeout=timeout, **more) as s:
        s.settimeout(timeout + 30)
        line = s.makefile('rb').readline()
    if not line: raise ConnectionError('the VM closed the connection')
    return json.loads(line)


def pipe(argv, **more):
    s = connect('pipe', argv, **more); s.settimeout(None)

    def up():
        while data := sys.stdin.buffer.read1(65536): s.sendall(data)
        try: s.shutdown(socket.SHUT_WR)
        except OSError: pass  # the VM was faster
    threading.Thread(target=up, daemon=True).start()
    while data := s.recv(65536):
        sys.stdout.buffer.write(data); sys.stdout.buffer.flush()


def push(source, folder, **more):
    source, packed = pathlib.Path(source), io.BytesIO()
    with tarfile.open(fileobj=packed, mode='w') as tar:
        tar.add(source, '.' if source.is_dir() else source.name, filter=lambda entry: None if {'__pycache__', 'secret', 'runs'} & set(entry.name.split('/')) else entry)
    with connect('pipe', ['python', '-c', UNPACK, folder], log='push', **more) as s:
        s.settimeout(120); s.sendall(packed.getvalue())
        if not s.makefile('rb').readline(): raise ConnectionError(f'could not copy {source} into the VM')


if __name__ == '__main__':
    mode, rest = sys.argv[1], sys.argv[2:]
    if mode == 'push': sys.exit(push(*rest))
    if mode == 'wait':
        end = time.time() + 60 * float(rest[0])
        while time.time() < end:
            try: sys.exit(print(run(['cmd', '/c', 'ver'], 20)['out'].strip()))
            except (OSError, ValueError): time.sleep(5)
        sys.exit('the VM did not answer in time')
    cut = rest.index('--'); options, argv = rest[:cut], rest[cut + 1:]
    option = lambda name, default: options[options.index(name) + 1] if name in options else default
    if mode == 'pipe':
        variables = dict(pair.split('=', 1) for flag, pair in zip(options, options[1:]) if flag == '--env')
        sys.exit(pipe(argv, log=option('--log', 'pipe'), cwd=option('--cwd', None), env=variables))
    answer = run(argv, float(option('--timeout', 600)))
    sys.stdout.reconfigure(encoding='utf-8', newline=''); sys.stderr.reconfigure(encoding='utf-8', newline='')  # the line ends of the program stay as they are
    print(answer['out'], end=''); print(answer['err'], end='', file=sys.stderr)
    sys.exit(answer['code'] if isinstance(answer['code'], int) else str(answer['code']))
