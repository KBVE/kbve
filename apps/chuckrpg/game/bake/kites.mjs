// Makes src/kites.json, the kites' shapes, out of bake/kites.py. Needs Blender.
import { execFileSync } from 'node:child_process';
import { statSync } from 'node:fs';
import { join } from 'node:path';

const here = import.meta.dirname;
const out = process.argv[2] ?? join(here, '../src/kites.json');
const said = execFileSync('blender', ['-Y', '-b', '--python-exit-code', '3', '-P', join(here, 'kites.py'), '--', out], { encoding: 'utf8', maxBuffer: 1 << 26 });
console.log(said.split('\n').filter((l) => l.startsWith('SEWN')).join('\n'), `\n${(statSync(out).size / 1024).toFixed(0)} KB`);
