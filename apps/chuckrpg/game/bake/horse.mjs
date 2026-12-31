// The horse of Moore's RPG Template (Fab, see public/CREDITS.txt) and its saddle and bridle: exported headless from the
// Unreal project, its clips carried onto its glTF rig, fewer triangles, a small picture each and fewer keys. Needs Unreal 5.8 and Blender.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import { NodeIO } from '@gltf-transform/core';
import { prune } from '@gltf-transform/functions';
import sharp from 'sharp';
import { relieveTga } from './relief.mjs';

const here = import.meta.dirname;
const PROJECT = process.argv[2];
const OUT = join(here, '../public/models/horse.glb');
const EDITOR = join(homedir(), 'Games/UE_5.8/Engine/Binaries/Mac/UnrealEditor.app/Contents/MacOS/UnrealEditor');
const KEYS_PER_SECOND = 15;

const work = mkdtempSync(join(tmpdir(), 'horse-'));
const [source, glb, page, tack, hair] = ['source', 'horse.glb', 'page.png', 'tack.png', 'hair.png'].map((f) => join(work, f));
// A mesh needs no renderer to go out as glTF, so the editor runs without one.
execFileSync(EDITOR, [join(PROJECT, 'MooreSRPGTemplate.uproject'), '-run=pythonscript', `-script=${join(here, 'horse_export.py')}`, '-nullrhi', '-unattended', '-nosplash', '-nosound'], { env: { ...process.env, HORSE_OUT: source }, stdio: 'ignore' });
if (!['horse.glb', 'tack.glb', 'tack.json', 'skin.tga', 'hair_alpha.tga', 'hair_root.tga', 'hair_id.tga', 'hair_depth.tga'].every((f) => existsSync(join(source, f)))) throw new Error(`the editor exported nothing to ${source}`);
// -Y: no script that came inside a file is run.
const slots = JSON.parse(readFileSync(join(source, 'tack.json'), 'utf8')).length;
for (const name of ['skin', ...Array.from({ length: slots }, (_, i) => `slot${i}`)]) await relieveTga(source, name);
const said = execFileSync('blender', ['-Y', '-b', '--python-exit-code', '3', '-P', join(here, 'horse.py'), '--', source, glb, page, tack, hair], { encoding: 'utf8', maxBuffer: 1 << 26 });
console.log(said.split('\n').filter((l) => /^(GAIT|BAKED)/.test(l)).join('\n'));

const picture = (file) => sharp(file).removeAlpha().png({ palette: true, colours: 128, dither: 0.6 }).toBuffer();
const doc = await new NodeIO().read(glb);
const root = doc.getRoot();
const buffer = root.listBuffers()[0];
const accessor = (type, array, normalized = false) => doc.createAccessor().setType(type).setArray(array).setNormalized(normalized).setBuffer(buffer);
const worn = async (name, file) => doc.createMaterial(name).setBaseColorTexture(doc.createTexture(name).setImage(await picture(file)).setMimeType('image/png'));
const [skin, saddle] = [await worn('horse', page), await worn('tack', tack)];
// The hair keeps its alpha: the game cuts the cards out by it and colours them for the coat.
const strands = doc.createMaterial('mane').setBaseColorTexture(doc.createTexture('mane').setImage(await sharp(hair).png({ compressionLevel: 9 }).toBuffer()).setMimeType('image/png'));
for (const m of root.listMeshes()) for (const p of m.listPrimitives()) p.setMaterial(m.getName().startsWith('tack') ? saddle : m.getName().startsWith('mane') ? strands : skin);

for (const clip of root.listAnimations()) {
	for (const c of clip.listChannels()) {
		const s = c.getSampler();
		if (c.getTargetPath() === 'scale') {
			c.dispose();
			s.dispose();
			continue;
		}
		const [input, output] = [s.getInput(), s.getOutput()];
		const turn = c.getTargetPath() === 'rotation';
		const value = (i) => output.getElement(i, []);
		const all = input.getCount();
		const first = value(0);
		const moves = Array.from({ length: all }, (_, i) => value(i)).some((v) => v.some((e, k) => Math.abs(e - first[k]) > 4e-4));
		const at = input.getArray();
		const keys = moves ? [] : [0];
		for (let i = 0; moves && i < all; i++) if (!keys.length || i === all - 1 || at[i] - at[keys.at(-1)] > 1 / KEYS_PER_SECOND - 1e-3) keys.push(i);
		const values = keys.flatMap(value);
		s.setInput(accessor('SCALAR', Float32Array.from(keys, (k) => at[k])));
		s.setOutput(turn ? accessor('VEC4', Int16Array.from(values, (v) => Math.round(v * 32767)), true) : accessor('VEC3', Float32Array.from(values)));
	}
	console.log(clip.getName(), Math.max(...clip.listSamplers().map((s) => s.getInput().getMax([])[0])).toFixed(2), 's');
}
// One set of times for all that share it.
const times = new Map();
for (const clip of root.listAnimations())
	for (const s of clip.listSamplers()) {
		const id = s.getInput().getArray().join();
		if (!times.has(id)) times.set(id, s.getInput());
		s.setInput(times.get(id));
	}
await doc.transform(prune({ keepLeaves: true }));
await new NodeIO().write(OUT, doc);
rmSync(work, { recursive: true });
console.log(execFileSync(process.execPath, [join(here, 'horse-bones.mjs'), OUT], { encoding: 'utf8' }));
for (const n of root.listNodes()) if (n.getMesh()) console.log(n.getName(), n.getMesh().listPrimitives()[0].getIndices().getCount() / 3, 'triangles', n.getSkin()?.listJoints().length, 'bones');
console.log(`${OUT}: ${(statSync(OUT).size / 1024).toFixed(0)} KB`);
