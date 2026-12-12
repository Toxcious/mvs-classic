// List SetDynamicSubtree(tag, asset) calls in a bytecode JSON dump, in statement order (read-only helper).
// usage: node bt_inject.js <Blueprint.json>
const s = require('fs').readFileSync(process.argv[2], 'utf8');
let i = 0;
while ((i = s.indexOf('"Function": "SetDynamicSubtree"', i + 1)) > 0) {
  const st = s.lastIndexOf('"StatementIndex": ', i);
  const idx = s.slice(st + 18, s.indexOf(',', st));
  const seg = s.slice(i, i + 1500).replace(/\s+/g, ' ');
  const tag = /"EX_NameConst", "Value": "([^"]+)"/.exec(seg);
  const obj = /"Token": "EX_ObjectConst", "Value": \{ "ObjectName": "([^"]+)"/.exec(seg);
  console.log(idx, tag && tag[1], obj ? obj[1] : '(non-const)');
}
