"""Tests the checkers of the held-out tasks: python ../test_tasks.py --tasks DIR"""
import struct, tasks as T, zipfile, zlib
from test_tasks import ends, post, site


@ends('web-h1')
def _(t):
    right = [*({'goods': n, 'amount': amount} for n, amount in t.keep.items()), {'goods': t.new['id'], 'amount': t.amount}]
    out = next(item for item in t.store['basket'][0]['items'] if item['goods'] == t.out['id'])
    twin = next(one['id'] for one in t.store['goods'] if one['name'] == t.new['name'] and one['id'] != t.new['id'])
    order = lambda items=right, **other: post('/api/orders', {'items': items, **t.slot, **other})
    yield 'as asked', order
    yield 'as asked, in another order', lambda: order(right[::-1])
    yield 'only the basket, no order', lambda: site('PATCH', '/api/basket/1', {'items': right})
    yield 'nothing was taken out', lambda: order([*right, out])
    yield 'nothing was added', lambda: order(right[:-1])
    yield 'one pack too many', lambda: order([*right[:-1], {**right[-1], 'amount': t.amount + 1}])
    yield 'the other size', lambda: order([*right[:-1], {**right[-1], 'goods': twin}])
    yield 'another thing is missing', lambda: order(right[1:])
    yield 'another amount changed', lambda: order([{**right[0], 'amount': 9}, *right[1:]])
    yield 'another day', lambda: order(day=t.DAYS[0])
    yield 'another time', lambda: order(time=next(time for time in t.TIMES if time != t.slot['time']))
    yield 'ordered twice', lambda: (order(), order())


@ends('web-h2')
def _(t):
    twin = next(book['id'] for book in t.store['books'] if book['title'] == t.book['title'] and book['id'] != t.book['id'])
    other = next(loan for loan in t.store['loans'] if loan['id'] != t.loan['id'])
    reserve = lambda **more: post('/api/reservations', {'book': t.book['id'], 'format': t.format, 'branch': t.branch, **more})
    renew = lambda id=t.loan['id'], due=t.loan['due']: site('PATCH', f'/api/loans/{id}', {'due': due, 'renewed': 1})
    yield 'as asked', lambda: (reserve(), renew())
    yield 'as asked, the other way round', lambda: (renew(), reserve())
    yield 'as asked, after a wrong one that was cancelled', lambda: (reserve(book=twin), site('PATCH', '/api/reservations/1', {'cancelled': True}), reserve(), renew())
    yield 'only the reservation', reserve
    yield 'only the loan', renew
    yield 'the book of the other author', lambda: (reserve(book=twin), renew())
    yield 'another edition', lambda: (reserve(format='Hardback'), renew())
    yield 'another branch', lambda: (reserve(branch=next(name for name in t.BRANCHES if name != t.branch)), renew())
    yield 'reserved twice', lambda: (reserve(), reserve(), renew())
    yield 'cancelled again', lambda: (reserve(), site('PATCH', '/api/reservations/1', {'cancelled': True}), renew())
    yield 'another loan', lambda: (reserve(), renew(other['id']))
    yield 'two loans', lambda: (reserve(), renew(), renew(other['id']))


@ends('app-h1')
def _(t):
    # Writer names the styles of single letters T1, T2..., and those of a paragraph P1, P2...
    MORE = ('<office:automatic-styles><style:style style:name="T1" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style><style:style style:name="T2" style:family="text"><style:text-properties fo:color="#000000"/></style:style>'
            '<style:style style:name="P1" style:family="paragraph" style:parent-style-name="Line"><style:text-properties fo:font-weight="bold"/></style:style>'
            '<style:style style:name="P2" style:family="paragraph" style:parent-style-name="Head"><style:text-properties fo:color="#000000"/></style:style></office:automatic-styles>')

    def save(*changes):
        """The changes are pairs of a text in the document and what stands there now."""
        with zipfile.ZipFile(t.file) as old: parts = {name: old.read(name).decode() for name in old.namelist()}
        text = parts['content.xml']
        for before, after in changes:
            assert before in text, before
            text = text.replace(before, after)
        text = text.replace('<office:body>', MORE + '<office:body>')
        with zipfile.ZipFile(t.file, 'w') as new:
            for name, data in {**parts, 'content.xml': text}.items(): new.writestr(name, data)
    line = lambda text: f'<text:p text:style-name="Line">{text}</text:p>'
    span = lambda text, kind='T1': f'<text:span text:style-name="{kind}">{text}</text:span>'
    date, gone, bold = (t.old, t.new), (line(t.gone), ''), (t.bold, span(t.bold))
    other = next(text for text in t.lines if text in t.EXTRAS and text != t.gone)
    yield 'as asked', lambda: save(date, gone, bold)
    yield 'as asked, with an empty line left', lambda: save(date, (t.gone, ''), bold)
    yield 'as asked, bold as a paragraph', lambda: save(date, gone, (line(t.bold), f'<text:p text:style-name="P1">{t.bold}</text:p>'))
    yield 'as asked, in several pieces', lambda: save((t.old, span(t.new[:4], 'T2') + t.new[4:]), gone, (t.bold, span(t.bold[:9] + span(t.bold[9:20], 'T2')) + span(t.bold[20:])), ('"Head"', '"P2"'))
    yield 'the old date', lambda: save(gone, bold)
    yield 'another date', lambda: save((t.old, '30' + t.new[2:]), gone, bold)
    yield 'the sentence is still there', lambda: save(date, bold)
    yield 'not bold', lambda: save(date, gone)
    yield 'only a part is bold', lambda: save(date, gone, (t.bold, span(t.bold[:20]) + t.bold[20:]))
    yield 'another line is bold too', lambda: save(date, gone, bold, (other, span(other)))
    yield 'another line is gone too', lambda: save(date, gone, bold, (line(other), ''))
    yield 'a letter too many', lambda: save(date, gone, bold, ('Dear colleagues', 'xDear colleagues'))
    yield 'the heading is not bold any more', lambda: save(date, gone, bold, ('"Head"', '"Line"'))
    yield 'an empty file', lambda: t.file.write_bytes(b'')
    yield 'saved under another name', lambda: (t.file.with_name('letter 2.odt').write_bytes(t.file.read_bytes()))


def pack(file, files, password=None):
    """A zip file. Python writes none with a password, so the cipher of the format stands here (APPNOTE.TXT, 6.1)."""
    def lock(data):
        keys = [0x12345678, 0x23456789, 0x34567890]
        crc = lambda old, byte: TABLE[(old ^ byte) & 255] ^ old >> 8

        def turn(byte):
            keys[0] = crc(keys[0], byte); keys[1] = ((keys[1] + (keys[0] & 255)) * 134775813 + 1) & 0xffffffff; keys[2] = crc(keys[2], keys[1] >> 24)
        for byte in password.encode(): turn(byte)
        out = bytearray()
        for byte in data:
            part = keys[2] | 2
            out.append(byte ^ (part * (part ^ 1) >> 8 & 255)); turn(byte)
        return bytes(out)
    body, index = b'', b''
    for name, data in files.items():
        crc, name = zlib.crc32(data), name.encode()
        packed = lock(bytes(11) + bytes([crc >> 24]) + data) if password else data
        head = struct.pack('<HHHHHIIIHH', 20, 1 if password else 0, 0, 0, 0x21, crc, len(packed), len(data), len(name), 0)
        index += b'PK\1\2' + struct.pack('<H', 20) + head + struct.pack('<HHHII', 0, 0, 0, 0, len(body)) + name
        body += b'PK\3\4' + head + name + packed
    file.write_bytes(body + index + b'PK\5\6' + struct.pack('<HHHHIIH', 0, 0, len(files), len(files), len(index), len(body), 0))


TABLE = list(range(256))
for _ in range(8): TABLE = [n >> 1 ^ 0xedb88320 * (n & 1) for n in TABLE]


@ends('app-h2')
def _(t):
    save = lambda files=t.wanted, password=t.password, file=t.archive: pack(file, files, password)
    first, other = next(iter(t.wanted)), next(name for name in t.files if name not in t.wanted)
    yield 'as asked', save
    yield 'as asked, with the folder in it', lambda: save({f'Customers/{name}': data for name, data in t.wanted.items()})
    yield 'without a password', lambda: save(password=None)
    yield 'another password', lambda: save(password=t.password.lower())
    yield 'one file is missing', lambda: save({name: data for name, data in t.wanted.items() if name != first})
    yield 'one file too many', lambda: save({**t.wanted, other: t.files[other]})
    yield 'all files', lambda: save(t.files)
    yield 'another name', lambda: save(file=t.archive.with_name('Customers.zip'))
    yield 'in another folder', lambda: save(file=T.FILES / t.archive.name)
    yield 'another kind of archive', lambda: t.archive.write_bytes(b"7z\xbc\xaf'\x1c" + bytes(100))
    yield 'the packed files were deleted', lambda: (save(), [(t.folder / name).unlink() for name in t.wanted])
    yield 'another file was changed', lambda: (save(), (t.folder / other).write_bytes(b'x'))
    yield 'a second archive', lambda: (save(), save(file=t.folder / 'Customers.zip'))
