"""Montages that use a notify class, with each use's time, frames and properties.

Usage: python tools/analysis/notify_uses.py <notify class> [folder ...] [--exact] [--width N] [--summary]
  <notify class>  a class name or a part of one, case ignored (AnimNotify_SpawnActor, SpawnActor, HitBox);
                  --exact: the whole name (with or without _C)
  folder ...      folders under Panda_Main/Characters (HarleyQuinn, Superman) or any path part
                  (Blueprints/Items); none: every montage of extract/json
  --width N       cut a property value at N characters (default 160; 0: no cut)
  --summary       per class: uses, montages, and each property with its distinct values (no per-use lines)

Read from extract/json (the montage assets as CUE4Parse dumped them). Per use:
  <montage> <time s> f<frame at 30 fps> [+<duration s> f<frames>] [offset <TriggerTimeOffset>] [<tick type>]
  [track <n>] <class>: <property>=<value>; ...
time = LinkValue, the notify's place on the montage's time line (the sections' own start times are the
montage's); a state's duration is Duration. BranchingPoint is said, Queued (the default) is not. The properties are
the notify object's own (what the asset sets; a class default is not in the asset, so not here).
"""
import collections, glob, json, os, sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..'))
CONTENT = os.path.join(ROOT, 'extract', 'json', 'MultiVersus', 'Content')
CHARS = os.path.join(CONTENT, 'Panda_Main', 'Characters')


def short(v, width):
    def s(x):
        if isinstance(x, dict):
            if 'ObjectName' in x and len(x) <= 2:
                n = str(x['ObjectName']); return n.split("'")[1].split(':')[-1] if "'" in n else n
            if 'AssetPathName' in x: return str(x['AssetPathName']).rsplit('.', 1)[-1] or 'None'
            if set(x) == {'X', 'Y', 'Z'}: return f"({x['X']},{x['Y']},{x['Z']})"
            if 'SourceString' in x: return json.dumps(x['SourceString'], ensure_ascii=False)
            return '{' + ', '.join(f'{k.split("_")[0] if k[-33:-32] == "_" else k}: {s(y)}' for k, y in x.items()) + '}'
        if isinstance(x, list): return '[' + ', '.join(s(y) for y in x) + ']'
        return json.dumps(x, ensure_ascii=False) if isinstance(x, str) else str(x)
    t = s(v)
    return t if not width or len(t) <= width else t[:width] + '...'


def main():
    args = sys.argv[1:]
    exact = '--exact' in args; summary = '--summary' in args
    width = 160
    if '--width' in args: width = int(args[args.index('--width') + 1]); del args[args.index('--width'):args.index('--width') + 2]
    args = [a for a in args if not a.startswith('--')]
    if not args: sys.exit(__doc__)
    want = args[0].lower(); folders = args[1:]
    if exact and not want.endswith('_c'): want += '_c'
    files = []
    if not folders: files = glob.glob(os.path.join(CONTENT, '**', '*.json'), recursive=True)
    for f in folders:
        d = os.path.join(CHARS, f)
        if os.path.isdir(d): files += glob.glob(os.path.join(d, '**', '*.json'), recursive=True)
        else:
            part = f.replace('\\', '/').lower()
            hit = [x for x in glob.glob(os.path.join(CONTENT, '**', '*.json'), recursive=True) if part in x.replace('\\', '/').lower()]
            if not hit: sys.exit(f'{f}: no folder {d} and no path under extract/json/MultiVersus/Content with it')
            files += hit
    uses = 0; mont = set(); per = collections.defaultdict(lambda: [0, set(), collections.defaultdict(collections.Counter)])
    for f in sorted(set(files)):
        try:
            with open(f, encoding='utf-8-sig') as h: text = h.read()
        except OSError: continue
        if '"AnimMontage"' not in text or want.rstrip('_c') not in text.lower(): continue
        d = json.loads(text)
        by_name = {e.get('Name'): e for e in d if isinstance(e, dict)}
        for e in d:
            if not isinstance(e, dict) or e.get('Type') != 'AnimMontage': continue
            rows = []
            for n in (e.get('Properties') or {}).get('Notifies', []):
                ref = n.get('NotifyStateClass') or n.get('Notify')
                if not isinstance(ref, dict): continue
                obj = str(ref.get('ObjectName', ''))
                cls = obj.split("'")[0]; name = obj.split("'")[1].split(':')[-1] if "'" in obj else ''
                if (cls.lower() != want) if exact else (want not in cls.lower()): continue
                p = (by_name.get(name) or {}).get('Properties') or {}
                t = n.get('LinkValue', 0.0); dur = n.get('Duration', 0.0) if n.get('NotifyStateClass') else 0.0
                bits = [f"{t:.4f} f{t * 30:.1f}"]
                if n.get('NotifyStateClass'): bits.append(f"+{dur:.4f} f{dur * 30:.1f}")
                if n.get('TriggerTimeOffset'): bits.append(f"offset {n['TriggerTimeOffset']:.4f}")
                if 'BranchingPoint' in str(n.get('MontageTickType', '')): bits.append('BranchingPoint')
                bits.append(f"track {n.get('TrackIndex', 0)}")
                rows.append((t, f"{e.get('Name')} {' '.join(bits)} {cls}: " + ('; '.join(f'{k}={short(v, width)}' for k, v in p.items()) or '(no property set)')))
                per[cls][0] += 1; per[cls][1].add(e.get('Name'))
                for k, v in p.items(): per[cls][2][k][short(v, 60)] += 1
            if rows:
                uses += len(rows); mont.add(f)
                if not summary:
                    for _, line in sorted(rows): print(line)
    if summary:
        for cls, (n, ms, props) in sorted(per.items()):
            print(f'{cls}: {n} uses in {len(ms)} montages')
            for k, vals in sorted(props.items()):
                top = ', '.join(f'{v} x{c}' for v, c in vals.most_common(6))
                print(f'  {k} (set in {sum(vals.values())}): {top}' + (f' +{len(vals) - 6} more values' if len(vals) > 6 else ''))
    print(f'{uses} uses in {len(mont)} montages' + (f' of {", ".join(folders)}' if folders else '') + f'; classes: {", ".join(sorted(per)) or "none"}', file=sys.stderr)


if __name__ == '__main__':
    main()
