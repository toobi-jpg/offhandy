"""The four tasks that nobody who works on Offhandy had seen before the round of 29 December 2026: run.py --more benchmarks/heldout"""
import copy, datetime, subprocess, zipfile, zlib
from xml.etree import ElementTree
from tasks import ALONE, CITIES, FILES, FIRMS, FIRST, LAST, MONTHS, PROGRAMS, SITE, STORE, TASKS, Task, day, files_in, open_program, person, read

Costs = TASKS['spreadsheet']


class Market(Task):
    """An online supermarket: a basket that is half full, one more article, one less, and a time for the delivery."""
    name, page, held_out = 'web-h1', 'market', True
    GOODS = {'Drinks': ['Apple juice', 'Oat drink', 'Ground coffee', 'Black tea'], 'Fridge': ['Butter', 'Cream cheese', 'Plain yogurt', 'Cheddar cheese'], 'Pantry': ['Tomato soup', 'Brown rice', 'Wholegrain pasta', 'Olive oil', 'Honey', 'Red lentils'],
             'Bakery': ['Rye bread', 'Butter biscuits', 'Oat flakes'], 'Household': ['Washing powder', 'Dish soap', 'Kitchen rolls']}
    SIZES = {'Apple juice': ('1 l', '2 l'), 'Oat drink': ('500 ml', '1 l'), 'Olive oil': ('500 ml', '1 l'), 'Dish soap': ('500 ml', '1 l'), 'Tomato soup': ('400 ml', '800 ml'), 'Kitchen rolls': ('4 rolls', '8 rolls'), 'Washing powder': ('1 kg', '3 kg')}
    DAYS, TIMES = ['Monday 18 January', 'Tuesday 19 January', 'Wednesday 20 January', 'Thursday 21 January', 'Friday 22 January'], ['08:00 - 10:00', '10:00 - 12:00', '14:00 - 16:00', '16:00 - 18:00', '18:00 - 20:00']

    def make(self, r):
        goods = [dict(name=name, size=size, group=group, price=price * (n + 1) - 30 * n) for group, names in self.GOODS.items() for name in names for price in [r.randrange(129, 599, 10)]
                 for n, size in enumerate(self.SIZES.get(name, ('250 g', '500 g')))]  # in cents
        r.shuffle(goods)
        goods = [dict(id=n, **one) for n, one in enumerate(goods, 1)]
        new, *old = [r.choice([one for one in goods if one['name'] == name]) for name in r.sample(sorted({one['name'] for one in goods}), 5)]
        slots = [dict(day=day, time=time, free=r.random() < 0.7) for day in self.DAYS for time in self.TIMES]
        slot = r.choice(slots[5:])
        slot['free'] = True
        self.store = {'goods': goods, 'slots': slots, 'basket': [{'id': 1, 'items': [dict(goods=one['id'], amount=r.randint(1, 3)) for one in old]}], 'orders': []}
        self.new, self.out, self.amount, self.slot = new, old[r.randrange(4)], r.randint(2, 4), {'day': slot['day'], 'time': slot['time']}
        self.keep = {item['goods']: item['amount'] for item in self.store['basket'][0]['items'] if item['goods'] != self.out['id']}
        begin, end = slot['time'].split(' - ')
        self.prompt = (f'My basket at the online supermarket {SITE}/market/ is nearly ready. Please add {self.amount} packs of "{new["name"]}" in the size {new["size"]}, and take the "{self.out["name"]}" out of it. Leave the other things in the basket '
                       f'as they are. Then order it all for delivery on {slot["day"]} between {begin} and {end}. You are done when the page shows the order number.')

    def check(self):
        orders = read(STORE)['orders']
        order = orders[0] if orders else {'items': [], 'day': None, 'time': None}
        items = {item['goods']: item['amount'] for item in order['items']}
        names = {one['id']: f'{one["name"]} {one["size"]}' for one in self.store['goods']}
        rest = {names[n]: amount for n, amount in items.items() if n not in (self.new['id'], self.out['id'])}
        return [(len(orders) == 1, f'there are {len(orders)} orders, not 1'), (items.get(self.new['id']) == self.amount, f'{names[self.new["id"]]}: {items.get(self.new["id"], 0)} were ordered, not {self.amount}'),
                (bool(orders) and self.out['id'] not in items, f'{names[self.out["id"]]} was not taken out, or nothing was ordered'), (rest == {names[n]: amount for n, amount in self.keep.items()}, f'the other things in the order are {rest}'),
                ({key: order[key] for key in self.slot} == self.slot, f'the delivery is on {order["day"]}, {order["time"]}')]


class Library(Task):
    """The catalogue of a town library: the right edition of the right book, and a loan that gets more time."""
    name, page, held_out = 'web-h2', 'library', True
    FORMATS, BRANCHES = ['Hardback', 'Paperback', 'Large print', 'Audio CD'], ['Central', 'Harbour', 'Northfield', 'Station', 'University', 'Westpark']
    ONE, TWO = 'Silent Golden Hidden Winter Distant Broken Crimson Paper'.split(), 'Garden River Letters Lighthouse Orchard Island Bridge Summer'.split()

    def make(self, r):
        titles, writers = r.sample([f'The {one} {two}' for one in self.ONE for two in self.TWO], 40), [f'{first} {last}' for first, last in zip(r.sample(FIRST, 14), r.sample(LAST, 14))]
        books = [dict(title=title, author=r.choice(writers)) for title in titles]
        wanted, *lent = r.sample(books, 6)
        books.append({'title': wanted['title'], 'author': r.choice([name for name in writers if name != wanted['author']])})  # another book of the same name
        for book in books: book.update(year=r.randint(1988, 2026), pages=r.randint(140, 620), formats=[dict(name=name, copies=r.randint(1, 6), free=r.randint(0, 1)) for name in self.FORMATS if book in (wanted, books[-1]) or r.random() < 0.7] or [dict(name='Paperback', copies=2, free=1)])
        r.shuffle(books)
        books = [dict(id=n, **book) for n, book in enumerate(books, 1)]
        self.book = next(book for book in books if (book['title'], book['author']) == (wanted['title'], wanted['author']))
        self.format, self.branch, at = r.choice(self.FORMATS[1:]), r.choice(self.BRANCHES), r.randrange(5)
        blocked = r.choice([n for n in range(5) if n != at])  # one of the others cannot be renewed
        loans = [dict(id=n + 1, title=book['title'], author=book['author'], due=f'2027-01-{r.randint(4, 28):02}', renewed=0, asked=n == blocked) for n, book in enumerate(lent)]
        self.store = {'books': books, 'branches': [dict(id=n, name=name) for n, name in enumerate(self.BRANCHES, 1)], 'loans': loans, 'reservations': []}
        self.loans = copy.deepcopy(loans)
        self.loan = self.loans[at]
        self.loan.update(due=str(datetime.date.fromisoformat(self.loan['due']) + datetime.timedelta(21)), renewed=1)
        self.prompt = (f'I am already signed in at our town library, {SITE}/library/. Please reserve the book "{self.book["title"]}" by {self.book["author"]} for me, in the edition "{self.format}", and I will pick it up at the branch {self.branch}. '
                       f'Please also renew my loan of "{self.loan["title"]}", but none of the others. You are done when my account shows the reservation and the new date of the loan.')

    def check(self):
        now = read(STORE)
        ours = [one for one in now['reservations'] if not one.get('cancelled')]  # who took the wrong one and cancelled it has done it right
        one = ours[0] if ours else {}
        loan = next(loan for loan in now['loans'] if loan['id'] == self.loan['id'])
        others = lambda loans: [loan for loan in loans if loan['id'] != self.loan['id']]
        return [(len(ours) == 1, f'there are {len(ours)} reservations, not 1'), (one.get('book') == self.book['id'], f'the reserved book is number {one.get("book")}, not {self.book["id"]}'),
                (one.get('format') == self.format, f'the edition is {one.get("format")!r}, not {self.format!r}'), (one.get('branch') == self.branch, f'the branch is {one.get("branch")!r}, not {self.branch!r}'),
                (loan == self.loan, f'the loan of "{loan["title"]}" ends on {loan["due"]}, not on {self.loan["due"]}'), (others(now['loans']) == others(self.loans), 'another loan was renewed')]


class Letter(Costs):
    """LibreOffice Writer: three corrections in a short letter."""
    name, held_out = 'app-h1', True
    EXTRAS = ['If it rains, we meet in the canteen.', 'The car park is closed on that day.', 'Please bring your own cup.', 'The photos of last year hang in the lobby.']

    def make(self, r):
        self.file, month = FILES / 'invitation.odt', r.randrange(4, 8)
        before, old, new = r.randint(2, 9), *r.sample(range(12, 29), 2)
        self.old, self.new = (f'{n} {MONTHS[month]}' for n in (old, new))
        self.gone, *others = r.sample(self.EXTRAS, 3)
        self.bold = f'Please tell {person(r)} by {before} {MONTHS[month]} how many people you bring.'
        middle = [self.gone, *others, self.bold]
        r.shuffle(middle)
        self.lines = [f'Summer party of {r.choice(FIRMS)}', 'Dear colleagues,', f'Our summer party takes place on {self.old} at {r.randint(15, 18)}:{r.choice(["00", "30"])} in {r.choice(list(CITIES))}. There is food and music for everybody.', *middle, 'Kind regards', person(r)]
        self.prompt = (f'The letter {self.file.name} is open in LibreOffice Writer. Please correct three things in it: the party is on {self.new} and not on {self.old}, the sentence "{self.gone}" has to go, and the sentence "{self.bold}" '
                       'has to be bold. Leave all the rest as it is, and save the letter in the same file. You are done when it is saved.')

    def reset(self):
        super().reset()  # the fresh profile
        spaces = ' '.join(f'xmlns:{name}="urn:oasis:names:tc:opendocument:xmlns:{place}:1.0"' for name, place in (('office', 'office'), ('text', 'text'), ('style', 'style'), ('fo', 'xsl-fo-compatible')))
        style = lambda name, size, weight, gap: (f'<style:style style:name="{name}" style:family="paragraph"><style:paragraph-properties fo:margin-bottom="{gap}"/>'
                                                 f'<style:text-properties style:font-name="Liberation Sans" fo:font-size="{size}" fo:font-weight="{weight}" fo:language="en" fo:country="GB"/></style:style>')
        font = '<office:font-face-decls><style:font-face style:name="Liberation Sans" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" svg:font-family="\'Liberation Sans\'"/></office:font-face-decls>'
        body = ''.join(f'<text:p text:style-name="{"Head" if n == 0 else "Line"}">{line}</text:p>' for n, line in enumerate(self.lines))
        with zipfile.ZipFile(self.file, 'w', zipfile.ZIP_DEFLATED) as parts:
            parts.writestr('mimetype', 'application/vnd.oasis.opendocument.text', zipfile.ZIP_STORED)
            parts.writestr('content.xml', f'<?xml version="1.0" encoding="UTF-8"?><office:document-content {spaces} office:version="1.3">{font}<office:body><office:text>{body}</office:text></office:body></office:document-content>')
            parts.writestr('styles.xml', f'<?xml version="1.0" encoding="UTF-8"?><office:document-styles {spaces} office:version="1.3">{font}<office:styles>{style("Head", "18pt", "bold", "0.5cm")}{style("Line", "12pt", "normal", "0.3cm")}</office:styles></office:document-styles>')
            parts.writestr('META-INF/manifest.xml', '<?xml version="1.0" encoding="UTF-8"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3">' + ''.join(
                f'<manifest:file-entry manifest:full-path="{path}" manifest:media-type="{kind}"/>' for path, kind in (('/', 'application/vnd.oasis.opendocument.text'), ('content.xml', 'text/xml'), ('styles.xml', 'text/xml'))) + '</manifest:manifest>')

    def open(self): open_program('SALFRAME', PROGRAMS / 'LibreOffice' / 'program' / 'soffice.exe', '--norestore', f'-env:UserInstallation={(STORE.parent / "office").as_uri()}', self.file)

    def check(self):
        try: now = paragraphs(self.file)
        except (OSError, KeyError, zipfile.BadZipFile, ElementTree.ParseError): now = []
        text = [line for line, _ in now]
        want = [line.replace(self.old, self.new) for line in self.lines if line != self.gone]
        party, start = want[2], want[0]
        rest = lambda lines: [line for line in lines if line not in (party, self.lines[2], self.gone)]
        weight = {line: bold for line, bold in now}
        return [(party in text, f'the party is not on {self.new}: {[line for line in text if "takes place" in line]}'), (bool(now) and not any(self.gone in line for line in text), f'"{self.gone}" is still there, or the letter cannot be read'),
                (weight.get(self.bold) == 'all', f'"{self.bold}" is not bold, or not all of it'), (rest(text) == rest(want), f'other lines have changed: {[line for line in text if line not in self.lines and line != party][:3]}'),
                (all(bold == ('all' if line == start else 'none') for line, bold in now if line != self.bold), 'the weight of other lines has changed')]


class Pack(Task):
    """7-Zip: some files of a folder in a new archive with a password."""
    kind, name, held_out = 'desktop', 'app-h2', True

    def make(self, r):
        self.folder, firms, year = FILES / 'Customers', r.sample(FIRMS, 4), r.randint(2024, 2026)
        self.files = {f'{firm} {kind}.{end}': f'{firm} {kind} {r.random()}\n'.encode() * 20 for firm in firms for kind, end in ((f'contract {r.randint(100, 999)}', 'pdf'), (f'invoice {r.randint(100, 999)}', 'pdf'), ('notes', 'txt'))}
        firm = r.choice(firms)
        self.wanted = {name: data for name, data in self.files.items() if name.startswith(firm)}
        self.archive, self.password = self.folder / f'{firm} {year}.zip', f'{r.choice(["Maple", "River", "Copper", "Velvet"])}{r.randint(1000, 9999)}'
        self.prompt = (f'The folder {self.folder} is open in 7-Zip. Please pack the three files of the company {firm} into one zip file with the password {self.password}. The zip file has to be in the same folder, with the name "{self.archive.name}". '
                       'All the files that are there now stay as they are. You are done when the zip file is in the folder.')

    def reset(self):
        if ALONE: subprocess.run(['reg', 'delete', r'HKCU\Software\7-Zip\Compression', '/f'], capture_output=True)  # 7-Zip remembers the format and the names of the last run
        self.folder.mkdir()
        for name, data in self.files.items(): (self.folder / name).write_bytes(data)

    def open(self): open_program('7-Zip::FM', PROGRAMS / '7-Zip' / 'Files' / '7-Zip' / '7zFM.exe', self.folder)

    def unpack(self, archive, entry):
        """The content of a packed file, or None when the password does not open it."""
        try: return archive.read(entry, self.password.encode())
        except NotImplementedError:  # AES, which Python does not know
            return subprocess.run([PROGRAMS / '7-Zip' / 'Files' / '7-Zip' / '7z.exe', 'x', '-so', f'-p{self.password}', self.archive, entry.filename], capture_output=True, stdin=subprocess.DEVNULL).stdout
        except (RuntimeError, zipfile.BadZipFile, zlib.error): return None

    def check(self):
        try:
            with zipfile.ZipFile(self.archive) as archive:
                entries = [entry for entry in archive.infolist() if not entry.is_dir()]
                inside, locked = {entry.filename.rsplit('/', 1)[-1]: self.unpack(archive, entry) for entry in entries}, all(entry.flag_bits & 1 for entry in entries)
        except (OSError, zipfile.BadZipFile): inside, locked = {}, False
        now = files_in(FILES)
        now.pop(str(self.archive.relative_to(FILES)), None)
        old = {str((self.folder / name).relative_to(FILES)): data for name, data in self.files.items()}
        return [(bool(inside), f'there is no zip file {self.archive.name} with something in it'), (locked, 'it has no password'), (all(inside.get(name) == data for name, data in self.wanted.items()), f'with the password it does not give the three files, it holds {sorted(inside)[:5]}'),
                (bool(inside) and not inside.keys() - self.wanted, f'other files are in it: {sorted(inside.keys() - self.wanted)[:5]}'), (now == old, f'the folder is not as it was: {sorted(name for name in now.keys() | old.keys() if now.get(name) != old.get(name))[:5]}')]


def paragraphs(file):
    """[(text, "all", "none" or "some" of it is bold)] of the paragraphs in a Writer document that hold text. Bold can come from the paragraph, from its style, or from any part of the text."""
    space = {name: f'urn:oasis:names:tc:opendocument:xmlns:{place}:1.0' for name, place in (('office', 'office'), ('text', 'text'), ('style', 'style'), ('fo', 'xsl-fo-compatible'))}
    tag = lambda short: '{%s}%s' % (space[short.split(':')[0]], short.split(':')[1])
    with zipfile.ZipFile(file) as parts: trees = [ElementTree.fromstring(parts.read(name)) for name in ('styles.xml', 'content.xml')]
    styles = {(one.get(tag('style:family')), one.get(tag('style:name'))): one for tree in trees for one in tree.iter(tag('style:style'))}  # those of the content win

    def weight(family, name, inherited):
        while (one := styles.get((family, name))) is not None:
            own = one.find('style:text-properties', space)
            if own is not None and (value := own.get(tag('fo:font-weight'))): return value == 'bold' or value.isdecimal() and int(value) >= 600
            name = one.get(tag('style:parent-style-name'))
        return inherited

    def pieces(element, bold):
        yield element.text or '', bold
        for inner in element:
            if inner.tag == tag('text:s'): yield ' ' * int(inner.get(tag('text:c'), 1)), bold
            elif inner.tag in (tag('text:tab'), tag('text:line-break')): yield ' ', bold
            elif inner.tag != tag('office:annotation'): yield from pieces(inner, weight('text', inner.get(tag('text:style-name')), bold) if inner.tag == tag('text:span') else bold)
            yield inner.tail or '', bold

    def lines(element):
        for inner in element:
            if inner.tag in (tag('text:p'), tag('text:h')): yield list(pieces(inner, weight('paragraph', inner.get(tag('text:style-name')), False)))
            elif inner.tag != tag('text:tracked-changes'): yield from lines(inner)

    found = []
    for line in lines(trees[1].find('office:body/office:text', space)):
        text, kinds = ' '.join(''.join(part for part, _ in line).split()), {bold for part, bold in line if part.strip()}
        if text: found.append((text, 'some' if len(kinds) > 1 else 'all' if True in kinds else 'none'))
    return found
