"""Flatten CUE4Parse Kismet bytecode JSON into readable pseudo-code (read-only helper).

KP_EXTRA=1 (or `python kismet_pseudo.py --extra <file.json> [function ...]`) prints more, and is off by default:
the extract/pseudo files are rendered without it, so a render with it differs from them on these lines only.
  - a latent call's resume offset: the LatentActionInfo literal `struct{EX_SkipOffsetConst, ...}` becomes
    `struct{resume@<ubergraph offset>, ...}` (Delay, RetriggerableDelay, MoveComponentTo ...: the statement the
    ubergraph is entered at when the action fires; tools/analysis/latent_links.js lists the same pairs)
  - delegates: `bind(<function>, <delegate>, <object>)`, `<multicast> += <delegate>`, `-=`, `clear <multicast>`
  - `text("...")`, `rot(pitch,yaw,roll)`, `transform{...}`, `<array>[<index>]` for the tokens the default prints by name
  - enum bytes, as `<n>/*<name>*/`, where the literal's type is known from the bytecode: a literal assigned to,
    selected into, compared with or put into an array of a variable whose property names an enum, and the channel /
    response literals of SetCollisionResponseToChannel(s), SetCollisionObjectType, SetCollisionEnabled.
    UserDefinedEnum: the display name from the enum asset (extract/json), by the byte value (not by the
    NewEnumerator number). Engine enums: ECollisionChannel, ECollisionResponse, ECollisionEnabled, ETraceTypeQuery,
    EObjectTypeQuery only; the first three by the UE 4.26 enum order, the custom channels' names and the trace /
    object type order from extract/raw/MultiVersus/Config/DefaultEngine.ini (DefaultChannelResponses, in channel
    order).
    Another native enum has no name here (its values are not in the dumps).
"""
import json, sys, re, os
EXTRA = os.environ.get('KP_EXTRA') == '1'
_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
_enums = {}
def _engine_enums():
    """ECollisionChannel and the two K2 query enums with this build's channel names (DefaultEngine.ini)."""
    if 'ECollisionChannel' in _enums: return
    ecc = {0: 'ECC_WorldStatic', 1: 'ECC_WorldDynamic', 2: 'ECC_Pawn', 3: 'ECC_Visibility', 4: 'ECC_Camera', 5: 'ECC_PhysicsBody', 6: 'ECC_Vehicle', 7: 'ECC_Destructible'}
    for k in range(6): ecc[8 + k] = f'ECC_EngineTraceChannel{k + 1}'
    for k in range(18): ecc[14 + k] = f'ECC_GameTraceChannel{k + 1}'
    obj = ['WorldStatic', 'WorldDynamic', 'Pawn', 'PhysicsBody', 'Vehicle', 'Destructible']; trace = ['Visibility', 'Camera']
    ini = os.path.join(_ROOT, 'extract', 'raw', 'MultiVersus', 'Config', 'DefaultEngine.ini')
    if os.path.isfile(ini):
        rows = {}
        for line in open(ini, encoding='utf-8', errors='replace'):
            m = re.match(r'\+DefaultChannelResponses=\(Channel=ECC_GameTraceChannel(\d+),.*?bTraceType=(\w+),.*?Name="([^"]*)"', line)
            if m: rows[int(m.group(1))] = (m.group(2) == 'True', m.group(3))
        for k in sorted(rows):
            ecc[13 + k] = f'ECC_GameTraceChannel{k} {rows[k][1]}'
            (trace if rows[k][0] else obj).append(rows[k][1])
    _enums['ECollisionChannel'] = ecc
    _enums['ETraceTypeQuery'] = {i: f'TraceTypeQuery{i + 1} {n}' for i, n in enumerate(trace)}
    _enums['EObjectTypeQuery'] = {i: f'ObjectTypeQuery{i + 1} {n}' for i, n in enumerate(obj)}
    _enums['ECollisionResponse'] = {0: 'ECR_Ignore', 1: 'ECR_Overlap', 2: 'ECR_Block'}
    _enums['ECollisionEnabled'] = {0: 'NoCollision', 1: 'QueryOnly', 2: 'PhysicsOnly', 3: 'QueryAndPhysics'}
def _enum_names(ref):
    """An enum reference of a property ({ObjectName, ObjectPath}) or an engine enum's name -> {value: name}."""
    if isinstance(ref, str): _engine_enums(); return _enums.get(ref, {})
    if not isinstance(ref, dict): return {}
    name = str(ref.get('ObjectName', '')); path = str(ref.get('ObjectPath', ''))
    if name.startswith("Enum'"): _engine_enums(); return _enums.get(name[5:-1], {})
    if not name.startswith("UserDefinedEnum'"): return {}
    if path not in _enums:
        out = {}
        file = os.path.join(_ROOT, 'extract', 'json', *path.rsplit('.', 1)[0].split('/')) + '.json'
        try:
            e = next(x for x in json.load(open(file, encoding='utf-8-sig')) if x.get('Type') == 'UserDefinedEnum')
            disp = {x.get('Key'): (x.get('Value') or {}).get('SourceString') for x in (e.get('Properties') or {}).get('DisplayNameMap', []) if isinstance(x, dict)}
            for k, v in (e.get('Names') or {}).items():
                short = k.split('::')[-1]
                if not short.endswith('_MAX'): out[v] = disp.get(short) or short
        except (OSError, ValueError, StopIteration): pass
        _enums[path] = out
    return _enums[path]
def _enum_of(o):
    """The enum of the property an expression reads or writes (a variable, a member, an array of them), or None."""
    if not isinstance(o, dict): return None
    t = o.get('Token')
    if t in ('EX_Context', 'EX_Context_FailSilent', 'EX_ClassContext'): return _enum_of(o.get('ContextExpression'))
    if t == 'EX_ArrayGetByRef': return _enum_of(o.get('ArrayVariable'))
    pr = o.get('Variable') if t in ('EX_LocalVariable', 'EX_InstanceVariable', 'EX_LocalOutVariable', 'EX_DefaultVariable', 'EX_ClassSparseDataVariable') else o.get('Property') if t == 'EX_StructMemberContext' else None
    while isinstance(pr, dict) and 'Type' not in pr and isinstance(pr.get('Property'), dict): pr = pr['Property']
    if not isinstance(pr, dict): return None
    if isinstance(pr.get('Inner'), dict): pr = pr['Inner']
    return pr.get('Enum') if isinstance(pr.get('Enum'), dict) else None
def _lit(o, en):
    """expr(o), an enum literal (also inside a select) with its name when the enum `en` is known."""
    if not en or not isinstance(o, dict): return expr(o)
    t = o.get('Token')
    if t in ('EX_ByteConst', 'EX_IntConst'):
        n = _enum_names(en).get(o.get('Value'))
        return f"{o.get('Value')}/*{n}*/" if n else str(o.get('Value'))
    if t == 'EX_SwitchValue':
        ix = _enum_of(o.get('IndexTerm'))
        cases = ' | '.join(f"{_lit(c.get('CaseIndexValueTerm'), ix)}:{_lit(c.get('CaseTerm'), en)}" for c in o.get('Cases', []))
        return f"switch({expr(o.get('IndexTerm'))}){{{cases} | default:{_lit(o.get('DefaultTerm'), en)}}}"
    if t == 'EX_ArrayConst': return '[' + ', '.join(_lit(x, en) for x in o.get('Elements', [])) + ']'
    return expr(o)
# native calls whose literal parameters are enums: function -> {parameter index: engine enum}
_CALL_ENUMS = {
    'SetCollisionResponseToChannel': {0: 'ECollisionChannel', 1: 'ECollisionResponse'},
    'SetCollisionResponseToAllChannels': {0: 'ECollisionResponse'},
    'SetCollisionObjectType': {0: 'ECollisionChannel'},
    'SetCollisionEnabled': {0: 'ECollisionEnabled'},
}
_COMPARE = ('EqualEqual_ByteByte', 'NotEqual_ByteByte', 'EqualEqual_IntInt', 'NotEqual_IntInt')
def on(v): return v.get('ObjectName') if isinstance(v,dict) else v
def var(o):
    v=o.get('Variable')
    if isinstance(v,dict) and 'Property' in v: return v['Property'].get('Name','?')
    if isinstance(v,dict) and v.get('Path'): return '.'.join(v['Path'])
    return str(on(v))
def expr(o):
    if not isinstance(o,dict): return str(o)
    t=o.get('Token','?')
    if t in('EX_CallMath','EX_FinalFunction','EX_VirtualFunction','EX_LocalFinalFunction','EX_LocalVirtualFunction'):
        fn=str(on(o.get('Function') or o.get('StackNode') or o.get('FunctionName')) or '').split(':')[-1].rstrip("'")
        if EXTRA:
            ps=o.get('Parameters',[]); en={}
            if fn in _CALL_ENUMS: en=dict(_CALL_ENUMS[fn])
            elif fn in _COMPARE and len(ps)==2:
                e=_enum_of(ps[0]) or _enum_of(ps[1])
                if e: en={0:e,1:e}
            return f"{fn}({', '.join(_lit(p,en.get(i)) for i,p in enumerate(ps))})"
        return f"{fn}({', '.join(expr(p) for p in o.get('Parameters',[]))})"
    if t in('EX_LocalVariable','EX_InstanceVariable','EX_LocalOutVariable','EX_DefaultVariable','EX_ClassSparseDataVariable'): return var(o)
    if t in('EX_Context','EX_Context_FailSilent','EX_ClassContext'): return f"{expr(o.get('ObjectExpression'))}.{expr(o.get('ContextExpression'))}"
    if t=='EX_InterfaceContext': return expr(o.get('InterfaceValue'))
    if t in('EX_FloatConst','EX_IntConst','EX_ByteConst','EX_NameConst','EX_StringConst','EX_Int64Const','EX_UInt64Const'): return str(o.get('Value'))
    if t=='EX_True': return 'true'
    if t=='EX_False': return 'false'
    if t=='EX_Self': return 'self'
    if t=='EX_ObjectConst': return str(on(o.get('Object') or o.get('Value')))
    if t=='EX_StructMemberContext':
        pr=o.get('Property',{}); pr=pr.get('Property',pr) if isinstance(pr,dict) else pr
        nm=(pr['Path'][-1] if pr.get('Path') else pr.get('Name','?')) if isinstance(pr,dict) else str(pr)
        nm=re.sub(r'_\d+_[0-9A-F]{32}$','',nm)
        return f"{expr(o.get('StructExpression'))}.{nm}"
    if t in('EX_DynamicCast','EX_Cast','EX_ObjToInterfaceCast','EX_InterfaceToObjCast','EX_CrossInterfaceCast','EX_MetaCast'): return f"cast<{on(o.get('ClassPtr') or o.get('InterfaceClass')) or o.get('ConversionType','')}>({expr(o.get('Target'))})"
    if EXTRA:
        if t=='EX_SkipOffsetConst': return f"resume@{o.get('Value')}"
        if t=='EX_SwitchValue' and _enum_of(o.get('IndexTerm')): return _lit(o,{'ObjectName':''})
        if t=='EX_BindDelegate': return f"bind({o.get('FunctionName')}, {expr(o.get('Delegate'))}, {expr(o.get('ObjectTerm'))})"
        if t=='EX_AddMulticastDelegate': return f"{expr(o.get('MulticastDelegate'))} += {expr(o.get('Delegate'))}"
        if t=='EX_RemoveMulticastDelegate': return f"{expr(o.get('MulticastDelegate'))} -= {expr(o.get('Delegate'))}"
        if t=='EX_ClearMulticastDelegate': return f"clear {expr(o.get('DelegateToClear'))}"
        if t=='EX_TextConst':
            v=o.get('Value'); v=(v.get('SourceString') or v.get('LocalizedString') or v) if isinstance(v,dict) else v
            v=v.get('Value',v) if isinstance(v,dict) else v
            return 'text(' + json.dumps(v if isinstance(v,str) else str(v), ensure_ascii=False) + ')'
        if t=='EX_RotationConst': v=o.get('Value',{}); return f"rot({v.get('Pitch')},{v.get('Yaw')},{v.get('Roll')})"
        if t=='EX_TransformConst':
            v=o.get('Value',{}); r=v.get('Rotation',{}) or {}; l=v.get('Translation',{}) or {}; c=v.get('Scale3D',{}) or {}
            return f"transform{{rot quat({r.get('X')},{r.get('Y')},{r.get('Z')},{r.get('W')}), loc ({l.get('X')},{l.get('Y')},{l.get('Z')}), scale ({c.get('X')},{c.get('Y')},{c.get('Z')})}}"
        if t=='EX_ArrayGetByRef': return f"{expr(o.get('ArrayVariable'))}[{expr(o.get('ArrayIndex'))}]"
    if t=='EX_SwitchValue':
        cases=' | '.join(f"{expr(c.get('CaseIndexValueTerm'))}:{expr(c.get('CaseTerm'))}" for c in o.get('Cases',[]))
        return f"switch({expr(o.get('IndexTerm'))}){{{cases} | default:{expr(o.get('DefaultTerm'))}}}"
    if t=='EX_VectorConst': v=o.get('Value',{}); return f"({v.get('X')},{v.get('Y')},{v.get('Z')})"
    if t=='EX_Vector2DConst' : v=o.get('Value',{}); return f"({v.get('X')},{v.get('Y')})"
    if t=='EX_ArrayConst': return '['+', '.join(expr(x) for x in o.get('Elements',[]))+']'
    if t=='EX_StructConst': return 'struct{'+', '.join(expr(x) for x in o.get('Properties',[]))+'}'
    if t=='EX_CallMulticastDelegate': return f"broadcast {expr(o.get('Delegate'))}({', '.join(expr(p) for p in o.get('Parameters',[]))})"
    if t=='EX_SoftObjectConst': return 'soft(' + expr(o.get('Value')) + ')'
    if t=='EX_NoObject': return 'null'
    if t=='EX_Nothing': return ''
    return t
def stmt(o):
    t=o.get('Token')
    if EXTRA and t in('EX_Let','EX_LetValueOnPersistentFrame') and _enum_of(o.get('Variable')): return f"{expr(o.get('Variable'))} = {_lit(o.get('Expression'),_enum_of(o.get('Variable')))}"
    if EXTRA and t=='EX_SetArray' and _enum_of(o.get('AssigningProperty')): return f"{expr(o.get('AssigningProperty'))} = [{', '.join(_lit(x,_enum_of(o.get('AssigningProperty'))) for x in o.get('Elements',[]))}]"
    if t in('EX_Let','EX_LetBool','EX_LetObj','EX_LetValueOnPersistentFrame','EX_LetWeakObjPtr','EX_LetDelegate','EX_LetMulticastDelegate'): return f"{expr(o.get('Variable'))} = {expr(o.get('Expression'))}"
    if t=='EX_Return': return 'return'
    if t=='EX_JumpIfNot': return f"if not ({expr(o.get('BooleanExpression') or o.get('Condition'))}) goto {o.get('CodeOffset')}"
    if t=='EX_PopExecutionFlowIfNot': return f"if not ({expr(o.get('BooleanExpression'))}) pop_flow"
    if t=='EX_Jump': return f"goto {o.get('CodeOffset')}"
    if t=='EX_ComputedJump': return f"goto *({expr(o.get('CodeOffsetExpression'))})"
    if t=='EX_PopExecutionFlow': return 'pop_flow'
    if t=='EX_PushExecutionFlow': return f"push_flow {o.get('PushingAddress')}"
    if t=='EX_SetArray': return f"{expr(o.get('AssigningProperty'))} = [{', '.join(expr(x) for x in o.get('Elements',[]))}]"
    return expr(o)
def resolve(path):
    """A file as given, else under extract/json-bytecode by its tail: `X`, `X.json`, `Projectiles/X.json` (the
    tail's folders matched from the end, case-insensitive). One match or an error naming them."""
    if os.path.exists(path): return path
    tail = path.replace('\\', '/').strip('/')
    if not tail.lower().endswith('.json'): tail += '.json'
    want = tail.lower().split('/')
    root = os.path.join(_ROOT, 'extract', 'json-bytecode')
    hits = []
    for d, _, files in os.walk(root):
        for f in files:
            if f.lower() != want[-1]: continue
            full = os.path.join(d, f)
            parts = os.path.relpath(full, root).replace('\\', '/').lower().split('/')
            if parts[-len(want):] == want: hits.append(full)
    if len(hits) != 1:
        sys.exit(f"{path}: {len(hits)} files under {root}" + (', pass one:\n' + '\n'.join(hits) if hits else ''))
    return hits[0]
def dump(path, fnames, limit=int(__import__("os").environ.get("KP_LIMIT", 400)), width=None):
    if width is None: width=int(__import__("os").environ.get("KP_WIDTH", 400))
    d=json.load(open(resolve(path),encoding='utf-8-sig'))
    for e in d:
        if e['Type']=='Function' and (not fnames or e['Name'] in fnames):
            print(f"\n## {e['Name']}")
            for s in e.get('ScriptBytecode',[])[:limit]:
                print("  ", str(s.get('StatementIndex','')).rjust(5), stmt(s)[:width])
if __name__=='__main__':
    if '--extra' in sys.argv: sys.argv.remove('--extra'); EXTRA=True
    dump(sys.argv[1], sys.argv[2:] )
