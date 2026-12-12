// Print a CUE4Parse BehaviorTree JSON dump as an indented tree (read-only helper).
// usage: node bt_tree.js <BehaviorTree.json>
const fs = require('fs');
const j = JSON.parse(fs.readFileSync(process.argv[2], 'utf8').replace(/^﻿/, ''));
const byName = new Map(j.map((e) => [e.Name, e]));
const SKIP = new Set(['TreeAsset', 'ParentNode', 'ObservedKeyNames', 'Children', 'Services', 'NodeName']);
const ref = (r) => (r && r.ObjectName ? r.ObjectName.replace(/^.*:/, '').replace(/'$/, '') : null);
function val(v) {
  if (v === null || v === undefined) return 'null';
  if (Array.isArray(v)) return '[' + v.map(val).join(', ') + ']';
  if (typeof v === 'object') {
    if (v.ObjectName) return v.ObjectName.replace(/^[^']*'/, '').replace(/'$/, '');
    if ('SelectedKeyName' in v) return '@' + v.SelectedKeyName;
    if ('TagName' in v) return v.TagName;
    return '{' + Object.entries(v).map(([k, x]) => `${k}:${val(x)}`).join(', ') + '}';
  }
  return String(v);
}
function desc(name) {
  const e = byName.get(name);
  if (!e) return name;
  const p = e.Properties || {};
  const props = Object.entries(p)
    .filter(([k]) => !SKIP.has(k))
    .map(([k, v]) => `${k}=${val(v)}`)
    .join(' ');
  const label = p.NodeName ? ` "${p.NodeName}"` : '';
  return `${e.Type}${label} <${name}>${props ? ' ' + props : ''}`;
}
function walk(name, ind) {
  const e = byName.get(name);
  console.log(ind + desc(name));
  if (!e) return;
  const p = e.Properties || {};
  for (const s of p.Services || []) console.log(ind + '  ~svc ' + desc(ref(s)));
  for (const c of p.Children || []) {
    for (const d of c.Decorators || []) console.log(ind + '  ?dec ' + desc(ref(d)));
    if (c.DecoratorOps && c.DecoratorOps.length) console.log(ind + '  ?ops ' + val(c.DecoratorOps));
    const child = ref(c.ChildComposite) || ref(c.ChildTask);
    if (child) walk(child, ind + '  ');
    // task services
  }
}
const bt = j.find((e) => e.Type === 'BehaviorTree');
console.log(`# ${bt.Name} blackboard=${val(bt.Properties.BlackboardAsset)}`);
for (const d of bt.Properties.RootDecorators || []) console.log('?rootdec ' + desc(ref(d)));
walk(ref(bt.Properties.RootNode), '');
