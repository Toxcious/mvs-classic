"""Cross-reference over extract/pseudo (the kismet_pseudo renders): who defines, calls, writes or reads a name.

Usage: python xref.py build
       python xref.py defs|calls|writes|reads <Name> [Name ...]   (exact, case-insensitive)
       python xref.py grep <substring>                            (any index, substring)
       python xref.py refs [--kind k,..] [--by-file] <Class_C> [...]   (exact, case-insensitive; a * for a substring: *Bomb*)
       python xref.py refs --build
  The index (extract/pseudo/xref.json) is rebuilt when a pseudo file is newer than it.
  defs:   functions (`## Name`) -> files that define them; a class name (with or without _C) -> its file and
          that file's functions (a name that is both prints both)
  calls:  `Name(` -> [file, function] sites (interface calls, math and native functions included)
  writes: statement left-hand sides `X = ...` and `X.Prop = ...` -> sites (indexed by the full path and its last segment)
  reads:  identifiers on right-hand sides and conditions that are not calls or temporaries -> sites
Hand-written `#` header lines and the AI `.tree.txt` renders are skipped.
  refs:   where a class is named, from extract/json-bytecode (not from the pseudo renders, so a class that no
          rendered file names is found too). The index (extract/xref_refs.json, not tracked) is rebuilt when a dump is
          newer than it (about a minute). One line per file, function and kind:
            cast     cast<Class>(...) of any kind (dynamic, meta, to / from interface)
            spawn    a class literal in a call whose name says it makes one (SPAWN below)
            test     a class literal in a call that compares or looks up by class (TEST below)
            literal  any other class literal in a graph (with the call it is an argument of), soft paths included
            data     a class named in an export's properties: class defaults, component templates, data assets,
                     behaviour tree nodes (with the export and the property)
            parent   the class is the parent of the file's class
          Variable and parameter types are not references and are left out. A class named only by a native
          table, a data table row string or a config file is not in the dumps' object references: 0 here is
          "no Blueprint or asset of the dumped set names it", not "nothing does".
"""
import json, os, re, sys

HERE = os.path.dirname(os.path.abspath(__file__))
PSEUDO = os.path.abspath(os.path.join(HERE, '..', '..', 'extract', 'pseudo'))
INDEX = os.path.join(PSEUDO, 'xref.json')
NAME = r"[A-Za-z_][A-Za-z0-9_]*(?: [A-Za-z0-9_]+)*"
CALL = re.compile(r"(?:^|[\s.(,])(" + NAME + r")\(")
IDENT = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
STMT = re.compile(r"^\s+\d+\s+(.*)$")
KEYWORDS = {'if', 'not', 'goto', 'switch', 'default', 'cast', 'soft', 'struct', 'true', 'false', 'self', 'null',
            'return', 'pop_flow', 'push_flow', 'broadcast', 'EX_TextConst'}
TEMP = ('CallFunc_', 'K2Node_', 'Temp_', 'EX_')


def pseudo_files():
    for d, _, fs in os.walk(PSEUDO):
        for f in fs:
            if f.endswith('.txt') and not f.endswith('.tree.txt') and f != 'closure.txt':
                yield os.path.join(d, f)


def build():
    defs, calls, writes, reads = {}, {}, {}, {}
    for path in pseudo_files():
        rel = os.path.relpath(path, PSEUDO).replace('\\', '/')
        fn = None
        seen = set()
        with open(path, encoding='utf-8', errors='replace') as h:
            for line in h:
                if line.startswith('## '):
                    fn = line[3:].strip(); defs.setdefault(fn, []).append(rel); seen = set(); continue
                m = STMT.match(line)
                if not m or fn is None: continue
                s = m.group(1)
                site = [rel, fn]

                def add(table, key):
                    k = (id(table), key)
                    if k in seen: return
                    seen.add(k); table.setdefault(key, []).append(site)

                called = set()
                for c in CALL.findall(s):
                    if c not in KEYWORDS: add(calls, c); called.add(c)
                lhs, sep, rhs = s.partition(' = ')
                if sep and not lhs.startswith(('if ', 'goto')):
                    lhs = lhs.strip()
                    add(writes, lhs)
                    last = lhs.rsplit('.', 1)[-1]
                    if last != lhs: add(writes, last)
                else: rhs = s
                for ident in IDENT.findall(rhs):
                    if ident in KEYWORDS or ident.startswith(TEMP) or ident in called or ident.isdigit(): continue
                    add(reads, ident)
    with open(INDEX, 'w', encoding='utf-8', newline='\n') as f:
        json.dump({'defs': defs, 'calls': calls, 'writes': writes, 'reads': reads}, f, separators=(',', ':'))
    print(f'xref: {len(defs)} defs, {len(calls)} callees, {len(writes)} written names, {len(reads)} read names')


# ---- refs: the class-reference index over extract/json-bytecode
BYTECODE = os.path.abspath(os.path.join(HERE, '..', '..', 'extract', 'json-bytecode'))
REFS = os.path.join(os.path.dirname(BYTECODE), 'xref_refs.json')
CALLS = ('EX_CallMath', 'EX_FinalFunction', 'EX_VirtualFunction', 'EX_LocalFinalFunction', 'EX_LocalVirtualFunction')
CASTS = ('EX_DynamicCast', 'EX_MetaCast', 'EX_ObjToInterfaceCast', 'EX_InterfaceToObjCast', 'EX_CrossInterfaceCast')
SPAWN = re.compile(r'spawn|construct|create|addcomponent|add component|addbuff|applybuff|givebuff|instantiate', re.I)
TEST = re.compile(r'classischildof|equalequal_classclass|notequal_classclass|isa\b|implementinterface|implementsinterface|ofclass|byclass|withinterface|overlap|getcomponents|filterarray|hasbuff|getbuff|findbuff', re.I)
CLASSREF = re.compile(r"^(\w*Class)'([^']+)'$")
SOFT = re.compile(r"^/Game/[^.]+\.(\w+_C)$")
KINDS = ('cast', 'spawn', 'test', 'literal', 'data', 'parent')


def _obj(v):
    """The class a value names: an object reference {ObjectName: "<...Class>'<Name>'"} or a soft path string."""
    if isinstance(v, dict): v = v.get('ObjectName') or v.get('AssetPathName')
    if not isinstance(v, str): return None
    m = CLASSREF.match(v)
    if m: return m.group(2)
    m = SOFT.match(v)
    return m.group(1) if m else None


def _fn_name(o):
    v = o.get('Function') or o.get('StackNode') or o.get('FunctionName')
    if isinstance(v, dict): v = v.get('ObjectName') or v.get('Name')
    return str(v or '').split(':')[-1].rstrip("'").split("'")[-1]


def build_refs():
    refs = {}
    files = 0

    def add(cls, rel, where, kind, detail):
        rows = refs.setdefault(cls, {})
        k = rel + '\t' + where + '\t' + kind + '\t' + detail
        rows[k] = rows.get(k, 0) + 1

    def code(o, rel, fn, call):
        if isinstance(o, list):
            for x in o: code(x, rel, fn, call)
            return
        if not isinstance(o, dict): return
        t = o.get('Token')
        if t in CALLS: call = _fn_name(o)
        elif t in CASTS:
            c = _obj(o.get('InterfaceClass') or o.get('ClassPtr') or o.get('Class'))  # the dumps name it InterfaceClass
            if c: add(c, rel, fn, 'cast', '')
        elif t in ('EX_ObjectConst', 'EX_StringConst', 'EX_NameConst'):  # a soft path is the string in EX_SoftObjectConst
            c = _obj(o.get('Value') if 'Value' in o else o.get('Object'))
            if c: add(c, rel, fn, 'spawn' if call and SPAWN.search(call) else 'test' if call and TEST.search(call) else 'literal', call or '')
        for k, v in o.items():
            if isinstance(v, (dict, list)): code(v, rel, fn, call)

    def data(o, rel, where, prop):
        if isinstance(o, list):
            for x in o: data(x, rel, where, prop)
            return
        if isinstance(o, dict):
            c = _obj(o)
            if c: add(c, rel, where, 'data', prop)
            for k, v in o.items():
                if isinstance(v, (dict, list)): data(v, rel, where, prop or k)
        elif isinstance(o, str):
            m = SOFT.match(o)
            if m: add(m.group(1), rel, where, 'data', prop)

    for d, _, fs in os.walk(BYTECODE):
        for f in fs:
            if not f.endswith('.json'): continue
            path = os.path.join(d, f)
            with open(path, encoding='utf-8', errors='replace') as h: text = h.read()
            if "Class'" not in text and '_C"' not in text: continue
            try: doc = json.loads(text)
            except ValueError: continue
            files += 1
            rel = os.path.relpath(path, BYTECODE).replace('\\', '/')
            for e in doc if isinstance(doc, list) else [doc]:
                if not isinstance(e, dict): continue
                name, ty = str(e.get('Name', '')), str(e.get('Type', ''))
                if ty == 'Function': code(e.get('ScriptBytecode'), rel, name, None)
                else:
                    if ty.endswith('GeneratedClass'):
                        c = _obj(e.get('Super') or e.get('SuperStruct'))
                        if c: add(c, rel, name, 'parent', '')
                    data(e.get('Properties'), rel, name, '')
    out = {c: [k.split('\t') + [n] for k, n in sorted(rows.items())] for c, rows in refs.items()}
    with open(REFS, 'w', encoding='utf-8', newline='\n') as f: json.dump(out, f, separators=(',', ':'))
    print(f'xref refs: {len(out)} classes named in {files} dumps')


def load_refs():
    newest = 0
    for d, _, fs in os.walk(BYTECODE):
        for f in fs:
            if f.endswith('.json'): newest = max(newest, os.path.getmtime(os.path.join(d, f)))
    if not os.path.exists(REFS) or os.path.getmtime(REFS) < newest: build_refs()
    with open(REFS, encoding='utf-8') as f: return json.load(f)


def refs_cmd(args):
    kinds, by_file, names = None, False, []
    it = iter(args)
    for a in it:
        if a == '--build': build_refs(); return
        if a == '--kind': kinds = set(next(it, '').split(','))
        elif a == '--by-file': by_file = True
        else: names.append(a)
    if kinds and not kinds <= set(KINDS): print('refs: kinds are ' + ', '.join(KINDS)); return
    if not names: print(__doc__); return
    x = load_refs()
    lower = {k.lower(): k for k in x}
    for name in names:
        n = name.lower()
        keys = sorted(k for lk, k in lower.items() if n.strip('*') in lk) if '*' in n else [lower[n]] if n in lower else []
        if not keys: print(f'refs {name}: 0'); continue
        for k in keys:
            rows = [r for r in x[k] if not kinds or r[2] in kinds]
            count = {kd: sum(1 for r in rows if r[2] == kd) for kd in KINDS}
            print(f'refs {k}: {len(rows)}' + (' (' + ', '.join(f'{v} {kd}' for kd, v in count.items() if v) + ')' if rows else ''))
            if by_file:
                files = {}
                for r in rows: files.setdefault(r[0], set()).add(r[2])
                for f in sorted(files): print(f'  {f}  {" ".join(kd for kd in KINDS if kd in files[f])}')
            else:
                for rel, where, kind, detail, times in rows:
                    print(f'  {kind:<7} {rel}  {where}' + (f'  [{detail}]' if detail else '') + (f'  x{times}' if times > 1 else ''))


def load():
    newest = max((os.path.getmtime(p) for p in pseudo_files()), default=0)
    if not os.path.exists(INDEX) or os.path.getmtime(INDEX) < newest: build()
    with open(INDEX, encoding='utf-8') as f: return json.load(f)


def class_files():
    """Lower-case class name -> the pseudo files rendered from it (the file's own name; read from the tree, not the index)."""
    out = {}
    for path in pseudo_files():
        stem = os.path.basename(path)[:-4]
        out.setdefault(stem.lower(), []).append(os.path.relpath(path, PSEUDO).replace('\\', '/'))
    return {k: sorted(v) for k, v in out.items()}


def show(table, key, hits):
    print(f'{table} {key}: {len(hits)}')
    for h in hits: print('  ' + (h if isinstance(h, str) else f'{h[0]}  {h[1]}'))


def main():
    if len(sys.argv) < 2: print(__doc__); return
    cmd = sys.argv[1]
    if cmd == 'build': build(); return
    if cmd == 'refs': refs_cmd(sys.argv[2:]); return
    x = load()
    if cmd == 'grep':
        q = sys.argv[2].lower()
        for t in ('defs', 'calls', 'writes', 'reads'):
            for k in sorted(x[t]):
                if q in k.lower(): show(t, k, x[t][k])
        return
    if cmd not in x: print(__doc__); return
    lower = {k.lower(): k for k in x[cmd]}
    classes = class_files() if cmd == 'defs' else {}
    for name in sys.argv[2:]:
        k = lower.get(name.lower())
        files = classes.get(name.lower()) or (classes.get(name.lower()[:-2]) if name.lower().endswith('_c') else None)
        if k is None and not files: print(f'{cmd} {name}: 0')
        if k is not None: show(cmd, k, x[cmd][k])
        if files:
            # a class: its render is the file of that name; its functions are the `## Name` of the file
            print(f'{cmd} {name}: {len(files)} class file' + ('' if len(files) == 1 else 's'))
            for rel in files:
                fns = sorted(fn for fn, rels in x['defs'].items() if rel in rels)
                print(f'  {rel}  ({len(fns)} function' + ('' if len(fns) == 1 else 's') + (': ' + ', '.join(fns[:12]) + (', ...' if len(fns) > 12 else '') if fns else '') + ')')


if __name__ == '__main__':
    main()
