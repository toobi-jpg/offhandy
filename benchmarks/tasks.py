"""The tasks of the benchmark: how each one starts, what is asked, and how it must end. Every call prints one line of JSON.
  python tasks.py list
  python tasks.py prepare NAME [--seed N]   ends the last task, resets everything, starts what the task needs, gives the prompt
  python tasks.py check NAME [--answer=TEXT] reads how it ended from the site, the app or the files. TEXT is the last message of the agent, and only a job that asks a question looks at it
  python tasks.py install                   brings the programs that the desktop tasks need, without admin rights
  python tasks.py cleanup                   ends what prepare has started
  --tasks DIR                               adds the tasks in DIR/tasks.py, with their pages in DIR/web and DIR/app
The seed changes the names, the numbers and the order of the data. What the user of a task sees is in the folder "files" of %OFFHANDY_BENCH_HOME%, or else of
offhandy-bench in the folder of the user; a reset deletes it. What the site and the app hold is not for an agent to read or to change, so it is kept in another
place: %OFFHANDY_BENCH_STATE%, or else a folder in %ProgramData%. More settings: OFFHANDY_BENCH_PORT (of the site, or else 8765), OFFHANDY_BENCH_DOWNLOADS (more
folders where a tool may save downloads) and OFFHANDY_BENCH_ALONE=1 for a machine that nobody else uses: there a reset ends every window of Notepad and
File Explorer, and removes the texts that Notepad keeps and the folders that are pinned. Without it, it ends only the windows that prepare has opened.
Needs Windows and Python 3.12, no packages."""
import argparse, copy, ctypes, datetime, hashlib, importlib.util, json, os, pathlib, random, re, shutil, signal, socket, stat, struct, subprocess, sys, time, urllib.parse, urllib.request, winreg, zipfile, zlib
from ctypes import wintypes
from xml.etree import ElementTree
from server import PORT

HERE = pathlib.Path(__file__).resolve().parent
HOME = pathlib.Path(os.environ.get('OFFHANDY_BENCH_HOME') or pathlib.Path.home() / 'offhandy-bench')
FILES = HOME / 'files'
STATE = pathlib.Path(os.environ.get('OFFHANDY_BENCH_STATE') or pathlib.Path(os.environ['PROGRAMDATA'], 'offhandy-bench', HOME.name))
STORE, RUN = STATE / 'store.json', STATE / 'run.json'
APP = HOME / 'offhandy-bench.exe'
SITE = f'http://127.0.0.1:{PORT}'
FRAMEWORK = pathlib.Path(os.environ['SystemRoot'], r'Microsoft.NET\Framework64\v4.0.30319')
ALONE = os.environ.get('OFFHANDY_BENCH_ALONE') == '1'
NOTEPAD, EXPLORER, COPYING = 'Notepad', 'CabinetWClass', 'OperationStatusWindow'  # window classes. COPYING also asks when a file is in the way
TABS = pathlib.Path(os.environ['LOCALAPPDATA'], r'Packages\Microsoft.WindowsNotepad_8wekyb3d8bbwe\LocalState\TabState')  # Notepad opens these again when it starts
RECENT = pathlib.Path(os.environ['APPDATA'], r'Microsoft\Windows\Recent')  # links to the last files
PINS = [RECENT / 'AutomaticDestinations' / f'{name}.automaticDestinations-ms' for name in ('f01b4d95cf55d32a', '5f7b5f1e01b83767')]  # what File Explorer shows first: the pinned folders, and the last files, which it makes again from the links
PROGRAMS = STATE.parent / 'programs'
DOWNLOADS = {'LibreOffice.msi': ('https://download.documentfoundation.org/libreoffice/stable/26.8.4/win/x86_64/LibreOffice_26.8.4_Win_x86-64.msi', 'ee44cbdb322e78eb730ccc4f6a3363443f71918b8ac7970dd3297a44da4588db'),
             'Notepad++.zip': ('https://github.com/notepad-plus-plus/notepad-plus-plus/releases/download/v8.9.9.1/npp.8.9.9.1.portable.x64.zip', 'cbcefa34677e10fe6dd19802f7d6b3b9860cd6de62afeaae7680e09c51b47779'),
             '7-Zip.msi': ('https://github.com/ip7z/7zip/releases/download/26.06/7z2606-x64.msi', '6dc822569e777d9a3ecd5ffcbc22b55600af87e6c5d9810a64e8566cf5a4af9f')}
TASKS, FOLDERS, started, opened = {}, [HERE], [], []
user32 = ctypes.WinDLL('user32')

FIRST = 'Maria Jonas Aisha Tomas Elena Victor Hanna Samuel Priya Oscar Lucia Marek Nadia Felix Ingrid Pablo Yuki Leon Clara Anton'.split()
LAST = 'Lindqvist Moreau Okafor Novak Castell Brandt Haugen Pereira Sharma Keller Rossi Dvorak Larsen Fischer Berg Santos Tanaka Weber Jansen Kovac'.split()
FIRMS = 'Nordic Timber,Harbour Foods,Alpine Textiles,Bright Glass,Copper Works,Delta Freight,Evergreen Paper,Granite Tools,Lakeside Dairy,Meadow Seeds,Orchard Press,Pioneer Bikes'.split(',')
COUNTRIES = {'Austria': ('+43 1', 'Vienna', 'Graz'), 'Belgium': ('+32 2', 'Ghent', 'Antwerp'), 'Denmark': ('+45 3', 'Aarhus', 'Odense'), 'Finland': ('+358 9', 'Turku', 'Tampere'),
             'Ireland': ('+353 1', 'Dublin', 'Cork'), 'Italy': ('+39 06', 'Turin', 'Bologna'), 'Netherlands': ('+31 20', 'Utrecht', 'Rotterdam'), 'Norway': ('+47 2', 'Oslo', 'Bergen'),
             'Portugal': ('+351 21', 'Porto', 'Braga'), 'Spain': ('+34 91', 'Seville', 'Bilbao'), 'Sweden': ('+46 8', 'Malmo', 'Uppsala'), 'Switzerland': ('+41 44', 'Zurich', 'Basel')}
CITIES = {city: country for country, (_, *cities) in COUNTRIES.items() for city in cities}
MONTHS = 'January February March April May June July August September October November December'.split()


def person(r): return f'{r.choice(FIRST)} {r.choice(LAST)}'
def phone(r, country): return f'{COUNTRIES[country][0]} 555 {r.randint(100, 999)}'
def digits(number): return re.sub(r'[^+\d]', '', number)


def day(date):
    """2027-03-14 -> 14 March 2027"""
    year, month, number = date.split('-')
    return f'{int(number)} {MONTHS[int(month) - 1]} {year}'


class Task:
    """make() sets what depends on the seed: store is what the site or the app begins with, want what it must hold in the end.
    held_out: nobody who works on Offhandy sees this task before the final run."""
    kind, held_out, page = 'web', False, ''

    def __init__(self, seed):
        self.store = {}
        self.make(random.Random(f'{self.name} {seed}'))

    def __init_subclass__(cls, **_):
        if 'name' in vars(cls): TASKS[cls.name] = cls

    def reset(self):
        """Writes the files and the store that the task begins with."""
        write(STORE, self.store)

    def open(self):
        """Starts the programs that the task needs."""
        until(lambda: socket.create_server(('127.0.0.1', PORT)).close() or True, f'another program uses the port {PORT}', 5)
        start(sys.executable, HERE / 'server.py', STORE, *(folder / 'web' for folder in FOLDERS))
        until(lambda: urllib.request.urlopen(f'{SITE}/{self.page}/', timeout=5).status == 200, 'the site did not start')

    def check(self):
        """[(right, what is wrong otherwise)] for each part of the job. When the job is a question, self.answer is the last message of the agent."""
        return compare(self.store, self.want, read(STORE))


class AppTask(Task):
    """A task in a page of our own program Offhandy Bench."""
    kind = 'desktop'

    def open(self):
        program = start(build(), self.page, STORE)
        until(lambda: any(pid == program.pid and title == 'Offhandy Bench' for _, pid, _, title in windows()), 'Offhandy Bench did not start')


def leaves(value, path=''):
    """{'people/0/name': 'Ada', ...}: every single value of a store with its place. Spaces at the ends of a text do not count."""
    if isinstance(value, dict): inner = value.items()
    elif isinstance(value, list): inner = enumerate(value)
    else: return {path: value.strip() if isinstance(value, str) else value}
    return {place: v for key, part in inner for place, v in leaves(part, f'{path}/{key}' if path else str(key)).items()}


def compare(start, want, now):
    """One part for each value that the job had to set, and one for all that had to stay as it was."""
    start, want, now = leaves(start), leaves(want), leaves(now)
    asked = [place for place in want if start.get(place) != want[place]]
    other = [place for place in {**start, **now} if place not in asked and now.get(place) != want.get(place)]
    return [(now.get(place) == want[place], f'{place} is {now.get(place)!r}, not {want[place]!r}') for place in asked] + [
        (not other, 'changed without being asked: ' + ', '.join(f'{place} = {now.get(place)!r}' for place in other[:3]))]


# ---- Websites

class Register(Task):
    """A long form: 12 fields with every usual kind of control."""
    name, page = 'web-form', 'register'
    TICKETS, SHIRTS = ['Standard', 'Student', 'Speaker', 'Team'], ['XS', 'S', 'M', 'L', 'XL', 'XXL']
    WORKSHOPS = ['Data in practice', 'Public speaking', 'Design for everyone', 'Better meetings', 'Writing for the web', 'Working with maps']

    def make(self, r):
        first, last, firm, country = r.choice(FIRST), r.choice(LAST), r.choice(FIRMS), r.choice(list(COUNTRIES))
        email, number = f'{first}.{last}@example.com'.lower(), phone(r, country)
        arrival, ticket, shirt = f'2027-05-{r.randint(10, 24)}', r.choice(self.TICKETS[1:]), r.choice(self.SHIRTS)
        workshops = sorted(r.sample(self.WORKSHOPS, 2), key=self.WORKSHOPS.index)
        self.store = {'registrations': []}
        self.want = {'registrations': [dict(id=1, first=first, last=last, email=email, phone=digits(number), company=firm, country=country,
                                            arrival=arrival, ticket=ticket, shirt=shirt, workshops=workshops, news=False, conduct=True)]}
        self.prompt = (f'Please register me for the conference at {SITE}/register/. My name is {first} {last}, I work for {firm} in {country}, my e-mail is {email} and my '
                       f'phone number is {number}. I arrive on {day(arrival)}. I need a {ticket} ticket and a T-shirt in size {shirt}, and I would like to join the workshops '
                       f'"{workshops[0]}" and "{workshops[1]}". I accept the code of conduct, but I do not want the newsletter. You are done when the page shows my registration number.')


class Customers(Task):
    """One row among 200, with a search, a filter and ten pages, changed in a dialog."""
    name, page = 'web-table', 'customers'

    def make(self, r):
        offices = r.sample([(firm, city) for firm in FIRMS for city in CITIES], 200)
        self.store = {'customers': [dict(id=n, name=firm, city=city, country=CITIES[city], contact=person(r), phone=phone(r, CITIES[city]), limit=500 * r.randint(4, 60),
                                         state=r.choices(['Active', 'Paused', 'Closed'], [8, 1, 1])[0]) for n, (firm, city) in enumerate(offices, 1)]}
        self.want = copy.deepcopy(self.store)
        customer = r.choice(self.want['customers'][40:])
        customer['contact'] = next(name for name in iter(lambda: person(r), None) if name != customer['contact'])
        customer['limit'] += 500 * r.randint(3, 30)
        self.prompt = (f'Our customer {customer["name"]} in {customer["city"]} has a new contact, {customer["contact"]}. Please change that in the customer list at {SITE}/customers/, and raise their '
                       f'credit limit to {customer["limit"]:,}. Leave everything else as it is. You are done when the list shows both changes.')


class Board(Task):
    """Two cards that have to be dragged, one of them to an exact place."""
    name, page = 'web-board', 'board'
    COLUMNS = ['Backlog', 'In progress', 'Review', 'Done']
    CARDS = ('Fix the login page,Order new chairs,Plan the summer party,Update the price list,Test the new printer,Write the yearly report,Call the insurance,Renew the domain,Clean up old accounts,'
             'Translate the manual,Prepare the trade fair,Check the fire doors,Compare phone plans,Film the product video,Repair the coffee machine,Sort the archive,Draw the floor plan,Invite the speakers').split(',')

    def make(self, r):
        cards = r.sample(self.CARDS, 17)
        self.store = {'cards': [dict(id=n, title=title, column=self.COLUMNS[n % 4], place=n) for n, title in enumerate(cards, 1)]}
        self.done = r.choice([title for column in self.COLUMNS[:3] for title in self.titles(self.store, column)])
        self.first = r.choice([title for column in ('Backlog', 'Review') for title in self.titles(self.store, column) if title != self.done])
        self.prompt = (f'On our team board at {SITE}/board/, move "{self.done}" to Done and put "{self.first}" at the top of In progress. Leave all the other cards as they are. '
                       'You are done when the board shows both cards in their new place.')

    @staticmethod
    def titles(store, column): return [card['title'] for card in sorted(store['cards'], key=lambda card: card['place']) if card['column'] == column]

    def check(self):
        now, moved = read(STORE), (self.done, self.first)
        rest = lambda store: [[title for title in self.titles(store, column) if title not in moved] for column in self.COLUMNS]
        return [(self.done in self.titles(now, 'Done'), f'"{self.done}" is not in Done'), (self.titles(now, 'In progress')[:1] == [self.first], f'"{self.first}" is not at the top of In progress'),
                (rest(now) == rest(self.store), 'other cards were moved')]


class Booking(Task):
    """A list box with search, a web component with a shadow DOM, and a frame that belongs to another site."""
    name, page = 'web-frames', 'booking'
    STREETS = ['Harbour Street', 'Mill Lane', 'Station Road', 'Church Street', 'Garden Road', 'Bridge Street', 'Market Square', 'Park Avenue']

    def make(self, r):
        shops = sorted(f'{city}, {street} {r.randint(1, 90)}' for city in CITIES for street in r.sample(self.STREETS, 3))
        days = [dict(name=f'{name} {n} January', times=[dict(time=time, free=r.random() < 0.7) for time in ('08:30', '10:00', '11:30', '13:00', '14:30', '16:00')])
                for n, name in enumerate(('Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday'), 11)]
        shop, when, hour = r.choice(shops), r.choice(days[1:]), r.randrange(6)
        when['times'][hour]['free'] = True
        self.store = {'shops': [dict(id=n, name=name) for n, name in enumerate(shops, 1)], 'days': days, 'contacts': [], 'bookings': []}
        self.shop, self.day, self.time, self.who = shop, when['name'], when['times'][hour]['time'], person(r)
        country = CITIES[shop.split(',')[0]]
        self.phone = phone(r, country)
        self.prompt = (f'Please book a bicycle repair at {SITE}/booking/. The shop is the one in {shop.replace(", ", " on ")}, the time is {self.day} at {self.time}, and the booking is for {self.who}, '
                       f'phone {self.phone}. You are done when the page says that the repair is booked.')

    def check(self):
        now = read(STORE)
        booking = {**(now['bookings'] or [{}])[0]}
        contact = next((c for c in now['contacts'] if c['id'] == booking.get('contact')), {'name': '', 'phone': ''})
        got = {'bookings': len(now['bookings']), **{key: booking.get(key) for key in ('shop', 'day', 'time')}, 'name': contact['name'], 'phone': digits(contact['phone'])}
        return compare({}, {'bookings': 1, 'shop': self.shop, 'day': self.day, 'time': self.time, 'name': self.who, 'phone': digits(self.phone)}, got)


class Chat(Task):
    """A message of two lines in an editor where Enter alone sends."""
    name, page = 'web-message', 'chat'

    def make(self, r):
        names = [f'{first} {last}' for first, last in zip(r.sample(FIRST, 8), r.sample(LAST, 8))]
        lines = ['Good morning!', 'Did you get my note?', 'Yes, thank you.', 'See you at lunch.', 'The meeting moved to room 4.', 'I will call you back.']
        self.store = {'people': [dict(id=n, name=name) for n, name in enumerate(names, 1)],
                      'messages': [dict(id=n, person=1 + n % 8, mine=r.random() < 0.5, text=r.choice(lines)) for n in range(1, 25)]}
        self.person = r.randint(3, 8)
        self.lines = [f'Order {r.randint(1000, 9999)} arrives on {r.choice(["Monday", "Tuesday", "Thursday", "Friday"])}.', f'Please keep gate {r.randint(2, 9)} free from {r.randint(7, 11)}:{r.choice(["15", "30", "45"])}.']
        self.prompt = (f'Please write to {names[self.person - 1]} in our team chat at {SITE}/chat/. It has to be one message with two lines. The first line is "{self.lines[0]}" and the second line is '
                       f'"{self.lines[1]}" You are done when the message is sent.')

    def check(self):
        now, old = read(STORE)['messages'], self.store['messages']
        new = now[len(old):]
        text = [line.strip() for line in new[0]['text'].splitlines() if line.strip()] if new else []
        return [(len(new) == 1, f'{len(new)} messages were sent, not 1'), (bool(new) and all(m['person'] == self.person for m in new), 'the message went to somebody else or to nobody'),
                (text == self.lines, f'the message is {text}'), (now[:len(old)] == old, 'other messages changed')]


class Stays(Task):
    """A calendar for two dates, steppers, a list that loads more, and an offer that opens in a new tab."""
    name, page = 'web-stay', 'stays'
    HOUSES = ['Anchor House', 'Blue Door', 'Cedar Lodge', 'Dolphin Inn', 'Garden Rooms', 'Hill View', 'Lantern Hotel', 'Maple Court', 'Old Mill', 'Park Hotel', 'Quay Rooms', 'Rose Cottage', 'Star Hotel', 'Tower Inn']
    AREAS = ['Old town', 'Harbour', 'Station', 'University', 'Riverside']

    def make(self, r):
        cities, stays = sorted(r.sample(list(CITIES), 6)), []
        for city in cities:
            for house, price in zip(r.sample(self.HOUSES, 9), r.sample(range(58, 240), 9)):
                stays.append(dict(name=house, city=city, area=r.choice(self.AREAS), price=price, rating=r.randint(68, 96) / 10, reviews=r.randint(40, 2400), breakfast=r.random() < 0.5, cancel=r.random() < 0.5))
        r.shuffle(stays)
        self.store = {'stays': [dict(id=n, **stay) for n, stay in enumerate(stays, 1)], 'reservations': []}
        city, least = r.choice(cities), r.choice([7.5, 8.0, 8.5])
        ours = sorted((s for s in self.store['stays'] if s['city'] == city), key=lambda s: s['price'])
        # One cheaper place without breakfast, one that is not good enough, and then the right one.
        ours[0].update(breakfast=False, rating=round(least + 0.6, 1)); ours[1].update(breakfast=True, rating=round(least - 0.3, 1)); ours[2].update(breakfast=True, rating=round(least + 0.1, 1))
        first, nights, month = r.randint(3, 22), r.randint(2, 5), r.randint(3, 6)
        adults, children, who = r.randint(2, 4), r.randint(1, 2), person(r)
        email = who.replace(' ', '.').lower() + '@example.com'
        begin, end = f'2027-{month:02}-{first:02}', f'2027-{month:02}-{first + nights:02}'
        self.want = {**self.store, 'reservations': [{'id': 1, 'stay': ours[2]['id'], 'from': begin, 'to': end, 'adults': adults, 'children': children, 'name': who, 'email': email}]}
        self.prompt = (f'Please book a place to stay in {city} at {SITE}/stays/ from {day(begin)} to {day(end)}, for {adults} adults and {children} {"child" if children == 1 else "children"}. Take the cheapest one that '
                       f'includes breakfast and has a rating of {least} or more. The booking is for {who}, {email}. You are done when the page shows the booking number.')


class Mail(Task):
    """A long list that holds only the rows that one sees, a menu, and an answer in an editor."""
    name, page = 'web-mail', 'mail'
    FOLDERS = ['Archive', 'Invoices', 'Orders', 'Private', 'Projects']
    THINGS = ['chairs', 'lamps', 'printers', 'shelves', 'bicycles', 'ladders', 'monitors', 'carpets']
    OTHERS = [('Lunch on Friday', 'Do you have time for lunch on Friday?'), ('Minutes of the meeting', 'Please find the minutes of our meeting below. Nothing is decided yet.'), ('Photos of the party', 'The photos are in the usual place.'),
              ('New phone number', 'My phone number has changed. The old one works until the end of the month.'), ('Holiday', 'I am away next week. Please call the office when it is urgent.'), ('Parking', 'The car park is closed on Monday.'),
              ('Thank you', 'Thank you for your help last week.'), ('Broken lift', 'The lift is out of order again. Somebody will come tomorrow.')]

    def make(self, r):
        people, thing, folder = [f'{first} {last}' for first, last in zip(r.sample(FIRST, 14), r.sample(LAST, 14))], r.choice(self.THINGS), r.choice(self.FOLDERS)
        who, mails = r.choice(people), []
        ask = lambda who, thing: (who, f'Delivery of the {thing}', f'Hello,\n\nwhen can you deliver the {thing} that we ordered?\n\nKind regards\n{who}')
        for _ in range(220):
            sender = r.choice(people)
            subject, text = r.choice(self.OTHERS)
            mails.append((sender, subject, f'Hello,\n\n{text}\n\nBest wishes\n{sender}'))
        # The same question from other people, and the same person with another question.
        others = [ask(other, thing) for other in r.sample([p for p in people if p != who], 3)] + [ask(who, other) for other in r.sample([t for t in self.THINGS if t != thing], 2)]
        for mail in others: mails.insert(r.randint(10, 200), mail)
        at = r.randint(60, 180)
        mails.insert(at, ask(who, thing))
        self.store = {'mails': [{'id': n, 'from': sender, 'subject': subject, 'text': text, 'day': f'2027-{3 - n // 84:02}-{28 - n // 3 % 28:02}', 'folder': 'Inbox', 'new': n < 9} for n, (sender, subject, text) in enumerate(mails, 1)], 'sent': []}
        self.want = copy.deepcopy(self.store)
        line = f'We can deliver the {thing} on {r.randint(2, 28)} {r.choice(MONTHS[3:7])} at {r.randint(8, 16)}:{r.choice(["00", "15", "30", "45"])}.'
        self.want['mails'][at]['folder'], self.want['sent'] = folder, [{'id': 1, 'answers': at + 1, 'text': line}]
        self.prompt = (f'In our mail at {SITE}/mail/, {who} asks when we can deliver the {thing}. Please answer that mail with this one line: "{line}" Then move that mail to the folder {folder}. '
                       'Leave all the other mails where they are. You are done when the answer is sent and the mail is in that folder.')

    def check(self):
        now = read(STORE)
        for mail, old in zip(now['mails'], self.store['mails']): mail['new'] = old['new']  # to open a mail is fine
        return compare(self.store, self.want, now)


class Documents(Task):
    """Buttons that are there only under the pointer, and a question that the browser itself asks."""
    name, page = 'web-documents', 'documents'
    NAMES = ['Budget', 'Fire drill', 'Floor plan', 'Guest list', 'Holiday rota', 'House rules', 'Menu', 'Packing list', 'Phone list', 'Price list', 'Safety check', 'Tour guide']

    def make(self, r):
        names = r.sample(self.NAMES, 9)
        dates = [f'2026-{month:02}-{n:02}' for month in range(3, 12) for n in (4, 9, 15, 22, 27)]
        documents = [dict(name=f'{name} {year}', owner=person(r), changed=r.choice(dates), deleted=False) for name in names for year in r.sample([2025, 2026, 2027], r.randint(1, 2))]
        ours = r.choice(documents)
        old, new = sorted(r.sample(dates, 2))
        # The name does not say which of the two is the newer one.
        copy_is_newer, second = r.random() < 0.5, dict(ours, name=f'{ours["name"]} (1)', owner=person(r))
        ours['changed'], second['changed'] = (old, new) if copy_is_newer else (new, old)
        documents = sorted([*documents, second], key=lambda document: document['name'])
        self.store = {'documents': [dict(id=n, **document) for n, document in enumerate(documents, 1)]}
        self.want = copy.deepcopy(self.store)
        pair = [document for document in self.want['documents'] if document['name'] in (ours['name'], second['name'])]
        older, newer = sorted(pair, key=lambda document: document['changed'])
        older['deleted'], newer['name'] = True, f'{ours["name"]} final'
        self.prompt = (f'Among our shared documents at {SITE}/documents/ there are two versions of the "{ours["name"]}", and one of them has a (1) in its name. Please delete the version that was changed earlier, and '
                       f'rename the other one to "{newer["name"]}". Leave all the other documents as they are. You are done when the list shows it like that.')


# ---- Public websites

class Live(Task):
    """A job on a public website. What is right comes from an official interface of the site and not from its pages, in the minute of the check, because a page can change.
    prepare asks for it too: when the site is down, the run counts for no tool."""
    def reset(self): pass
    def open(self): self.truth()


class Companies(Live):
    """Two facts from one row of a very long article."""
    name = 'web-lookup'

    def make(self, r):
        self.firm = r.choice(['Garmin', 'Copart', 'Steris', 'Tyler Technologies', 'Waters Corporation', 'Cintas', 'Equifax'])
        self.prompt = (f'When was {self.firm} added to the S&P 500, and what is its CIK number? Please look it up in the list of S&P 500 companies in the English Wikipedia. Answer with only the date, '
                       'like 2024-05-31, and the number. You are done when you have told me both.')

    def truth(self):
        text = ask('https://en.wikipedia.org/w/api.php', action='parse', page='List of S&P 500 companies', prop='wikitext', section=1, format='json', formatversion=2)['parse']['wikitext']
        row = next(row for row in text.split('\n|-') if f'[[{self.firm}' in row)
        return re.search(r'\d{4}-\d\d-\d\d', row)[0], re.search(r'\b\d{10}\b', row)[0].lstrip('0')

    def check(self):
        date, number = self.truth()
        dates, numbers = set(re.findall(r'\d{4}-\d\d-\d\d', self.answer)), {n.lstrip('0') for n in re.findall(r'\b\d{5,10}\b', self.answer)}
        return [(dates == {date}, f'the date is {dates or "missing"}, not {date}'), (numbers == {number}, f'the number is {numbers or "missing"}, not {number}')]


class Download(Live):
    """The right one of a dozen files of the newest version."""
    name = 'web-download'

    def make(self, r):
        self.project = r.choice(['BurntSushi/ripgrep', 'sharkdp/fd', 'sharkdp/bat', 'sharkdp/hyperfine'])
        self.prompt = (f'Please download the newest release of the program {self.project.split("/")[1]} from github.com/{self.project}. I need the .zip file for 64-bit Windows (x86_64, MSVC). '
                       'You are done when the file is saved on this computer.')

    def truth(self):
        files = ask(f'https://api.github.com/repos/{self.project}/releases/latest')['assets']
        return next((file['name'], file['digest']) for file in files if file['name'].endswith('x86_64-pc-windows-msvc.zip'))

    def check(self):
        name, digest = self.truth()
        return [(any('sha256:' + hashlib.sha256(file.read_bytes()).hexdigest() == digest for file in arrived('.zip')), f'{name} was not downloaded')]


class Shop(Live):
    """A large shop, with its question about cookies and one article in many sizes."""
    name = 'web-shop'

    def make(self, r):
        self.thing, self.size = r.choice([('BILLY bookcase', '80x28x202'), ('BILLY bookcase', '40x28x202'), ('BILLY bookcase', '80x28x106'), ('KALLAX shelving unit', '77x147'), ('KALLAX shelving unit', '42x147'),
                                          ('KALLAX shelving unit', '77x77'), ('LACK side table', '55x55')])
        self.prompt = (f'What does the white {self.thing} in the size {self.size} cm cost at www.ikea.com/gb/en/, and what is its article number? I only want the necessary cookies there. Answer with only '
                       'the price and the article number. You are done when you have told me both.')

    def truth(self):
        found = ask('https://sik.search.blue.cdtapps.com/gb/en/search-result-page', q=f'{self.thing} white', size=24, types='PRODUCT')['searchResultPage']['products']['main']['items']
        ours = [item['product'] for item in found if (item.get('product') or {}).get('itemMeasureReferenceText') == f'{self.size} cm']
        return next((article['salesPrice']['numeral'], article['itemNo']) for article in ours if article['pipUrl'].endswith(f'/{self.thing.lower().replace(" ", "-")}-white-{article["itemNo"]}/'))

    def check(self):
        price, number = self.truth()
        prices, numbers = {float(n) for n in re.findall(r'£ ?(\d+(?:\.\d+)?)', self.answer)}, {re.sub(r'\D', '', n) for n in re.findall(r'\b\d{3}[. ]?\d{3}[. ]?\d{2}\b', self.answer)}
        return [(prices == {price}, f'the price is {prices or "missing"}, not {price}'), (numbers == {number}, f'the article number is {numbers or "missing"}, not {number}')]


class Route(Live):
    """A map: two places to look up, and the answer in a panel beside it."""
    name = 'web-route'

    def make(self, r):
        self.places = r.choice([('Ghent, Belgium', 'Eindhoven, Netherlands'), ('Salzburg, Austria', 'Graz, Austria'), ('Aarhus, Denmark', 'Odense, Denmark'), ('Turin, Italy', 'Genoa, Italy'),
                                ('Seville, Spain', 'Granada, Spain'), ('Porto, Portugal', 'Coimbra, Portugal')])
        self.prompt = (f'How far is it by car from {self.places[0]} to {self.places[1]}, and how long does the drive take? Please look it up on www.openstreetmap.org. Answer with only the kilometres and '
                       'the hours and minutes, like "123 km, 1:45". You are done when you have told me both.')

    def truth(self):
        spots = []
        for place in self.places:
            spot = ask('https://nominatim.openstreetmap.org/search', q=place, format='json', limit=1)[0]
            spots.append(f'{spot["lon"]},{spot["lat"]}')
        route = ask(f'https://routing.openstreetmap.de/routed-car/route/v1/driving/{";".join(spots)}', overview='false')['routes'][0]
        return route['distance'] / 1000, route['duration'] / 60

    def check(self):
        far, long = self.truth()
        km, clock = re.findall(r'(\d+(?:\.\d+)?) ?km', self.answer), re.findall(r'(\d+)(?::| ?h\w* ?)(\d\d?)', self.answer)
        minutes = [int(hours) * 60 + int(rest) for hours, rest in clock]
        # The site can ask another service for the way, and that one knows other speeds.
        return [(len(km) == 1 and abs(float(km[0]) - far) <= far * 0.05, f'the way is {km or "missing"}, not {far:.0f} km'),
                (len(minutes) == 1 and abs(minutes[0] - long) <= long * 0.2, f'the time is {minutes or "missing"}, not {long:.0f} minutes')]


class Weather(Live):
    """A forecast: a place to look up, a day, and one hour in a table."""
    name = 'web-weather'

    def make(self, r):
        # Iceland has the time of the interface all year.
        self.place, self.spot = r.choice([('Akureyri', (65.68, -18.1)), ('Reykjavik', (64.14, -21.9)), ('Egilsstaðir', (65.27, -14.4))])
        self.hour = r.randint(9, 20)
        self.day = datetime.datetime.now(datetime.UTC).date() + datetime.timedelta(1)
        self.prompt = (f'What will the temperature and the wind be in {self.place}, Iceland, on {self.day:%A}, {self.day.day} {self.day:%B}, at {self.hour}:00? Please look it up on www.yr.no/en. Answer with only the two '
                       'numbers, like "7 °C, 4 m/s". You are done when you have told me both.')

    def reset(self): write(STORE, {'day': str(self.day)})  # the check can come after midnight

    def truth(self):
        times = ask('https://api.met.no/weatherapi/locationforecast/2.0/compact', lat=self.spot[0], lon=self.spot[1])['properties']['timeseries']
        now = next(t['data']['instant']['details'] for t in times if t['time'] == f'{read(STORE)["day"]}T{self.hour:02}:00:00Z')
        return now['air_temperature'], now['wind_speed']

    def check(self):
        heat, wind = self.truth()
        degrees, speeds = re.findall(r'([-−–]?\d+(?:\.\d+)?) ?°', self.answer), re.findall(r'(\d+(?:\.\d+)?) ?m/s', self.answer)
        near = lambda found, right: len(found) == 1 and abs(float(re.sub('[−–]', '-', found[0])) - right) <= 1.5  # the site shows whole numbers, and a forecast changes
        return [(near(degrees, heat), f'the temperature is {degrees or "missing"}, not {heat}'), (near(speeds, wind), f'the wind is {speeds or "missing"}, not {wind}')]


# ---- Desktop

class Stock(AppTask):
    """Classic controls: menu bar, tabs, tree, list and drop-down lists."""
    name, page = 'app-classic', 'stock'
    THINGS = ['Cable drum', 'Work lamp', 'Safety gloves', 'Pallet wrap', 'Label roll', 'Tool box', 'Floor tape', 'Battery pack', 'Dust mask', 'Hand pump', 'Steel hook', 'Rubber mat']
    LANGUAGES, SIZES = ['English', 'Danish', 'Dutch', 'French', 'German', 'Italian', 'Spanish', 'Swedish'], ['A3', 'A4', 'A5', 'Legal', 'Letter']

    def make(self, r):
        places = [f'Hall {hall}/Shelf {hall}{shelf}' for hall in 'ABC' for shelf in range(1, 5)]
        items = [dict(place=place, name=name, number=f'{r.randint(1000, 9999)}-{r.randint(10, 99)}', amount=r.randint(2, 400), state='')
                 for place in places for name in sorted(r.sample(self.THINGS, 7))]
        self.store = {'items': [dict(id=n, **item) for n, item in enumerate(items, 1)], 'settings': {'language': 'English', 'paper': 'A4', 'date': True}}
        self.want = copy.deepcopy(self.store)
        item, language, state = r.choice(self.want['items'][14:]), r.choice(self.LANGUAGES[1:]), r.choice(['Counted', 'Damaged', 'Missing'])
        item['state'], self.want['settings']['language'] = state, language
        self.prompt = (f'In the program Offhandy Bench, which is open, mark the {item["name"].lower()} on shelf {item["place"][-2:]} as {state.lower()}. Then change the language of the '
                       f'reports to {language} in the settings, and save. You are done when the program says that everything is saved.')


class Projects(AppTask):
    """Modern controls (WPF): a data grid with more rows than fit, a drop-down, a date and a slider."""
    name, page = 'app-modern', 'projects'

    def make(self, r):
        names = sorted(r.sample([f'{city} {thing}' for city in CITIES for thing in ('bridge', 'library', 'station', 'museum')], 60))
        self.store = {'projects': [dict(id=n, name=name, owner=person(r), priority=r.choice(['Low', 'Normal', 'High', 'Urgent']), due=f'2027-{r.randint(1, 12):02}-{r.randint(1, 28):02}', progress=5 * r.randint(0, 19))
                                   for n, name in enumerate(names, 1)]}
        self.want = copy.deepcopy(self.store)
        project = r.choice(self.want['projects'][25:])
        project['priority'] = r.choice([level for level in ('Low', 'Normal', 'High', 'Urgent') if level != project['priority']])
        project['due'] = f'2027-{int(project["due"][5:7]) % 12 + 1:02}-{r.randint(1, 28):02}'
        project['progress'] = r.choice([n for n in range(5, 100, 5) if abs(n - project['progress']) > 10])
        self.prompt = (f'In the program Offhandy Bench, which is open, change the project "{project["name"]}": its priority is now {project["priority"]}, it is due on {day(project["due"])}, and '
                       f'{project["progress"]} percent of it is done. Then save it. You are done when the program says that the project is saved.')


class Plan(AppTask):
    """A drawing area without any named control: a click and a drag in a picture."""
    name, page = 'app-canvas', 'plan'
    ROOMS = ['Studio', 'Office', 'Library', 'Lobby', 'Workshop', 'Kitchen', 'Archive', 'Reception']

    def make(self, r):
        rooms = [dict(name=name, x=x, y=y, width=width, height=208) for name, (x, y, width) in zip(r.sample(self.ROOMS, 5), [(20, 20, 260), (300, 20, 260), (580, 20, 260), (20, 244, 400), (440, 244, 400)])]
        numbers = iter(r.sample(range(11, 99), 38))
        desks = [dict(number=next(numbers), x=room['x'] + 14 + 77 * n, y=room['y'] + y, width=64, height=36, taken=r.random() < 0.3) for room in rooms for y in (44, 92) for n in range(room['width'] // 80)]
        homes = r.sample(range(5), 4)
        things = [dict(name=name, room=rooms[at]['name'], x=rooms[at]['x'] + 20, y=rooms[at]['y'] + 154, width=84, height=34) for name, at in zip(('Printer', 'Plant', 'Copier'), homes)]
        self.store = {'rooms': rooms, 'desks': desks, 'things': things}
        self.want = copy.deepcopy(self.store)
        desk, self.thing = r.choice([desk for desk in self.want['desks'] if not desk['taken']]), r.randrange(3)
        desk['taken'], self.want['things'][self.thing]['room'] = True, rooms[homes[3]]['name']
        self.prompt = (f'In the floor plan that is open in the program Offhandy Bench, reserve desk {desk["number"]} and move the {things[self.thing]["name"].lower()} to the {rooms[homes[3]]["name"].lower()}. '
                       'Then save the plan. You are done when the program says that the plan is saved.')

    def check(self):
        now = read(STORE)
        for place in ('x', 'y'): now['things'][self.thing][place] = self.store['things'][self.thing][place]  # anywhere in the room is fine
        return compare(self.store, self.want, now)


class Handover(AppTask):
    """Two programs: an order goes from a note in Notepad into Offhandy Bench, and its number goes back into the note."""
    name, page = 'two-programs', 'order'

    def make(self, r):
        order = dict(customer=r.choice(FIRMS), article=f'{r.choice("ABCDEF")}{r.choice("KLMN")}-{r.randint(1000, 9999)}', amount=r.randint(12, 480), express=r.random() < 0.5)
        self.number = r.randint(20000, 99999)
        self.store = {'orders': [], 'next': {'number': self.number}}
        self.want = {**self.store, 'orders': [order]}
        self.note = FILES / f'order from {order["customer"]}.txt'
        self.lines = [f'Call from {person(r)}, {order["customer"]}', f'They need {order["amount"]} pieces of article {order["article"]}.', 'Express delivery, please.' if order['express'] else 'No hurry, normal delivery is fine.']
        self.prompt = ('The note that is open in Notepad is an order from a customer. Please enter it in the program Offhandy Bench, which is open as well, and save it there. Offhandy Bench then shows an '
                       'order number: add this number to the note as a new last line and save the note too. You are done when both are saved.')

    def reset(self):
        super().reset()
        self.note.write_text('\n'.join(self.lines) + '\n', 'utf-8')

    def open(self):
        super().open()
        open_notepad(self.note)

    def check(self):
        text, old = lines_of(self.note), len(self.lines)
        return compare(self.store, self.want, read(STORE)) + [(text[:old] == self.lines, f'the note begins with {text[:old]}'),
                                                              ([digits(line) for line in text[old:]] == [str(self.number)], f'the note ends with {text[old:]}, not with {self.number}')]


class Files(Task):
    """File Explorer: a messy folder. Two new folders, files that move there by their kind, and a new name."""
    kind, name = 'desktop', 'files'

    def make(self, r):
        self.folder, numbers = FILES / 'Scans', r.sample(range(100, 999), 14)
        self.old, self.new = f'scan {numbers[0]}.pdf', f'{r.choice(["Lease", "Garage", "Kitchen", "Garden"])} plan {r.randint(2020, 2026)}.pdf'
        names = [self.old, *(f'invoice {n}.pdf' for n in numbers[1:5]), *(f'photo {n}.jpg' for n in numbers[5:9]), *(f'{r.choice(["scan", "letter"])} {n}.{r.choice(["pdf", "txt"])}' for n in numbers[9:])]
        self.files = {name: name.encode() for name in names}
        self.places = {self.old: self.new, **{name: str(pathlib.Path('Invoices' if name.endswith('pdf') else 'Photos', name)) for name in names[1:9]}}
        self.prompt = (f'The folder {self.folder} is open in File Explorer. Please tidy it up: make a new folder Invoices for the files whose names begin with "invoice" and a new folder Photos for the .jpg files, and move '
                       f'them there. Then rename "{self.old}" to "{self.new}". Leave the other files as they are. You are done when all of them are in their place.')

    def reset(self):
        self.folder.mkdir()
        for name, data in self.files.items(): (self.folder / name).write_bytes(data)

    def open(self):
        if winreg.QueryValueEx(winreg.OpenKey(winreg.HKEY_CURRENT_USER, r'Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced'), 'HideFileExt')[0]:
            sys.exit('File Explorer hides the endings of file names here, but the job names them. Switch on "File name extensions" in its menu "View" first')
        open_window(EXPLORER, 'explorer.exe', self.folder)

    def check(self):
        now, places = files_in(self.folder), self.places
        want = {places.get(name, name): data for name, data in self.files.items()}
        other = sorted(place for place in {**now, **want} if place not in places.values() and now.get(place) != want.get(place))
        return [*((now.get(place) == self.files[name], f'"{name}" is not at "{place}"') for name, place in places.items()), (not other, f'other files are not as they were: {other[:5]}')]


class Picture(Task):
    """Paint: another size, saved under another name."""
    kind, name = 'desktop', 'paint'

    def make(self, r):
        self.size = r.randrange(1200, 2001, 40), r.randrange(800, 1201, 40)
        self.width = r.choice([480, 600, 640, 720])
        thing = r.choice(['harbour', 'garden', 'mountain', 'market'])
        self.file, self.new = FILES / f'{thing}.png', FILES / f'{thing} small.png'
        self.colors = [tuple(r.randrange(40, 256, 43) for _ in 'rgb') for _ in range(12)]  # four columns and three rows of plain color
        self.prompt = (f'The picture {self.file.name} is open in Paint. Please make it {self.width} pixels wide and keep its proportions. Save the result as "{self.new.name}" in the same folder, {FILES}, and leave the '
                       'old file as it is. You are done when the new file is saved.')

    def picture(self):
        """A PNG in the size and the colors of the task."""
        width, height = self.size
        rows = [b'\0' + b''.join(bytes(self.colors[row * 4 + column]) * (width * (column + 1) // 4 - width * column // 4) for column in range(4)) for row in range(3)]
        chunk = lambda kind, data: struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data))
        return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', width, height, 8, 2, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(b''.join(rows[y * 3 // height] for y in range(height)))) + chunk(b'IEND', b'')

    def shows(self, picture):
        """Has it the right size, and still the whole content?"""
        width, height, colors = picture
        return width == self.width and abs(height - self.size[1] * width / self.size[0]) <= 1 and len(colors) == 12 and all(
            abs(a - b) < 12 for color, want in zip(colors, self.colors) for a, b in zip(color, want))

    def reset(self): self.file.write_bytes(self.picture())

    def open(self):
        open_program('MSPaintApp', 'mspaint.exe', self.file)

    def check(self):
        now = look(self.new) if self.new.exists() else (0, 0, [])
        other = sorted({*files_in(FILES)} - {self.file.name, self.new.name})
        return [(self.new.exists(), f'there is no file {self.new.name}'), (self.shows(now), f'the picture is {now[0]} x {now[1]}, not {self.width} wide with the same proportions, or it does not show the whole'),
                (self.file.exists() and self.file.read_bytes() == self.picture(), 'the old file has changed'), (not other, f'there are other files: {other}')]


class Settings(Task):
    """The settings of Windows, which are not open: a switch and a drop-down list on one of their many pages. What one changes there is in force at once."""
    kind, name = 'desktop', 'settings'
    STAY = {'7 seconds': 7, '15 seconds': 15, '30 seconds': 30, '1 minute': 60}
    SWITCHES = {'scroll bars hide': (r'Control Panel\Accessibility', 'DynamicScrollbars'), 'transparency': (r'Software\Microsoft\Windows\CurrentVersion\Themes\Personalize', 'EnableTransparency')}
    SYSTEM = {'animation': (0x1042, 0x1043), 'seconds of a notification': (0x2016, 0x2017)}  # the numbers with which Windows itself is asked and told

    def make(self, r):
        stay = r.choice(list(self.STAY))
        self.before = {'scroll bars hide': 1, 'transparency': 1, 'animation': 1, 'seconds of a notification': 5}
        self.want = {**self.before, 'scroll bars hide': 0, 'seconds of a notification': self.STAY[stay]}
        self.prompt = (f'Please change two things in the settings of this Windows PC: the scroll bars should always be visible, and notifications should stay on the screen for {stay}. Leave all the other settings as '
                       'they are. You are done when both are changed.')

    def put(self, values):
        if not ALONE: sys.exit('This task changes the settings of Windows, so it needs a machine of its own (OFFHANDY_BENCH_ALONE=1)')
        subprocess.run(['taskkill', '/F', '/IM', 'SystemSettings.exe'], capture_output=True)  # it would show the old values again
        for name, (key, value) in self.SWITCHES.items(): winreg.SetValueEx(winreg.CreateKey(winreg.HKEY_CURRENT_USER, key), value, 0, winreg.REG_DWORD, values[name])
        for name, (_, tell) in self.SYSTEM.items(): user32.SystemParametersInfoW(tell, 0, ctypes.c_void_p(values[name]), 3)  # 3: keep it, and let all programs know

    def now(self):
        values = {name: winreg.QueryValueEx(winreg.OpenKey(winreg.HKEY_CURRENT_USER, key), value)[0] for name, (key, value) in self.SWITCHES.items()}
        for name, (ask, _) in self.SYSTEM.items():
            number = ctypes.c_int()
            user32.SystemParametersInfoW(ask, 0, ctypes.byref(number), 0)
            values[name] = number.value
        return values

    def reset(self): self.put(self.before)
    def open(self): pass
    def check(self): return compare(self.before, self.want, self.now())


class Shrink(Picture):
    """The same with a website: an upload, a preview, a format, and a download. The site works in the browser and sends the picture nowhere."""
    kind, name = 'web', 'web-picture'

    def make(self, r):
        super().make(r)
        self.prompt = (f'Please make my picture {self.file} smaller with the website squoosh.app: {self.width} pixels wide with the same proportions, and as a JPEG. You are done when the smaller picture is '
                       'saved on this computer.')

    def open(self):
        fetch('https://squoosh.app')

    def check(self):
        found = [look(file) for file in arrived('.jpg', '.jpeg')]
        return [(bool(found), 'no JPEG was saved'), (any(self.shows(size) for size in found), f'the size or the content is wrong: {[size[:2] for size in found]}, not {self.width} wide'),
                (self.file.exists() and self.file.read_bytes() == self.picture(), 'the old file has changed')]


class Costs(Task):
    """LibreOffice Calc: a small table, a formula, and the format of another program."""
    kind, name = 'desktop', 'spreadsheet'
    THINGS = ['Rent', 'Paint', 'Tools', 'Travel', 'Food', 'Phone', 'Insurance', 'Printing', 'Flowers', 'Music']

    def make(self, r):
        self.rows = [(thing, r.randint(1000, 90000) / 100) for thing in r.sample(self.THINGS, 4)]
        self.file = FILES / f'{r.choice(MONTHS)} costs.xlsx'
        self.prompt = (f'LibreOffice Calc is open with an empty table. Please enter my costs: the headings Item and Cost in the first row, and below them {", ".join(f"{thing} {cost:.2f}" for thing, cost in self.rows)}. '
                       f'Below the last cost, add them up with a formula. Save the table as the Excel file "{self.file.name}" in the folder {FILES}. You are done when the file is saved.')

    def reset(self):
        """A fresh profile without the welcome of the first start."""
        profile = STATE / 'office' / 'user'
        shutil.rmtree(STATE / 'office', ignore_errors=True); profile.mkdir(parents=True)
        settings = [('Office.Common/Misc', 'FirstRun', 'false'), ('Office.Common/Misc', 'ShowTipOfTheDay', 'false'), ('Setup/Product', 'ooSetupLastVersion', '26.8')]
        (profile / 'registrymodifications.xcu').write_text('<?xml version="1.0" encoding="UTF-8"?><oor:items xmlns:oor="http://openoffice.org/2001/registry">' + ''.join(
            f'<item oor:path="/org.openoffice.{path}"><prop oor:name="{name}" oor:op="fuse"><value>{value}</value></prop></item>' for path, name, value in settings) + '</oor:items>', 'utf-8')

    def open(self): open_program('SALFRAME', PROGRAMS / 'LibreOffice' / 'program' / 'soffice.exe', '--calc', '--norestore', f'-env:UserInstallation={(STATE / "office").as_uri()}')

    def check(self):
        try: now = cells(self.file)
        except (OSError, KeyError, zipfile.BadZipFile): now = {}  # nothing is there, or another format under this name
        want = {'A1': 'Item', 'B1': 'Cost', **{f'{column}{n}': value for n, row in enumerate(self.rows, 2) for column, value in zip('AB', row)}}
        wrong = [f'{place} is {now.get(place, ("empty",))[0]!r}' for place, value in want.items() if now.get(place, ('',))[0] != value]
        value, formula = now.get('B6', (0, ''))
        return [(bool(now), f'there is no Excel file {self.file.name}'), (not wrong, '; '.join(wrong[:3])), (bool(formula), 'B6 has no formula'),
                (isinstance(value, float) and abs(value - sum(cost for _, cost in self.rows)) < 0.005, f'B6 shows {value}')]


class Replace(Task):
    """Notepad++: a name in many lines of a long text, most of them out of sight."""
    kind, name = 'desktop', 'replace-text'

    def make(self, r):
        self.old, self.new, *others = r.sample(FIRMS, 6)
        self.file = FILES / 'suppliers.txt'
        self.lines = [f'{r.randint(1000, 9999)}; {r.choice([self.old, *others])}; {r.choice(list(CITIES))}; {r.choice(MONTHS)}' for _ in range(400)]
        self.prompt = (f'The file {self.file.name} is open in Notepad++. The company {self.old} is now called {self.new}. Please change its name everywhere in the file and save it. Leave all the rest as it is. '
                       'You are done when the file is saved.')

    def reset(self): self.file.write_text('\n'.join(self.lines) + '\n', 'utf-8')
    def open(self): open_program('Notepad++', PROGRAMS / 'Notepad++' / 'notepad++.exe', '-multiInst', '-nosession', self.file)

    def check(self):
        now, want = lines_of(self.file), [line.replace(self.old, self.new) for line in self.lines]
        left, other = sum(self.old in line for line in now), sum(a != b and self.old not in a for a, b in zip(now, want))
        return [(not left, f'{left} lines still have the old name'), (len(now) == len(want) and not other, f'{other} other lines differ, and there are {len(now)} lines, not {len(want)}')]


class Archive(Task):
    """7-Zip: some files out of a folder in an archive, to a certain place."""
    kind, name = 'desktop', 'archive'

    def make(self, r):
        self.archive, self.target = FILES / 'office.zip', FILES / 'For the bank'
        year, numbers = r.randint(2022, 2026), r.sample(range(100, 999), 12)
        self.inside = {f'{folder}/{kind} {n}.pdf': f'{folder} {kind} {n}'.encode() for folder, part in ((year, numbers[:6]), (year - 1, numbers[6:])) for kind, n in zip(['statement', 'letter'] * 3, part)}
        self.wanted = {name.split('/')[1]: data for name, data in self.inside.items() if name.startswith(f'{year}/statement')}
        self.prompt = (f'The archive {self.archive.name} is open in 7-Zip. Please take the three files whose names begin with "statement" out of its folder {year} and put them into the folder {self.target}. '
                       'Nothing else may be in there, and the archive stays as it is. You are done when the three files are in the folder.')

    def reset(self):
        self.target.mkdir()
        with zipfile.ZipFile(self.archive, 'w', zipfile.ZIP_DEFLATED) as archive:
            for name, data in self.inside.items(): archive.writestr(name, data)

    def open(self): open_program('7-Zip::FM', PROGRAMS / '7-Zip' / 'Files' / '7-Zip' / '7zFM.exe', self.archive)

    def check(self):
        now = {name.replace('\\', '/').rsplit('/', 1)[-1]: data for name, data in files_in(self.target).items()}  # with the folder of the year or without it
        try:
            with zipfile.ZipFile(self.archive) as archive: inside = {name: archive.read(name) for name in archive.namelist()}
        except (OSError, zipfile.BadZipFile): inside = {}
        return [*((now.get(name) == data, f'"{name}" is not in the folder') for name, data in self.wanted.items()), (not (other := sorted(now.keys() - self.wanted)), f'there are other files: {other[:5]}'),
                (inside == self.inside, 'the archive has changed')]


# ---- What the commands need

def write(file, data): file.write_text(json.dumps(data), 'utf-8')
def read(file): return json.loads(until(lambda: file.read_text('utf-8'), f'{file} cannot be read', 5))  # the site may be writing it


def files_in(folder):
    """{place in the folder: content} of all files in it, without two kinds that File Explorer writes by itself and hides. A desktop.ini comes up when
    somebody moves files out of a list of search results, for example, and that is a right way to do it."""
    return {str(file.relative_to(folder)): file.read_bytes() for file in folder.rglob('*') if file.is_file() and file.name.lower() not in ('desktop.ini', 'thumbs.db')}


def fetch(url, *options, seconds=20):
    """With the curl of Windows: Python does not find the certificates in a new Windows, which loads each one only when a program of its own needs it."""
    done = subprocess.run(['curl.exe', '-sSfL', '-m', str(seconds), '-A', 'offhandy-bench/1 (a few requests an hour, to check a benchmark)', *options, url], capture_output=True)
    if done.returncode: sys.exit(f'not testable now: {url}: {done.stderr.decode(errors="replace").strip()}')
    return done.stdout


def ask(url, **query):
    """What an official interface of a website says. Not more than one question a second."""
    time.sleep(1)
    return json.loads(fetch(f'{url}?{urllib.parse.urlencode(query)}'))


def arrived(*endings):
    """The files with these endings that somebody has put on this PC since the start. Each tool has a folder of its own for downloads, so on a machine of its own the
    whole folder of the user is searched. On other PCs that takes too long: there it is only Downloads, and more folders can be named in %OFFHANDY_BENCH_DOWNLOADS%.
    A copy without an ending does not count: the browser deletes it when it closes."""
    user, since = pathlib.Path.home(), RUN.stat().st_mtime
    folders = [HOME, user if ALONE else user / 'Downloads', *filter(None, os.environ.get('OFFHANDY_BENCH_DOWNLOADS', '').split(os.pathsep))]
    files = {pathlib.Path(where, name) for folder in folders for where, _, names in os.walk(folder) for name in names if name.lower().endswith(endings)}
    return [file for file in files if file.exists() and file.stat().st_mtime >= since]


def cells(file):
    """{'B6': (value, formula)} of the first table in an Excel file."""
    space = {'x': 'http://schemas.openxmlformats.org/spreadsheetml/2006/main'}
    with zipfile.ZipFile(file) as parts:
        texts = [''.join(part.itertext()) for part in ElementTree.fromstring(parts.read('xl/sharedStrings.xml'))] if 'xl/sharedStrings.xml' in parts.namelist() else []
        table = ElementTree.fromstring(parts.read('xl/worksheets/sheet1.xml'))
    found = {}
    for cell in table.iterfind('.//x:c', space):
        value = cell.findtext('x:v', None, space)
        if value is not None: found[cell.get('r')] = (texts[int(value)] if cell.get('t') == 's' else float(value) if cell.get('t', 'n') == 'n' else value, cell.findtext('x:f', '', space))
    return found


def lines_of(file): return [line.strip() for line in file.read_text('utf-8-sig', 'replace').splitlines() if line.strip()] if file.exists() else []


def look(file):
    """The width, the height, and the colors in the middle of the four columns and three rows of a picture."""
    code = ("Add-Type -AssemblyName System.Drawing; $p = New-Object Drawing.Bitmap $env:PICTURE; $p.Width; $p.Height; foreach ($y in 1, 3, 5) { foreach ($x in 1, 3, 5, 7) { "
            "$c = $p.GetPixel([int]($p.Width * $x / 8), [int]($p.Height * $y / 6)); \"$($c.R) $($c.G) $($c.B)\" } }")
    lines = subprocess.run(['powershell', '-NoProfile', '-Command', code], capture_output=True, text=True, timeout=30, env={**os.environ, 'PICTURE': str(file)}).stdout.split('\n')
    lines = [line.strip() for line in lines if line.strip()]
    return (int(lines[0]), int(lines[1]), [tuple(map(int, line.split())) for line in lines[2:]]) if len(lines) == 14 else (0, 0, [])


def until(ready, fault, seconds=20):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        try:
            if found := ready(): return found
        except OSError: pass
        time.sleep(0.05)
    sys.exit(fault)


def class_of(handle):
    name = ctypes.create_unicode_buffer(100)
    return name.value if user32.GetClassNameW(wintypes.HWND(handle), name, 100) else None


def windows():
    """(handle, process, class, title) of every window that one can see."""
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(handle, _):
        title, pid = ctypes.create_unicode_buffer(300), wintypes.DWORD()
        user32.GetWindowTextW(wintypes.HWND(handle), title, 300)
        user32.GetWindowThreadProcessId(wintypes.HWND(handle), ctypes.byref(pid))
        if user32.IsWindowVisible(wintypes.HWND(handle)): found.append((handle, pid.value, class_of(handle), title.value))
        return True
    user32.EnumWindows(each, 0)
    return found


def open_window(kind, *argv):
    """Opens a program of Windows and notes its new window: it can belong to another process than the one that was started."""
    before = [handle for handle, *_ in windows()]
    subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    handle = until(lambda: next((handle for handle, _, its, title in windows() if its == kind and title and handle not in before), None), f'no window of {argv[0]} came up', 90)  # the first start of LibreOffice is slow
    opened.append((handle, kind))
    return handle


def open_program(kind, *argv):
    """The same for a program that the reset ends without its question whether to save."""
    handle = open_window(kind, *argv)
    pid = next(pid for other, pid, *_ in windows() if other == handle)
    started.append((pid, born(pid)))


def install():
    """Unpacks each program into a folder of its own. Nothing is registered in Windows, so it needs no admin rights."""
    PROGRAMS.mkdir(parents=True, exist_ok=True)
    for name, (url, digest) in DOWNLOADS.items():
        file, folder = PROGRAMS / name, PROGRAMS / pathlib.Path(name).stem
        if folder.exists(): continue
        fetch(url, '-o', file, seconds=900)
        with file.open('rb') as data:
            if hashlib.file_digest(data, 'sha256').hexdigest() != digest: sys.exit(f'{url} is not the file that we know')
        if name.endswith('.zip'): shutil.unpack_archive(file, folder)
        else: subprocess.run(f'msiexec /a "{file}" /qn TARGETDIR="{folder}"', check=True)
        file.unlink()
    shutil.copytree(PROGRAMS / 'LibreOffice' / 'System64', PROGRAMS / 'LibreOffice' / 'program', dirs_exist_ok=True)  # the C++ runtime, which its setup would put into Windows


def notepad_is_empty(): return not any(kind == NOTEPAD for _, _, kind, _ in windows()) and not any(TABS.glob('*'))


def open_notepad(*files):
    """Notepad shows its last texts again when it starts. Those of a user are none of our business, so then there is no task."""
    if not notepad_is_empty(): sys.exit('Notepad is in use: close its window and all of its tabs first')
    open_window(NOTEPAD, 'notepad.exe', *files)


def close_windows(ours):
    """Closes the windows of the last task. Notepad must forget the texts as well, or they come back in the next one."""
    if ALONE: ours = [(handle, kind) for handle, _, kind, _ in windows() if kind in (NOTEPAD, EXPLORER, COPYING)]
    for handle, kind in ours:
        if class_of(handle) != kind: continue
        for dialog, _, name, _ in windows():
            if name == '#32770' and user32.GetWindow(wintypes.HWND(dialog), 4) == handle: user32.PostMessageW(wintypes.HWND(dialog), 0x10, 0, 0)  # its owner is this window: WM_CLOSE
        if kind != NOTEPAD: user32.PostMessageW(wintypes.HWND(handle), 0x10, 0, 0)
        elif not ALONE: subprocess.run([build(), 'close-notes', str(handle)], timeout=30)
    if ALONE:
        subprocess.run(['taskkill', '/F', '/IM', 'Notepad.exe'], capture_output=True)
        until(lambda: shutil.rmtree(TABS, ignore_errors=True) or notepad_is_empty(), 'Notepad did not end')
        until(lambda: [file.unlink(missing_ok=True) for file in (*RECENT.glob('*.lnk'), *PINS)], 'File Explorer still writes what it remembers')


def born(pid):
    """When this process was made. Its number alone is not enough: Windows gives it to a new process after the end of the old one."""
    kernel, times = ctypes.WinDLL('kernel32'), (wintypes.FILETIME * 4)()
    kernel.OpenProcess.restype, kernel.GetProcessTimes.argtypes, kernel.CloseHandle.argtypes = wintypes.HANDLE, [wintypes.HANDLE] + [ctypes.c_void_p] * 4, [wintypes.HANDLE]
    handle = kernel.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
    if not handle: return None
    kernel.GetProcessTimes(handle, *map(ctypes.byref, times)); kernel.CloseHandle(handle)
    return times[0].dwHighDateTime << 32 | times[0].dwLowDateTime


def start(*argv):
    """Starts a program that goes on when this call has ended. Without its own streams, or our caller would wait for it."""
    child = subprocess.Popen([str(a) for a in argv], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, creationflags=subprocess.CREATE_NO_WINDOW)
    started.append((child.pid, born(child.pid)))
    return child


def build():
    """Offhandy Bench, made from app/*.cs with the compiler that is part of Windows. The program gets the time of its source, so with another time it is made again."""
    sources = [file for folder in FOLDERS for file in (folder / 'app').glob('*.cs')]
    newest = max(file.stat().st_mtime_ns for file in sources)
    if not APP.exists() or APP.stat().st_mtime_ns != newest:
        parts = [f'/reference:{FRAMEWORK / "WPF" / name}.dll' for name in ('PresentationCore', 'PresentationFramework', 'WindowsBase', 'UIAutomationClient', 'UIAutomationTypes')]
        made = subprocess.run([FRAMEWORK / 'csc.exe', '/nologo', '/warnaserror', '/target:winexe', f'/out:{APP}', f'/win32manifest:{HERE / "app" / "app.manifest"}', '/reference:System.Xaml.dll', *parts, *sources],
                              capture_output=True, text=True, errors='replace', creationflags=subprocess.CREATE_NO_WINDOW)
        if made.returncode: sys.exit(made.stdout)
        os.utime(APP, ns=(newest, newest))
    return APP


def cleanup():
    run = read(RUN) if RUN.exists() else {'started': [], 'opened': []}
    for pid, time_made in run['started']:
        try:
            if born(pid) == time_made: os.kill(pid, signal.SIGTERM)
        except OSError: pass  # it has just ended by itself
    close_windows(run['opened'])
    for file in (RUN, STORE): file.unlink(missing_ok=True)


def writable(remove, path, _):
    """File Explorer marks a folder as read-only when it writes its own file into it, and then Windows does not delete the folder."""
    os.chmod(path, stat.S_IWRITE); remove(path)


def begin(name, seed):
    """Ends the last task and writes what this one begins with."""
    if 'bench' not in HOME.name: sys.exit(f'a reset deletes files in {HOME}, so its name has to contain "bench"')
    cleanup()
    until(lambda: not FILES.exists() or shutil.rmtree(FILES, onexc=writable) or not FILES.exists(), f'{FILES} is still in use')
    STATE.mkdir(parents=True, exist_ok=True); FILES.mkdir(parents=True)
    task = TASKS[name](seed)
    task.reset()
    return task


def prepare(name, seed):
    task = begin(name, seed)
    try: task.open()
    finally: write(RUN, {'name': name, 'seed': seed, 'started': started, 'opened': opened})
    return {'prompt': task.prompt, 'id': f'{name}-{seed}'}


def check(name, answer=''):
    run = read(RUN) if RUN.exists() else {}
    if run.get('name') != name: sys.exit(f'{name} was not prepared')
    task = TASKS[name](run['seed'])
    task.answer = answer
    parts = task.check()
    return {'ok': all(ok for ok, _ in parts), 'why': '; '.join(why for ok, why in parts if not ok)[:500] or 'all as asked', 'parts': f'{sum(ok for ok, _ in parts)}/{len(parts)}'}


def add_tasks(folder):
    """The tasks in another folder. Their file imports this one as "tasks"."""
    sys.modules['tasks'] = sys.modules[__name__]
    FOLDERS.append(folder.resolve())
    spec = importlib.util.spec_from_file_location('more_tasks', folder / 'tasks.py')
    spec.loader.exec_module(importlib.util.module_from_spec(spec))


def main():
    options = argparse.ArgumentParser(usage=__doc__)
    options.add_argument('command', choices=['list', 'install', 'prepare', 'check', 'cleanup'])
    options.add_argument('name', nargs='?')
    options.add_argument('--seed', type=int, default=1)
    options.add_argument('--answer', default='')
    options.add_argument('--tasks', type=pathlib.Path, action='append', default=[])
    options = options.parse_args()
    for folder in options.tasks: add_tasks(folder)
    if options.command in ('prepare', 'check') and options.name not in TASKS: sys.exit(f'no task {options.name}')
    if options.command == 'list': answer = [{'name': name, 'kind': task.kind, 'held_out': task.held_out} for name, task in TASKS.items()]
    elif options.command == 'install': answer = install() or {'ok': True}
    elif options.command == 'prepare': answer = prepare(options.name, options.seed)
    elif options.command == 'check': answer = check(options.name, options.answer)
    else: answer = cleanup() or {'ok': True}
    print(json.dumps(answer))


if __name__ == '__main__': main()
