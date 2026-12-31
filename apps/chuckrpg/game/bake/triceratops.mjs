// Zacxophone's "Animated triceratops skeleton" (CC0, see public/CREDITS.txt) on its own rig, with fewer triangles, one
// picture and fewer keys. Needs Blender.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { NodeIO } from '@gltf-transform/core';
import { prune } from '@gltf-transform/functions';
import sharp from 'sharp';

const here = import.meta.dirname;
const FOLDER = process.argv[2];
const OUT = join(here, '../public/models/triceratops.glb');
const KEYS_PER_SECOND = 12;
/** The scan is nearly black, and would not be seen by torchlight. */
const LIFT = 0.45;

const work = mkdtempSync(join(tmpdir(), 'triceratops-'));
const [glb, colour, shade] = ['beast.glb', 'colour.png', 'shade.png'].map((f) => join(work, f));
// -Y: no script that came inside a file is run.
const said = execFileSync('blender', ['-Y', '-b', '--python-exit-code', '3', '-P', join(here, 'triceratops.py'), '--', join(FOLDER, 'source/Triceratops.fbx'), join(FOLDER, 'textures/default_Base_color.png'), join(FOLDER, 'textures/default_Mixed_AO.png'), glb, colour, shade], { encoding: 'utf8', maxBuffer: 1 << 26 });
console.log(said.split('\n').filter((l) => /^(FOOT|BAKED)/.test(l)).join('\n'));

const { data, info } = await sharp(colour).removeAlpha().raw().toBuffer({ resolveWithObject: true });
const dark = await sharp(shade).removeAlpha().raw().toBuffer();
for (let i = 0; i < data.length; i++) {
	const open = 0.35 + 0.65 * (dark[i - (i % 3)] / 255);
	data[i] = Math.min(255, 255 * (data[i] / 255) ** LIFT * open * [1, 0.97, 0.9][i % 3]);
}
const page = await sharp(data, { raw: info }).png({ palette: true, colours: 128, dither: 0.6 }).toBuffer();

const doc = await new NodeIO().read(glb);
const root = doc.getRoot();
const buffer = root.listBuffers()[0];
const accessor = (type, array, normalized = false) => doc.createAccessor().setType(type).setArray(array).setNormalized(normalized).setBuffer(buffer);
const material = doc.createMaterial('page').setBaseColorTexture(doc.createTexture('page').setImage(page).setMimeType('image/png'));
for (const m of root.listMeshes()) for (const p of m.listPrimitives()) p.setMaterial(material);

for (const clip of root.listAnimations()) {
	for (const c of clip.listChannels()) {
		const s = c.getSampler();
		const [input, output] = [s.getInput(), s.getOutput()];
		const turn = c.getTargetPath() === 'rotation';
		const value = (i) => output.getElement(i, []);
		const all = input.getCount();
		const first = value(0);
		const moves = Array.from({ length: all }, (_, i) => value(i)).some((v) => v.some((e, k) => Math.abs(e - first[k]) > (turn ? 4e-4 : 4e-4)));
		const at = input.getArray();
		const keys = moves ? [] : [0];
		for (let i = 0; moves && i < all; i++) if (!keys.length || i === all - 1 || at[i] - at[keys.at(-1)] > 1 / KEYS_PER_SECOND - 1e-3) keys.push(i);
		if (c.getTargetPath() === 'scale') {
			c.dispose();
			s.dispose();
			continue;
		}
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
for (const n of root.listNodes()) if (n.getMesh()) console.log(n.getName(), n.getMesh().listPrimitives()[0].getIndices().getCount() / 3, 'triangles', n.getMesh().listPrimitives()[0].getAttribute('POSITION').getCount(), 'corners', n.getSkin()?.listJoints().length, 'bones');
console.log(`${OUT}: ${(statSync(OUT).size / 1024).toFixed(0)} KB`);
