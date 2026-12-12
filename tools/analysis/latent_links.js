// node tools/analysis/latent_links.js <json-bytecode file | class name>: prints 'call offset -> resume offset' for
// every latent call (Delay, RetriggerableDelay, ...): the Linkage the pseudo renderer does not print. A bare class
// name (SeismicReactor, SeismicReactor.json) is looked up under extract/json-bytecode.
const fs = require('fs');
const path = require('path');
function resolve(arg) {
  if (fs.existsSync(arg)) return arg;
  const want = (arg.endsWith('.json') ? arg : arg + '.json').toLowerCase();
  const root = path.join(__dirname, '..', '..', 'extract', 'json-bytecode');
  const hits = fs.readdirSync(root, { recursive: true }).filter((f) => path.basename(f).toLowerCase() === want);
  if (hits.length !== 1) {
    console.error(hits.length ? `${arg}: ${hits.length} files, pass one:\n${hits.join('\n')}` : `${arg}: no such file under ${root}`);
    process.exit(1);
  }
  return path.join(root, hits[0]);
}
const d = JSON.parse(fs.readFileSync(resolve(process.argv[2]), 'utf8'));
const out = [];
function walk(o, stmtOff) {
  if (Array.isArray(o)) { for (const x of o) walk(x, stmtOff); return; }
  if (!o || typeof o !== 'object') return;
  const off = o.StatementIndex ?? stmtOff;
  if (o.Token === 'EX_SkipOffsetConst') out.push(`${off} -> ${o.Value}`);
  for (const k in o) walk(o[k], off);
}
walk(d, -1);
console.log(out.join('\n'));
