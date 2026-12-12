"""Re-render stale files of extract/pseudo from extract/json-bytecode with the current kismet_pseudo.

Usage: python rerender.py [--write]
  (no flag)  report every pseudo file whose text differs from a fresh, untruncated render
  --write    rewrite those files

Older files were rendered by earlier versions of kismet_pseudo (object constants and class literals printed as
None, struct members as ?) or cut at 400 statements per function and 400 characters per statement. A file
keeps its line endings and its hand-written header (the `#` lines before the first `## Function`). Files with other hand-written lines, without a json-bytecode package,
or with several same-named packages that cannot be told apart by their function list are reported and left alone.
`*.tree.txt` (bt_tree.js), closure.txt and the specs folders are not touched.
"""
import collections, contextlib, io, os, sys
from kismet_pseudo import dump

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '..', '..'))
BYTECODE = os.path.join(ROOT, 'extract', 'json-bytecode')
PSEUDO = os.path.join(ROOT, 'extract', 'pseudo')


def render(path):
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf): dump(path, [], limit=10**9, width=10**9)
    return buf.getvalue()


def split_header(text):
    """(hand-written header, body from the first function on)"""
    lines = text.split('\n'); i = 0
    while i < len(lines) and not lines[i].startswith('## '): i += 1
    head = lines[:i]
    while head and not head[-1].strip(): head.pop()
    return [l for l in head if l.strip()], lines[i:]


def fn_names(lines): return [l for l in lines if l.startswith('## ')]


def main():
    write = '--write' in sys.argv[1:]
    pk = collections.defaultdict(list)
    for d, _, fs in os.walk(BYTECODE):
        for f in fs:
            if f.endswith('.json'): pk[f[:-5]].append(os.path.join(d, f))
    counts = collections.Counter(); skipped = []
    for d, _, fs in os.walk(PSEUDO):
        for f in sorted(fs):
            if not f.endswith('.txt') or f.endswith('.tree.txt') or f == 'closure.txt': continue
            file = os.path.join(d, f); rel = os.path.relpath(file, PSEUDO).replace('\\', '/')
            with open(file, encoding='utf-8', newline='') as h: old = h.read()
            i = old.find('\n'); crlf = i > 0 and old[i - 1] == '\r'  # the file keeps its line endings
            old = old.replace('\r', '')  # line endings alone do not make a file stale
            head, body = split_header(old)
            if not fn_names(body): counts['not a render'] += 1; continue
            cands = pk.get(f[:-4], [])
            if not cands: counts['skipped'] += 1; skipped.append((rel, 'no json-bytecode package')); continue
            news = [render(p) for p in cands]
            if len(news) > 1:
                # same-named packages: the one whose function list starts like the old file's
                names = fn_names(body)
                news = [n for n in news if fn_names(n.split('\n'))[:len(names)] == names]
                if len(set(news)) != 1: counts['skipped'] += 1; skipped.append((rel, f'{len(cands)} packages named alike')); continue
            new = news[0]
            if any(l.startswith('#') and not l.startswith('## ') for l in body):
                counts['skipped'] += 1; skipped.append((rel, 'hand-written lines after the header')); continue
            out = (('\n'.join(head) + '\n' if head else '') + new).replace('\r', '')
            if out == old: counts['current'] += 1; continue
            counts['stale'] += 1
            print('stale', rel)
            if write:
                with open(file, 'w', encoding='utf-8', newline='\r\n' if crlf else '\n') as h: h.write(out)
    for rel, why in skipped: print('skipped', rel, '(' + why + ')')
    print(', '.join(f'{k} {v}' for k, v in sorted(counts.items())), '(rewritten)' if write else '')


if __name__ == '__main__':
    main()
