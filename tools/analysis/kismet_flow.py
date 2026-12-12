"""kismet_flow.py <bp.json> <function> <entry offset> [max statements] : read-only helper.
Prints the statements of a (ubergraph) function reachable from one entry offset, in offset order, following
jumps, conditional branches and the push/pop execution-flow stack. Gaps between reachable runs are marked."""
import json, os, sys
sys.path.insert(0, os.path.dirname(__file__)); from kismet_pseudo import stmt
def reach(code, entry, cap=200000):
    idx = {s['StatementIndex']: i for i, s in enumerate(code)}
    seen, out, work = set(), set(), [(entry, ())]
    while work and len(seen) < cap:
        off, st = work.pop()
        if (off, st) in seen or off not in idx: continue
        seen.add((off, st)); i = idx[off]; s = code[i]; out.add(off); t = s['Token']
        nxt = code[i + 1]['StatementIndex'] if i + 1 < len(code) else None
        pop = [(st[-1], st[:-1])] if st else []
        if t == 'EX_Jump': work.append((s['CodeOffset'], st))
        elif t == 'EX_JumpIfNot': work += [(nxt, st), (s['CodeOffset'], st)]
        elif t == 'EX_PushExecutionFlow': work.append((nxt, st + (s['PushingAddress'],)))
        elif t == 'EX_PopExecutionFlow': work += pop
        elif t == 'EX_PopExecutionFlowIfNot': work += [(nxt, st)] + pop
        elif t in ('EX_Return', 'EX_EndOfScript', 'EX_ComputedJump'): pass
        else: work.append((nxt, st))
    return out
if __name__ == '__main__':
    d = json.load(open(sys.argv[1], encoding='utf-8-sig'))
    code = [e for e in d if e.get('Type') == 'Function' and e['Name'] == sys.argv[2]][0]['ScriptBytecode']
    r = reach(code, int(sys.argv[3])); mx = int(sys.argv[4]) if len(sys.argv) > 4 else 100000; prev = None; n = 0
    for i, s in enumerate(code):
        if s['StatementIndex'] in r:
            if prev is not None and prev != i - 1: print('   ...')
            print('  ', str(s['StatementIndex']).rjust(6), stmt(s)[:300]); prev = i; n += 1
            if n >= mx: break
