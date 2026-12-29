"""The website of the benchmark: static pages and a small JSON store, for this machine only. tasks.py starts it.
  python server.py STORE.json FOLDER...
STORE.json holds what the site begins with. The server writes it again after every change, so the checker reads there what the pages really saved.
  GET   /api/NAME[?wait=MS]   an entry of the store; wait stands for a slow service
  POST  /api/NAME             adds a record to a list, answers with it and its new id
  PATCH /api/NAME/ID          changes fields of a record
Any other address is a page in one of the folders."""
import http.server, json, os, pathlib, sys, threading, time, urllib.parse

PORT = int(os.environ.get('OFFHANDY_BENCH_PORT', 8765))
LIMIT = 20_000_000  # bytes of a request
lock = threading.Lock()


class Site(http.server.SimpleHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'
    timeout = 60

    def log_message(self, *_): pass

    def list_directory(self, _): self.send_error(404)

    def translate_path(self, path):
        for folder in folders:
            self.directory = folder
            file = super().translate_path(path)
            if os.path.exists(file): break
        return file

    def end_headers(self):
        self.send_header('Cache-Control', 'no-store')
        super().end_headers()

    def answer(self, body, status=200, **headers):
        self.send_response(status)
        for name, value in headers.items(): self.send_header(name.replace('_', '-'), value)
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        kind, name, _, wait = self.address()
        if kind == 'api' and name in store:
            time.sleep(min(wait, 10_000) / 1000)
            self.answer(json.dumps(store[name]).encode(), Content_Type='application/json')
        else: super().do_GET()

    def change(self):
        kind, name, number, _ = self.address()
        size = int(self.headers['Content-Length'] or 0)
        # another site that is open in the same browser must not change the store
        if self.headers['Host'] not in (f'127.0.0.1:{PORT}', f'localhost:{PORT}') or self.headers['Sec-Fetch-Site'] == 'cross-site' or not 0 <= size <= LIMIT:
            self.close_connection = True
            return self.answer(b'refused', 403)
        body = self.rfile.read(size)
        with lock:
            try:
                records, fields = store[name], dict(json.loads(body))
                if self.command == 'PATCH': record = next(r for r in records if str(r['id']) == number)
                else: records.append(record := {'id': max((r['id'] for r in records), default=0) + 1})
                self.save(record, **{**fields, 'id': record['id']})
            except (KeyError, ValueError, TypeError, StopIteration): return self.answer(b'not possible', 400)
        self.answer(json.dumps(record).encode(), Content_Type='application/json')

    do_POST = do_PATCH = change

    def address(self):
        """/api/people/7?wait=500 -> 'api', 'people', '7', 500"""
        url = urllib.parse.urlsplit(self.path)
        kind, name, number, *_ = [urllib.parse.unquote(part) for part in url.path.split('/')[1:]] + ['', '', '']
        wait = urllib.parse.parse_qs(url.query).get('wait', ['0'])[0]
        return kind, name, number, int(wait) if wait.isdecimal() else 0

    def save(self, record, **fields):
        record.update(fields)
        new = store_file.with_suffix('.new')
        new.write_text(json.dumps(store), 'utf-8')
        for wait in (0.02, 0.1, 0.5, 0):
            try: return os.replace(new, store_file)
            except PermissionError:  # the checker is reading it
                if not wait: raise
                time.sleep(wait)


class Server(http.server.ThreadingHTTPServer):
    allow_reuse_address = False  # on Windows it lets a second server take the port of the first

    def handle_error(self, *_): pass  # a browser that closes drops its connections


if __name__ == '__main__':
    store_file, folders = pathlib.Path(sys.argv[1]), sys.argv[2:]
    store = json.loads(store_file.read_text('utf-8'))
    Server(('127.0.0.1', PORT), Site).serve_forever()
