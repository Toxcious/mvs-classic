"""Render one Blueprint package that has bytecode but no pseudo file yet.

  python tools/analysis/render_missing.py <package.json under extract/json-bytecode> <area>

Writes extract/pseudo/<area>/<Package>.txt in the checkout this script is in. The package is read from the
path given, so a worktree can pass the main checkout's raw data. Never overwrites: a name that already has a
pseudo file anywhere under extract/pseudo is refused. Does not touch INDEX.md, closure.txt or xref.json.
"""
import contextlib, io, json, os, sys
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from kismet_pseudo import dump

PSEUDO = os.path.normpath(os.path.join(HERE, '..', '..', 'extract', 'pseudo'))


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    src, area = sys.argv[1], sys.argv[2]
    name = os.path.basename(src)[:-5]
    for d, _, fs in os.walk(PSEUDO):
        if name + '.txt' in fs:
            sys.exit('already rendered: ' + os.path.join(d, name + '.txt'))
    with open(src, encoding='utf-8-sig') as f:
        data = json.load(f)
    if not any(isinstance(e, dict) and e.get('Type') == 'Function' and e.get('ScriptBytecode') for e in data):
        sys.exit('no bytecode in ' + src + ' (data only: read its class defaults from the JSON)')
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        dump(src, [], limit=10**9, width=10**9)
    out = os.path.join(PSEUDO, area)
    os.makedirs(out, exist_ok=True)
    with open(os.path.join(out, name + '.txt'), 'w', encoding='utf-8', newline='\n') as f:
        f.write(buf.getvalue())
    print(os.path.join('extract', 'pseudo', area, name + '.txt'))


if __name__ == '__main__':
    main()
