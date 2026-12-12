"""One Blueprint asset read from its dumps, for what the pseudo render does not show in one place.

Usage: python bp_class.py [-b] [-d] [-c] <AssetName> [AssetName ...]      (the file name without .json; default: all)
  -b  per function: delegate binds (statement, handler function, the delegate's signature), multicast add /
      remove / clear with the delegate's property path, and each latent call's resume statement
      (`@12 latent -> @340`: the statement the latent action continues at in the ubergraph)
  -d  the class's parent and its class defaults (the Default__ export's properties, UberGraphFrame left out)
  -c  the other exports with properties: component templates, timelines, sub objects
Reads extract/json-bytecode (and extract/json for -d / -c when there is no bytecode dump of the asset). An asset
name that several folders have prints each. Values are cut to one line: read the dump for a long one.
"""
import json, os, re, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '..', '..', 'extract'))
CONTENT = os.path.join('MultiVersus', 'Content')
SKIP_TYPES = ('Function', 'BlueprintGeneratedClass', 'SCS_Node', 'SimpleConstructionScript', 'InheritableComponentHandler')


def index():
    idx = {}
    for base in ('json-bytecode', 'json'):
        for d, _, fs in os.walk(os.path.join(ROOT, base, CONTENT)):
            for f in fs:
                if f.endswith('.json'): idx.setdefault((base, f[:-5].lower()), []).append(os.path.join(d, f))
    return idx


def short(v, n=260):
    s = json.dumps(v, ensure_ascii=False)
    s = s.replace('"ObjectName": ', '').replace('MultiVersus/Content/Panda_Main/', '')
    return s if len(s) <= n else s[:n] + '...'


def binds(o, out, lat, st=-1):
    if isinstance(o, list):
        for x in o: binds(x, out, lat, st)
    elif isinstance(o, dict):
        st = o.get('StatementIndex', st)
        t = o.get('Token')
        if t == 'EX_BindDelegate':
            sig = (((o.get('Delegate') or {}).get('Variable') or {}).get('Property') or {}).get('SignatureFunction') or {}
            name = str(sig.get('ObjectName') or '')
            out.append((st, 'bind', o.get('FunctionName'), name.split("'")[-2] if name.count("'") >= 2 else name))
        elif t in ('EX_AddMulticastDelegate', 'EX_RemoveMulticastDelegate', 'EX_ClearMulticastDelegate'):
            s = json.dumps(o.get('MulticastDelegate') or o.get('DelegateToClear') or o)
            out.append((st, t[3:], ' . '.join(re.findall(r'"Name": "([^"]+)"', s)), ''))
        elif t == 'EX_SkipOffsetConst':
            lat.append((st, o.get('Value')))
        for v in o.values(): binds(v, out, lat, st)


def main():
    args = sys.argv[1:]
    flags = {a for a in args if a.startswith('-')}
    names = [a for a in args if not a.startswith('-')]
    if not names or flags - {'-b', '-d', '-c'}: print(__doc__); return 2
    if not flags: flags = {'-b', '-d', '-c'}
    idx = index()
    for n in names:
        code = idx.get(('json-bytecode', n.lower()), [])
        plain = code or idx.get(('json', n.lower()), [])
        if not plain: print(f'## {n}: no dump of that name under extract/json-bytecode or extract/json'); continue
        if '-b' in flags and not code: print(f'## {n}: no bytecode dump (binds and latent links need extract/json-bytecode)')
        for p in plain:
            print('##', os.path.relpath(p, ROOT).replace('\\', '/'))
            with open(p, encoding='utf-8') as h: d = json.load(h)
            d = d if isinstance(d, list) else [d]
            if '-b' in flags and p in code:
                for e in d:
                    if not isinstance(e, dict) or e.get('Type') != 'Function': continue
                    out, lat = [], []
                    binds(e.get('ScriptBytecode'), out, lat)
                    if out or lat: print(' fn', e.get('Name'))
                    for st, k, a, b in out: print(f'   @{st} {k} {a} {b}'.rstrip())
                    for st, v in lat: print(f'   @{st} latent -> @{v}')
            for e in d:
                if not isinstance(e, dict): continue
                nm, ty = str(e.get('Name', '')), str(e.get('Type', ''))
                if nm.startswith('Default__'):
                    if '-d' not in flags: continue
                    print(' CDO', nm)
                    for k, v in (e.get('Properties') or {}).items():
                        if k != 'UberGraphFrame': print(f'   {k} = {short(v)}')
                elif ty.endswith('GeneratedClass'):
                    if '-d' in flags: print(' class', nm, 'parent', short(e.get('Super') or e.get('SuperStruct') or ''))
                elif '-c' in flags and ty not in SKIP_TYPES and e.get('Properties'):
                    print(' obj', ty, nm)
                    for k, v in e['Properties'].items(): print(f'   {k} = {short(v, 200)}')
    return 0


if __name__ == '__main__':
    sys.exit(main())
