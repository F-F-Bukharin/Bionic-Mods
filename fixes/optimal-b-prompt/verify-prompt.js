// verify-prompt.js <model.yaml> <external-api-system-prompts.json> <model name> [prompt.md]
// Independent check (Node's JSON parser, not PowerShell's): the string stored for <model name> in the sidecar must be
// identical, code unit for code unit, to the JSON string value of llm.prediction.systemPrompt in the hub model.yaml,
// and (when given) to the text of prompt.md minus its one trailing newline.
// Exit code 0 = identical, 1 = different or unreadable. Prints lengths and SHA-256 of the UTF-8 bytes. Never prints the text.
'use strict';
const fs = require('fs');
const crypto = require('crypto');

const [yamlPath, sidecarPath, name, mdPath] = process.argv.slice(2);
if (!yamlPath || !sidecarPath || !name) {
  console.error('usage: node verify-prompt.js <model.yaml> <sidecar.json> <model name> [prompt.md]');
  process.exit(1);
}

function yamlPrompt(p) {
  const lines = fs.readFileSync(p, 'utf8').split(/\r?\n/);
  const hits = [];
  lines.forEach((l, i) => { if (/^\s*-\s*key:\s*llm\.prediction\.systemPrompt\s*$/.test(l)) hits.push(i); });
  if (hits.length !== 1) throw new Error('expected exactly one llm.prediction.systemPrompt key in yaml, found ' + hits.length);
  const m = lines[hits[0] + 1].match(/^\s*value:\s*(".*")\s*$/);
  if (!m) throw new Error('the line after the key is not a one-line double-quoted value');
  return JSON.parse(m[1]);
}

const sha = s => crypto.createHash('sha256').update(Buffer.from(s, 'utf8')).digest('hex');
const same = (a, b) => a === b && Buffer.from(a, 'utf8').equals(Buffer.from(b, 'utf8'));

try {
  const a = yamlPrompt(yamlPath);
  const side = JSON.parse(fs.readFileSync(sidecarPath, 'utf8'));
  if (!Object.prototype.hasOwnProperty.call(side, name)) throw new Error('sidecar has no entry named ' + name);
  const b = side[name];
  if (typeof b !== 'string') throw new Error('sidecar entry is not a string');
  let ok = same(a, b);
  console.log('yaml    : ' + a.length + ' chars, sha256 ' + sha(a));
  console.log('sidecar : ' + b.length + ' chars, sha256 ' + sha(b));
  console.log('sidecar vs yaml: ' + (ok ? 'IDENTICAL' : 'DIFFERENT'));
  if (mdPath) {
    const md = fs.readFileSync(mdPath, 'utf8').replace(/\r?\n$/, '');
    const okMd = same(md, b);
    console.log('md      : ' + md.length + ' chars, sha256 ' + sha(md));
    console.log('sidecar vs md  : ' + (okMd ? 'IDENTICAL' : 'DIFFERENT'));
    ok = ok && okMd;
  }
  process.exit(ok ? 0 : 1);
} catch (e) {
  console.error('verify-prompt: ' + e.message);
  process.exit(1);
}
