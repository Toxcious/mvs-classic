// usage: node uber_follow.js <pseudo.txt> <function> offset...  -> statements from each offset, following plain
// gotos, up to the first pop_flow / return (conditional jumps are printed, not followed)
const fs = require('fs');
const [file, fn, ...offs] = process.argv.slice(2);
const txt = fs.readFileSync(file, 'utf8').replace(/\r\n/g, '\n');
const start = txt.indexOf('## ' + fn + '\n');
if (start < 0) throw new Error('no function ' + fn);
const body = txt.slice(start).split('\n## ')[0].split('\n').slice(1);
const st = new Map();
const order = [];
for (const l of body) {
  const m = /^\s*(\d+) (.*)$/.exec(l);
  if (m) { st.set(+m[1], m[2]); order.push(+m[1]); }
}
const next = (o) => order[order.indexOf(o) + 1];
for (const a of offs) {
  console.log('== @' + a);
  let o = +a;
  for (let n = 0; n < 60 && o !== undefined; n++) {
    const s = st.get(o);
    if (s === undefined) { console.log('  ? ' + o); break; }
    const g = /^goto (\d+)$/.exec(s);
    if (g) { o = +g[1]; continue; }
    console.log('  ' + o + ' ' + s);
    if (s === 'pop_flow' || s === 'return') break;
    o = next(o);
  }
}
