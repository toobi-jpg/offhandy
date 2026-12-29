"""Runs programs on the desktop of the test VM for a client on the host. One connection = one program.

The client sends one JSON line {"token", "argv", "cwd"?, "env"?, "mode"?} and then:
mode "run"  -> gets one JSON line {"code", "out", "err", "ms"} when the program has ended ("timeout" seconds at most)
mode "pipe" -> is connected to stdin and stdout of the program until one side ends (stdio MCP servers); stderr goes to C:\\lab\\logs
"""
import json, os, socket, subprocess, sys, threading, time

TOKEN = open(r'C:\OEM\token').read().strip()
LOGS = r'C:\lab\logs'
os.makedirs(LOGS, exist_ok=True)
NO_WINDOW = 0x08000000


def end(child):
    subprocess.run(['taskkill', '/T', '/F', '/PID', str(child.pid)], capture_output=True, creationflags=NO_WINDOW)


def pipe(connection, stream, job, child_args):
    log = open(os.path.join(LOGS, job.get('log', 'pipe') + '.err.txt'), 'ab')
    child = subprocess.Popen(stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log, bufsize=0, **child_args)

    def to_client():
        while data := child.stdout.read(65536):
            connection.sendall(data)
        try: connection.shutdown(socket.SHUT_WR)
        except OSError: pass
    threading.Thread(target=to_client, daemon=True).start()
    try:
        while data := stream.read1(65536):
            child.stdin.write(data)
    except OSError:
        pass
    try: child.stdin.close()
    except OSError: pass
    try: child.wait(3)
    except subprocess.TimeoutExpired: end(child)


def run(connection, job, child_args):
    start = time.perf_counter()
    child = subprocess.Popen(stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, **child_args)
    try:
        out, err = child.communicate(timeout=job.get('timeout', 600)); code = child.returncode
    except subprocess.TimeoutExpired:
        end(child); out, err = child.communicate(); code = 'timeout'
    answer = {'code': code, 'out': out.decode('utf-8', 'replace'), 'err': err.decode('utf-8', 'replace'), 'ms': round((time.perf_counter() - start) * 1000, 1)}
    connection.sendall(json.dumps(answer).encode() + b'\n')


def serve(connection):
    with connection:
        connection.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        stream = connection.makefile('rb')
        job = json.loads(stream.readline())
        if job.get('token') != TOKEN:
            return
        env = {**os.environ, **job.get('env', {})}
        child_args = dict(args=job['argv'], cwd=job.get('cwd') or r'C:\lab', env=env, creationflags=0 if job.get('window') else NO_WINDOW)
        try:
            pipe(connection, stream, job, child_args) if job.get('mode') == 'pipe' else run(connection, job, child_args)
        except Exception as e:
            try: connection.sendall(json.dumps({'code': 'error', 'out': '', 'err': repr(e), 'ms': 0}).encode() + b'\n')
            except OSError: pass


server = socket.create_server(('0.0.0.0', 7777), backlog=50)
while True:
    connection, _ = server.accept()
    threading.Thread(target=serve, args=(connection,), daemon=True).start()
