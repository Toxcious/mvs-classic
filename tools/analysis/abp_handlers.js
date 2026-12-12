// usage: node abph.js <json> idx...  -> each anim node's exposed-input handler (bound function or copies)
const j = require(require('path').resolve(process.argv[2]));
const cls = j.find((x) => x.Type === 'AnimBlueprintGeneratedClass');
const cp = cls.ChildProperties;
const cnt = cp.filter((p) => /AnimNode_|Node'$/.test(p.Struct?.ObjectName ?? '')).length;
const L = cls.Properties.PropertyAccessLibrary;
const copies = Array.isArray(L.CopyBatches) ? L.CopyBatches[0].Copies : L.CopyBatches.Copies;
const path = (p) => L.PathSegments.slice(p.PathSegmentStartIndex, p.PathSegmentStartIndex + p.PathSegmentCount).map((s) => s.Name + (s.ArrayIndex >= 0 ? '[' + s.ArrayIndex + ']' : '')).join('.');
for (const a of process.argv.slice(3)) {
  const name = cp[cnt - +a].Name;
  const h = cls.Properties.EvaluateGraphExposedInputs.find((e) => e.ValueHandlerNodeProperty.Path[0] === name);
  if (!h) { console.log('#' + a, name, '(no handler)'); continue; }
  const cr = h.CopyRecords.map((r) => {
    const op = r.PostCopyOperation && r.PostCopyOperation !== 'EPostCopyOperation::None' ? ' [' + r.PostCopyOperation + ']' : '';
    const c = copies[r.CopyIndex];
    const d = [];
    for (let k = c.DestAccessStartIndex; k < c.DestAccessEndIndex; k++) d.push(path(L.DestPaths[k]));
    return path(L.SrcPaths[c.AccessIndex]) + op + ' -> ' + d.join(', ');
  });
  console.log('#' + a, name, h.BoundFunction !== 'None' ? 'fn ' + h.BoundFunction : '', cr.join(' | '));
}
