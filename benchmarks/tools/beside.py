"""Runs an MCP server that needs a service beside it, as the app of that tool would start it with Windows.
  python beside.py PORT SERVICE ARGS... -- SERVER ARGS...     starts the service, waits until it answers on PORT, runs the server, and ends both together"""
import os, socket, subprocess, sys, time

port, rest = int(sys.argv[1]), [os.path.expandvars(part) for part in sys.argv[2:]]
cut = rest.index('--')
service = subprocess.Popen(rest[:cut], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
end = time.monotonic() + 30
while True:
    try: socket.create_connection(('127.0.0.1', port), 1).close(); break
    except OSError:
        if time.monotonic() > end: sys.exit('the service did not start')
        time.sleep(0.05)
code = subprocess.call(rest[cut + 1:])
subprocess.run(['taskkill', '/T', '/F', '/PID', str(service.pid)], capture_output=True)
sys.exit(code)
