"""python tests/links.py
Checks that every link and picture in the Markdown files leads to a file, and to a heading, that is in this repository. It opens no website."""
import pathlib, re, subprocess, sys, urllib.parse

ROOT = pathlib.Path(__file__).resolve().parents[1]
PAGES = [ROOT / name for name in subprocess.run(['git', 'ls-files', '-co', '--exclude-standard', '*.md'], cwd=ROOT, capture_output=True, encoding='utf-8', check=True).stdout.splitlines()]
LINK = re.compile(r'\]\(([^)\s]+)\)|(?:src|href)="([^"]+)"')
OURS = 'https://github.com/toobi-jpg/offhandy/blob/main/'


def text(page): return re.sub(r'(?s)```.*?```', '', page.read_text('utf-8'))


def headings(page):
    """The anchors that GitHub makes. The second heading with the same words gets -1."""
    names = [re.sub(r'[^\w\- ]', '', re.sub(r'\[([^]]*)\]\([^)]*\)', r'\1', words)).strip().lower().replace(' ', '-') for words in re.findall(r'(?m)^#+ (.*)', text(page))]
    return {name + f'-{names[:i].count(name)}' * (name in names[:i]) for i, name in enumerate(names)}


wrong, count = [], 0
for page in filter(pathlib.Path.exists, PAGES):
    for link in (a or b for a, b in LINK.findall(re.sub(r'`[^`\n]*`', '', text(page)))):
        path, _, heading = urllib.parse.unquote(link).partition('#')
        file = ROOT / path.removeprefix(OURS) if path.startswith(OURS) else (page.parent / path).resolve() if path else page
        if re.match(r'\w+:', link) and not link.startswith(OURS) or not file.is_relative_to(ROOT): continue  # a website, or a page of GitHub such as ../../issues
        count += 1
        if not file.exists() or heading and file.suffix == '.md' and heading not in headings(file): wrong.append(f'{page.relative_to(ROOT).as_posix()}: {link}')
print(*wrong, f'{count} links, {len(wrong)} of them lead nowhere', sep='\n')
sys.exit(bool(wrong))
