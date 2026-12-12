// usage: node abpnode.js <json> idx...   (anim node index N -> ChildProperties[count - N])
const j = require(require('path').resolve(process.argv[2]));
const cls = j.find((x) => x.Type === 'AnimBlueprintGeneratedClass');
const cdo = j.find((x) => x.Name && x.Name.startsWith('Default__') && x.Name.endsWith(cls.Name));
const cp = cls.ChildProperties;
const cnt = cp.filter((p) => /AnimNode_|Node'$/.test(p.Struct?.ObjectName ?? '')).length;
for (const a of process.argv.slice(3)) {
  const p = cp[cnt - +a];
  console.log('#' + a, p.Name, (p.Struct?.ObjectName ?? p.Type).replace(/ScriptStruct'|'/g, ''));
  console.log(JSON.stringify(cdo.Properties[p.Name]).slice(0, +process.env.LEN || 900));
}
