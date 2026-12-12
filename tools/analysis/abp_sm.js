// usage: node abpsm.js <json> [machineIdx...] -> states (with nested machines/players), transitions + rule handler
const j = require(require('path').resolve(process.argv[2]));
const cls = j.find((x) => x.Type === 'AnimBlueprintGeneratedClass');
const cdo = j.find((x) => x.Name && x.Name.startsWith('Default__') && x.Name.endsWith(cls.Name));
const cp = cls.ChildProperties;
const cnt = cp.filter((p) => /AnimNode_|Node'$/.test(p.Struct?.ObjectName ?? '')).length;
const prop = (n) => cp[cnt - n];
const val = (n) => cdo.Properties[prop(n).Name] ?? {};
const kids = (n) => {
  const out = [];
  const walk = (v) => {
    if (v && typeof v === 'object') {
      if ('LinkID' in v && Object.keys(v).length === 1) { if (v.LinkID >= 0) out.push(cnt - 1 - v.LinkID); return; }
      for (const k of Object.values(v)) walk(k);
    }
  };
  walk(val(n));
  return out;
};
const bsm = cls.Properties.BakedStateMachines;
const smNode = {}; // StateMachineIndexInClass -> node
for (let n = 0; n < cnt; n++) if (/StateMachine/.test(prop(n).Name)) smNode[val(n).StateMachineIndexInClass] = n;
const desc = (root) => {
  const seen = new Set(), out = [];
  const st = [root];
  while (st.length) {
    const n = st.pop();
    if (seen.has(n)) continue;
    seen.add(n);
    const t = (prop(n).Struct?.ObjectName ?? '').replace(/ScriptStruct'AnimNode_|'/g, '');
    if (t === 'StateMachine') { out.push('SM' + val(n).StateMachineIndexInClass + '(' + bsm[val(n).StateMachineIndexInClass].MachineName + ')'); continue; }
    if (/Player|Layer|LinkedAnim|Slot|SaveCached|UseCached|Blend|Mirror/.test(t)) out.push(t + '#' + n);
    st.push(...kids(n));
  }
  return out.join(' ');
};
const handler = (n) => {
  const h = cls.Properties.EvaluateGraphExposedInputs.find((e) => e.ValueHandlerNodeProperty.Path[0] === prop(n).Name);
  return h ? (h.BoundFunction !== 'None' ? h.BoundFunction.replace(/.*AnimGraphNode_/, 'fn:') : 'copies') : '-';
};
const sel = process.argv.slice(3).map(Number);
bsm.forEach((m, mi) => {
  if (sel.length && !sel.includes(mi)) return;
  console.log('== SM' + mi, m.MachineName, 'node', smNode[mi], JSON.stringify(val(smNode[mi] ?? 0)));
  m.States.forEach((s, si) => console.log(`  S${si} ${s.StateName}${s.bIsAConduit ? ' (conduit ' + handler(s.EntryRuleNodeIndex) + ')' : ''} root#${s.StateRootNodeIndex} reset=${s.bAlwaysResetOnEntry} : ${desc(s.StateRootNodeIndex)}`));
  m.States.forEach((s, si) => s.Transitions.forEach((t) => {
    const tr = m.Transitions[t.TransitionIndex];
    console.log(`  T${t.TransitionIndex} ${m.States[tr.PreviousState].StateName} -> ${m.States[tr.NextState].StateName} xf=${tr.CrossfadeDuration} ${tr.BlendMode.replace('EAlphaBlendOption::', '')} ${tr.LogicType.replace('ETransitionLogicType::TLT_', '')} rule#${t.CanTakeDelegateIndex} ${handler(t.CanTakeDelegateIndex)} want=${t.bDesiredTransitionReturnValue} auto=${t.bAutomaticRemainingTimeRule}`);
  }));
});
