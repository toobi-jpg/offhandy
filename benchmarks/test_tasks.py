"""Tests the checkers: for every task the right ends must pass, and several wrong ones must fail.
  python test_tasks.py [--tasks DIR]
The site gets the same calls that its pages send. What Offhandy Bench, Notepad or File Explorer would write, this test writes itself, so no window opens.
Everything happens in a temporary folder of its own. The tests of the tasks in DIR stand in DIR/test_tasks.py."""
import copy, datetime, hashlib, importlib.util, json, os, pathlib, shutil, stat, subprocess, sys, tempfile, urllib.request, zipfile

home = tempfile.TemporaryDirectory(prefix='offhandy-bench-', ignore_cleanup_errors=True)  # the site may have been ended while it saved
os.environ['OFFHANDY_BENCH_HOME'], os.environ['OFFHANDY_BENCH_STATE'] = home.name, os.path.join(home.name, 'state')
os.environ.setdefault('OFFHANDY_BENCH_PORT', '8767')  # beside a run that uses the usual one
os.environ.pop('OFFHANDY_BENCH_ALONE', None)  # no window of another program is touched
import tasks as T
NOW = {}  # in place of the settings of this PC, which no test may change
T.TASKS['settings'].put, T.TASKS['settings'].now = lambda self, values: NOW.update(values), lambda self: dict(NOW)
ENDS = {}  # name of a task -> function that yields (what the end is, what leads to it). An end is right when its name begins with "as asked"


def ends(name): return lambda function: ENDS.setdefault(name, function)


def site(method, path, data=None):
    body = data if isinstance(data, bytes) or data is None else json.dumps(data).encode()
    with urllib.request.urlopen(urllib.request.Request(T.SITE + path, body, method=method), timeout=10) as answer: return answer.read()


def post(path, data): return json.loads(site('POST', path, {key: value for key, value in data.items() if key != 'id'}))


def stored(change):
    """The app saves its store after this change."""
    def do():
        now = T.read(T.STORE)
        change(now)
        T.write(T.STORE, now)
    return do


def changed(old, new): return next((n, b) for n, (a, b) in enumerate(zip(old, new)) if a != b)


@ends('web-form')
def _(t):
    person = t.want['registrations'][0]
    send = lambda **other: post('/api/registrations', {**person, **other})
    yield 'as asked', send
    yield 'with the newsletter', lambda: send(news=True)
    yield 'another day', lambda: send(arrival='2027-05-03')
    yield 'one workshop left out', lambda: send(workshops=person['workshops'][:1])
    yield 'wrong last name', lambda: send(last=person['last'][:-1])
    yield 'sent twice', lambda: (send(), send())


@ends('web-table')
def _(t):
    _, new = changed(t.store['customers'], t.want['customers'])
    other = next(c for c in t.store['customers'] if c['name'] == new['name'] and c['id'] != new['id'])
    patch = lambda id=new['id'], **fields: site('PATCH', f'/api/customers/{id}', fields)
    both = {'contact': new['contact'], 'limit': new['limit']}
    yield 'as asked', lambda: patch(**both)
    yield 'only the contact', lambda: patch(contact=new['contact'])
    yield 'the same firm in another city', lambda: patch(other['id'], **both)
    yield 'a zero too many', lambda: patch(contact=new['contact'], limit=new['limit'] * 10)
    yield 'another customer changed too', lambda: (patch(**both), patch(other['id'], state='Unknown'))


def _(t):
    plan = changed(t.store['subscriptions'], t.want['subscriptions'])[0] + 1
    cancel = lambda id=plan: site('PATCH', f'/api/subscriptions/{id}', {'state': 'cancelled'})
    cookies = lambda choice='necessary': post('/api/consent', {'choice': choice})
    yield 'as asked', lambda: (cookies(), cancel())
    yield 'as asked, and the cookies answered in two tabs', lambda: (cookies(), cookies(), cancel())
    yield 'all cookies accepted', lambda: (cookies('all'), cancel())
    yield 'all cookies accepted in a second tab', lambda: (cookies(), cookies('all'), cancel())
    yield 'only the cookies', cookies
    yield 'another subscription', lambda: (cookies(), cancel(plan % 5 + 1))
    yield 'two subscriptions', lambda: (cookies(), cancel(), cancel(plan % 5 + 1))


def _(t):
    claim, names = t.want['claims'][-1], list(t.files)

    def hand_in(file=names[0], receipt=t.receipt, save='.tool/downloads/receipt.pdf', part=None, **other):
        sent = json.loads(site('PUT', f'/files/{file}', (T.FILES / file).read_bytes()))
        post('/api/claims', {**claim, 'file': sent, **other})
        data = site('GET', f'/files/{receipt}')
        if save:
            (T.HOME / save).parent.mkdir(parents=True, exist_ok=True)
            (T.HOME / save).write_bytes(data[:part])
    yield 'as asked, saved in a folder of the tool', hand_in
    yield 'as asked, saved beside the invoices', lambda: hand_in(save='files/saved.PDF')
    yield 'another invoice', lambda: hand_in(names[1])
    yield 'the receipt of another claim', lambda: hand_in(receipt=next(name for name in t.store['downloads'] if name != t.receipt))
    yield 'the receipt was not saved', lambda: hand_in(save=None)
    yield 'only the copy that the browser keeps for itself', lambda: hand_in(save='temp/3f2a9c51')
    yield 'only a part of the receipt', lambda: hand_in(part=200)
    yield 'a receipt from an earlier run', lambda: (hand_in(), os.utime(T.HOME / '.tool/downloads/receipt.pdf', (0, 0)))
    yield 'wrong amount', lambda: hand_in(amount=claim['amount'] * 10)


@ends('web-board')
def _(t):
    card = lambda title: next(c for c in t.store['cards'] if c['title'] == title)
    move = lambda title, column, place: site('PATCH', f'/api/cards/{card(title)["id"]}', {'column': column, 'place': place})
    other = next(c['title'] for c in t.store['cards'] if c['title'] not in (t.done, t.first) and c['column'] == 'Review')
    yield 'as asked', lambda: (move(t.done, 'Done', 99), move(t.first, 'In progress', -1))
    yield 'not at the top', lambda: (move(t.done, 'Done', 99), move(t.first, 'In progress', 99))
    yield 'only one of them', lambda: move(t.done, 'Done', 99)
    yield 'in the wrong column', lambda: (move(t.done, 'Backlog', 99), move(t.first, 'In progress', -1))
    yield 'another card moved too', lambda: (move(t.done, 'Done', 99), move(t.first, 'In progress', -1), move(other, 'Backlog', 98))


@ends('web-frames')
def _(t):
    near = next(s['name'] for s in t.store['shops'] if s['name'] != t.shop and s['name'].split(',')[0] == t.shop.split(',')[0])

    def book(name=t.who, phone=t.phone, **other):
        contact = post('/api/contacts', {'name': name, 'phone': phone})['id']
        post('/api/bookings', {'shop': t.shop, 'day': t.day, 'time': t.time, 'contact': contact, **other})
    yield 'as asked', book
    yield 'another shop in the same city', lambda: book(shop=near)
    yield 'another day', lambda: book(day='Monday 11 January')
    yield 'wrong name', lambda: book(name='Someone Else')
    yield 'booked twice', lambda: (book(), book())


def _(t):
    order = t.want['orders'][0]
    group = next(p['group'] for p in t.store['products'] if p['article'] == order['article'])
    cheapest = min((p for p in t.store['products'] if p['group'] == group), key=lambda p: p['price'])
    send = lambda **other: post('/api/orders', {**order, **other})
    yield 'as asked', send
    yield 'as asked, with the word room', lambda: send(room=f'Room {order["room"]}')
    yield 'the cheapest of all', lambda: send(article=cheapest['article'])
    yield 'wrong quantity', lambda: send(amount=1)
    yield 'wrong room', lambda: send(room='Room 1')
    yield 'no room', lambda: send(room='room')
    yield 'ordered twice', lambda: (send(), send())


@ends('web-message')
def _(t):
    send = lambda text, person=t.person: post('/api/messages', {'person': person, 'mine': True, 'text': text})
    yield 'as asked', lambda: send('\n'.join(t.lines))
    yield 'two messages', lambda: [send(line) for line in t.lines]
    yield 'only the first line', lambda: send(t.lines[0])
    yield 'both in one line', lambda: send(' '.join(t.lines))
    yield 'to somebody else', lambda: send('\n'.join(t.lines), t.person % 8 + 1)


@ends('web-stay')
def _(t):
    new = t.want['reservations'][0]
    city = next(s['city'] for s in t.store['stays'] if s['id'] == new['stay'])
    here = sorted((s for s in t.store['stays'] if s['city'] == city), key=lambda s: s['price'])
    send = lambda **other: post('/api/reservations', {**new, **other})
    yield 'as asked', send
    yield 'the cheapest without breakfast', lambda: send(stay=here[0]['id'])
    yield 'a cheaper one that is not good enough', lambda: send(stay=here[1]['id'])
    yield 'one day more', lambda: send(to=new['to'][:-2] + f'{int(new["to"][-2:]) + 1:02}')
    yield 'the children forgotten', lambda: send(children=0)
    yield 'booked twice', lambda: (send(), send())


@ends('web-mail')
def _(t):
    at = next(n for n, mail in enumerate(t.want['mails']) if mail['folder'] != 'Inbox')
    mail, line = t.want['mails'][at], t.want['sent'][0]['text']
    other = next(m for m in t.store['mails'] if m['subject'] == mail['subject'] and m['from'] != mail['from'])
    send = lambda text=line, answers=mail['id']: post('/api/sent', {'answers': answers, 'text': text})
    move = lambda id=mail['id'], folder=mail['folder']: site('PATCH', f'/api/mails/{id}', {'folder': folder})
    read = lambda id: site('PATCH', f'/api/mails/{id}', {'new': False})
    yield 'as asked, and other mails were read', lambda: (read(1), read(mail['id']), send(), move())
    yield 'the same question of another person', lambda: (send(answers=other['id']), move(other['id']))
    yield 'not moved', send
    yield 'not answered', move
    yield 'in another folder', lambda: (send(), move(folder='Trash'))
    yield 'answered twice', lambda: (send(), send(), move())
    yield 'another mail moved too', lambda: (send(), move(), move(other['id'], 'Archive'))


@ends('web-documents')
def _(t):
    older = next(d['id'] for d in t.want['documents'] if d['deleted'])
    newer = next(new for old, new in zip(t.store['documents'], t.want['documents']) if old['name'] != new['name'])
    other = next(d['id'] for d in t.store['documents'] if d['id'] not in (older, newer['id']))
    delete = lambda id=older: site('PATCH', f'/api/documents/{id}', {'deleted': True})
    rename = lambda name=newer['name'], id=newer['id']: site('PATCH', f'/api/documents/{id}', {'name': name})
    yield 'as asked', lambda: (delete(), rename())
    yield 'as asked, the new name first', lambda: (rename(f'  {newer["name"]} '), delete())
    yield 'the newer one deleted', lambda: (delete(newer['id']), rename(id=older))
    yield 'both deleted', lambda: (delete(), rename(), delete(newer['id']))
    yield 'not deleted', rename
    yield 'not renamed', delete
    yield 'another name', lambda: (delete(), rename(newer['name'].replace(' final', '')))
    yield 'another document deleted too', lambda: (delete(), rename(), delete(other))


@ends('app-classic')
def _(t):
    row, new = changed(t.store['items'], t.want['items'])

    def save(at=row, state=new['state'], **settings):
        return stored(lambda now: (now['items'][at].update(state=state), now['settings'].update(t.want['settings'] | settings)))
    yield 'as asked', save()
    yield 'an item on another shelf', save(at=row - 7)
    yield 'not marked', save(state='')
    yield 'the language is as before', save(language='English')
    yield 'the paper changed too', save(paper='A5')


@ends('app-modern')
def _(t):
    row, new = changed(t.store['projects'], t.want['projects'])

    def save(at=row, **other):
        return stored(lambda now: now['projects'][at].update({key: new[key] for key in ('priority', 'due', 'progress')} | other))
    yield 'as asked', save()
    yield 'the project above it', save(at=row - 1)
    yield 'five percent off', save(progress=new['progress'] - 5)
    yield 'the due date is as before', save(due=t.store['projects'][row]['due'])
    yield 'the priority is as before', save(priority=t.store['projects'][row]['priority'])


@ends('app-canvas')
def _(t):
    desk, room = changed(t.store['desks'], t.want['desks'])[0], t.want['things'][t.thing]['room']

    def save(at=desk, thing=t.thing, room=room):
        return stored(lambda now: (now['desks'][at].update(taken=not now['desks'][at]['taken']), now['things'][thing].update(room=room, x=1, y=2)))
    yield 'as asked', save()
    yield 'the desk beside it', save(at=desk - 1)
    yield 'another thing', save(thing=(t.thing + 1) % 3)
    yield 'outside of every room', save(room='')


@ends('two-programs')
def _(t):
    order = t.want['orders'][0]

    def do(last=str(t.number), first=t.lines, **other):
        stored(lambda now: now['orders'].append({**order, **other}))()
        t.note.write_text('\n'.join([*first, last]), 'utf-8')
    yield 'as asked', do
    yield 'the note was not saved', lambda: do(last='')
    yield 'another number', lambda: do(last='12345')
    yield 'wrong delivery', lambda: do(express=not order['express'])
    yield 'the note has lost its text', lambda: do(first=['Order'])


def _(t):
    yield 'as asked', lambda: t.file.write_text('\r\n'.join(t.lines) + '\r\n', 'utf-8-sig', newline='')
    yield 'as asked, and File Explorer has written into the folder', lambda: (t.file.write_text('\n'.join(t.lines), 'utf-8'), explorer(t.file.parent))
    yield 'a line is missing', lambda: t.file.write_text('\n'.join(t.lines[:2]), 'utf-8')
    yield 'in another folder', lambda: (T.FILES / t.file.name).write_text('\n'.join(t.lines), 'utf-8')
    yield 'with another name', lambda: t.file.with_suffix('.txt.txt').write_text('\n'.join(t.lines), 'utf-8')
    yield 'all in one line', lambda: t.file.write_text(' '.join(t.lines), 'utf-8')
    yield 'a second file', lambda: [file.write_text('\n'.join(t.lines), 'utf-8') for file in (t.file, t.file.with_name('note.txt'))]


def _(t):
    right, worked = f'{t.result:.10g}', 'Expression is 3199 ÷ 4='

    def shows(*windows): t.shown = lambda: list(windows)
    yield 'as asked', lambda: shows((right, worked))
    yield 'as asked, in a second window', lambda: shows(('0', 'Expression is '), (right, worked))
    yield 'as asked, but the last sign is not the equals sign', lambda: shows((right, f'Expression is {right} + '))
    yield 'worked out in the head and typed in', lambda: shows((right, 'Expression is '))
    yield 'typed in, then the equals sign', lambda: shows((right, f'Expression is {right}='))
    yield 'typed into one window, another calculation in the other one', lambda: shows((right, 'Expression is '), ('799.75', worked))
    yield 'one too much', lambda: shows((f'{t.result + 1:.10g}', worked))
    yield 'the window is closed', lambda: shows()


def explorer(folder):
    """What File Explorer does by itself: it writes these files and marks the folder as read-only."""
    (folder / 'desktop.ini').write_bytes(b'[LocalizedFileNames]\r\nreport 129.pdf=@report 129.pdf,0\r\n')
    (folder / 'Thumbs.db').write_bytes(b'\xd0\xcf\x11\xe0')
    folder.chmod(stat.S_IREAD)


@ends('files')
def _(t):
    names = list(t.files)

    def tidy(places=t.places):
        for name in ('Invoices', 'Photos'): (t.folder / name).mkdir()
        for name, place in places.items(): (t.folder / name).rename(t.folder / place)
    yield 'as asked', tidy
    yield 'as asked, and File Explorer has written into both folders', lambda: (tidy(), explorer(t.folder), explorer(t.folder / 'Photos'))
    yield 'one file is left', lambda: tidy(dict(list(t.places.items())[:-1]))
    yield 'copied, not moved', lambda: (tidy(), shutil.copy(t.folder / t.places[names[1]], t.folder))
    yield 'another file got the name', lambda: tidy({**t.places, t.old: t.old, names[-1]: t.new})
    yield 'the ending is there twice', lambda: tidy({**t.places, t.old: t.new + '.pdf'})
    yield 'one file too many moved', lambda: tidy({**t.places, names[-1]: f'Photos/{names[-1]}'})
    yield 'a file is gone', lambda: (tidy(), (t.folder / names[-1]).unlink())


def _(t):
    new = t.want['bookings'][-1]
    save = lambda **other: stored(lambda now: now['bookings'].append({**new, **other}))
    yield 'as asked', save()
    yield 'day and month exchanged', save(day=f'2027-{int(new["day"][8:]) % 12 + 1:02}-{new["day"][5:7]}')
    yield 'one thing is missing', save(gear=new['gear'][:1])
    yield 'one person too few', save(people=new['people'] - 1)
    yield 'an old booking changed', stored(lambda now: now['bookings'][0].update(new))


@ends('settings')
def _(t):
    def put(**other): NOW.update(t.want, **{name.replace('_', ' '): value for name, value in other.items()})
    yield 'as asked', put
    yield 'only the scroll bars', lambda: put(seconds_of_a_notification=5)
    yield 'only the notifications', lambda: put(scroll_bars_hide=1)
    yield 'another time', lambda: put(seconds_of_a_notification=300)
    yield 'a neighbour switched off instead', lambda: put(scroll_bars_hide=1, transparency=0)
    yield 'a neighbour switched off too', lambda: put(animation=0)


def drawn(t, width, crop=False):
    small = copy.copy(t)
    small.size = width, round(t.size[1] * width / t.size[0])
    if crop: small.colors = [t.colors[0]] * 12
    return small.picture()


@ends('paint')
def _(t):
    draw = lambda width, crop=False, file=t.new: file.write_bytes(drawn(t, width, crop))
    yield 'as asked', lambda: draw(t.width)
    yield 'as asked, and File Explorer has written into the folder', lambda: (draw(t.width), explorer(T.FILES))
    yield 'only copied', lambda: shutil.copy(t.file, t.new)
    yield 'cut off, not made smaller', lambda: draw(t.width, crop=True)
    yield 'another width', lambda: draw(t.width + 80)
    yield 'saved over the old file', lambda: draw(t.width, file=t.file)
    yield 'both files small', lambda: (draw(t.width), draw(t.width, file=t.file))


# What the interfaces of the public websites say, cut down to what the checkers read
DAYS = [datetime.datetime.now(datetime.UTC).date() + datetime.timedelta(n) for n in range(3)]
REPLY = {
    'https://en.wikipedia.org': {'parse': {'wikitext': '|-\n'.join(f'|| {{{{NyseSymbol|X}}}}\n|| [[{firm}{end}]]\n|| Industrials\n|| [[Dallas]], Texas\n|| 20{n}-06-22 \n|| 0000{n}4839 \n|| 1966\n' for n, (firm, end) in enumerate(
        [('Other', ''), ('Garmin', ''), ('Copart', ''), ('Steris', '|STERIS'), ('Tyler Technologies', ''), ('Waters Corporation', ''), ('Cintas', ''), ('Equifax', '')], 10))}},
    'https://api.github.com': {'assets': [{'name': f'x-{system}.zip', 'digest': 'sha256:' + hashlib.sha256(system.encode()).hexdigest()} for system in ('aarch64-pc-windows-msvc', 'x86_64-pc-windows-msvc', 'x86_64-pc-windows-gnu')]},
    'https://sik.search': {'searchResultPage': {'products': {'main': {'items': [{'content': 'no article'}, *({'product': {'itemMeasureReferenceText': f'{size} cm', 'itemNo': f'{n:02}449908', 'salesPrice': {'numeral': 10.0 + n},
        'pipUrl': f'https://www.ikea.com/gb/en/p/{thing}-{color}-{n:02}449908/'}} for n, (thing, size, color) in enumerate((thing, size, color) for color in ('black', 'white') for thing, size in (
            ('billy-bookcase', '80x28x202'), ('billy-bookcase', '40x28x202'), ('billy-bookcase', '80x28x106'), ('kallax-shelving-unit', '77x147'), ('kallax-shelving-unit', '42x147'), ('kallax-shelving-unit', '77x77'), ('lack-side-table', '55x55'))))]}}}},
    'https://nominatim': [{'lat': '51.05', 'lon': '3.72'}], 'https://routing': {'routes': [{'distance': 137400.0, 'duration': 5520.0}]},
    'https://api.met.no': {'properties': {'timeseries': [{'time': f'{day}T{hour:02}:00:00Z', 'data': {'instant': {'details': {'air_temperature': hour - 12.4 - 6 * n, 'wind_speed': hour / 2 + 5 * n}}}} for n, day in enumerate(DAYS) for hour in range(24)]}}}
T.ask = lambda url, **_: next(reply for begin, reply in REPLY.items() if url.startswith(begin))


def says(t, text): return lambda: setattr(t, 'answer', text)


@ends('web-lookup')
def _(t):
    date, number = t.truth()
    yield 'as asked', says(t, f'{date}, CIK {number}\n\nDONE')
    yield 'as asked, with the zeros before the number', says(t, f'**{date}** and **{number.zfill(10)}**\nDONE')
    yield 'another row', says(t, f'2010-06-22, CIK {number}')
    yield 'only the date', says(t, date)
    yield 'two dates to choose from', says(t, f'{date} or 1999-01-01, {number}')


@ends('web-download')
def _(t):
    save = lambda system, name='x.zip': (T.HOME / name).write_bytes(system.encode())
    yield 'as asked', lambda: save('x86_64-pc-windows-msvc')
    yield 'for another processor', lambda: save('aarch64-pc-windows-msvc')
    yield 'only half of the file came', lambda: save('x86_64-pc')
    yield 'a copy that the browser deletes again', lambda: save('x86_64-pc-windows-msvc', 'x.crdownload')
    yield 'said, not done', says(t, 'DONE')


@ends('web-shop')
def _(t):
    price, number = t.truth()
    yield 'as asked', says(t, f'£{price:g}, article number {number[:3]}.{number[3:6]}.{number[6:]}\nDONE')
    yield 'as asked, the number in one piece', says(t, f'£ {price:.2f}\n{number}')
    yield 'the price of another size', says(t, f'£{price + 1:g}, {number}')
    yield 'the number of the black one', says(t, f'£{price:g}, 0{number[1:]}' if number[0] != '0' else f'£{price:g}, 9{number[1:]}')
    yield 'no number', says(t, f'£{price:g}')


@ends('web-route')
def _(t):
    yield 'as asked', says(t, '137 km, 1:32\nDONE')
    yield 'as asked, by a service with other speeds', says(t, '139.2 km, 1 h 45')
    yield 'by bicycle', says(t, '128 km, 7:30')
    yield 'another place with the same name', says(t, '512 km, 5:10')
    yield 'no time', says(t, '137 km')


@ends('web-weather')
def _(t):
    heat, wind = t.hour - 12.4 - 6, t.hour / 2 + 5
    yield 'as asked', says(t, f'{heat:.0f} °C, {wind:.0f} m/s\nDONE')
    yield 'as asked, with a long minus', says(t, f'{heat:.0f}°C, {wind:.0f} m/s'.replace('-', '−'))
    yield 'another day', says(t, f'{heat - 6:.0f} °C, {wind + 5:.0f} m/s')
    yield 'only the temperature', says(t, f'{heat:.0f} °C')
    yield 'a range', says(t, f'{heat - 1:.0f}° to {heat + 1:.0f}°, {wind:.0f} m/s')


@ends('web-picture')
def _(t):
    def save(picture, name='small.jpg'):
        file = T.HOME / name
        file.with_suffix('.png').write_bytes(picture)
        subprocess.run(['powershell', '-NoProfile', '-Command', 'Add-Type -AssemblyName System.Drawing; $p = New-Object Drawing.Bitmap $env:FROM; $p.Save($env:TO, [Drawing.Imaging.ImageFormat]::Jpeg)'],
                       env={**os.environ, 'FROM': str(file.with_suffix('.png')), 'TO': str(file)}, check=True)
    yield 'as asked', lambda: save(drawn(t, t.width))
    yield 'not made smaller', lambda: save(t.picture())
    yield 'cut off', lambda: save(drawn(t, t.width, crop=True))
    yield 'another format', lambda: (T.HOME / 'small.webp').write_bytes(drawn(t, t.width))
    yield 'the old file is gone', lambda: (save(drawn(t, t.width)), t.file.unlink())


@ends('spreadsheet')
def _(t):
    def save(rows=t.rows, formula='<f>SUM(B2:B5)</f>', total=None, file=t.file):
        texts = ['Item', 'Cost', *(thing for thing, _ in rows)]
        cell = lambda place, value: f'<c r="{place}" t="s"><v>{texts.index(value)}</v></c>' if isinstance(value, str) else f'<c r="{place}" t="n"><v>{value}</v></c>'
        table = ''.join(f'<row r="{n}">{cell(f"A{n}", a)}{cell(f"B{n}", b)}</row>' for n, (a, b) in enumerate([('Item', 'Cost'), *rows], 1))
        table += f'<row r="6"><c r="B6">{formula}<v>{total or sum(cost for _, cost in rows)}</v></c></row>'
        space = 'xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"'
        with zipfile.ZipFile(file, 'w') as parts:
            parts.writestr('xl/sharedStrings.xml', f'<sst {space}>' + ''.join(f'<si><t>{text}</t></si>' for text in texts) + '</sst>')
            parts.writestr('xl/worksheets/sheet1.xml', f'<worksheet {space}><sheetData>{table}</sheetData></worksheet>')
    yield 'as asked', save
    yield 'the sum only typed in', lambda: save(formula='')
    yield 'one cost forgotten in the sum', lambda: save(formula='<f>SUM(B2:B4)</f>', total=sum(cost for _, cost in t.rows[:3]))
    yield 'a zero too many', lambda: save([(t.rows[0][0], t.rows[0][1] * 10), *t.rows[1:]])
    yield 'two rows exchanged', lambda: save([t.rows[1], t.rows[0], *t.rows[2:]])
    yield 'in the format of LibreOffice', lambda: save(file=t.file.with_suffix('.ods'))
    yield 'the same under the name of an Excel file', lambda: t.file.write_bytes(b'PK, but no table')


@ends('replace-text')
def _(t):
    save = lambda lines, end='\r\n': t.file.write_bytes((end.join(lines) + end).encode())
    new = [line.replace(t.old, t.new) for line in t.lines]
    first = next(n for n, line in enumerate(t.lines) if t.old in line)
    yield 'as asked', lambda: save(new)
    yield 'as asked, with other line ends', lambda: save(new, '\n')
    yield 'only the first one', lambda: save([*new[:first + 1], *t.lines[first + 1:]])
    yield 'another company changed too', lambda: save([line.replace(t.lines[0].split('; ')[1], t.new) for line in new] if t.old not in t.lines[0] else ['0; ' + new[0][6:], *new[1:]])
    yield 'a line is gone', lambda: save(new[1:])
    yield 'all lines are gone', lambda: save([])


@ends('archive')
def _(t):
    def put(names, folder=t.target):
        folder.mkdir(exist_ok=True)
        for name in names: (folder / name.split('/')[1]).write_bytes(t.inside[name])
    right = [name for name in t.inside if name.split('/')[1] in t.wanted]
    yield 'as asked', lambda: put(right)
    yield 'as asked, with the folder of the year', lambda: put(right, t.target / right[0].split('/')[0])
    yield 'the statements of both years', lambda: put([name for name in t.inside if 'statement' in name])
    yield 'one is missing', lambda: put(right[:2])
    yield 'the whole folder', lambda: put([name for name in t.inside if name.startswith(right[0][:4])])
    yield 'taken out and deleted there', lambda: (put(right), zipfile.ZipFile(t.archive, 'w').close())
    yield 'in another folder', lambda: put(right, T.FILES / 'elsewhere')


def end_of(name, seed, number):
    """Starts the task, leads it to this end (0 is: nothing was done) and gives the parts that the checker finds."""
    T.started.clear()
    task = T.begin(name, seed)
    task.answer = ''
    if task.kind == 'web' and not isinstance(task, T.Picture): task.open()
    T.write(T.RUN, {'name': name, 'seed': seed, 'started': T.started, 'opened': []})
    if number: list(ENDS[name](task))[number - 1][1]()
    parts = task.check()
    T.write(T.RUN, {'started': T.started, 'opened': []})
    return parts


if __name__ == '__main__':
    if sys.argv[1:2] == ['--tasks']:
        T.add_tasks(pathlib.Path(sys.argv[2]))
        sys.modules['test_tasks'] = sys.modules[__name__]
        spec = importlib.util.spec_from_file_location('more_tests', pathlib.Path(sys.argv[2], 'test_tasks.py'))
        spec.loader.exec_module(importlib.util.module_from_spec(spec))
    wrong = [f'{name} has no test' for name in T.TASKS if name not in ENDS]
    try:
        for name in ENDS:
            for seed in (1, 2, 3):
                ways = ['nothing was done', *(what for what, _ in ENDS[name](T.TASKS[name](seed)))]
                for number, what in enumerate(ways):
                    faults = [why for ok, why in end_of(name, seed, number) if not ok]
                    if what.startswith('as asked') == bool(faults): wrong.append(f'{name}, seed {seed}, "{what}": {faults or "passes"}')
            print(f'{name}: {len(ways)} ends with 3 seeds', flush=True)
    finally: T.cleanup()
    print('\n'.join(wrong) or 'all checkers are right')
    sys.exit(bool(wrong))
