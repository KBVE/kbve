// Nestaeric's "Eurasian Robin" (CC BY 4.0, see public/CREDITS.txt) with a twentieth of its triangles, 64 of its 609 bones,
// one small picture and fewer keys. Needs Blender.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { NodeIO } from '@gltf-transform/core';
import { prune } from '@gltf-transform/functions';
import sharp from 'sharp';

const here = import.meta.dirname;
const FOLDER = process.argv[2];
const OUT = join(here, '../public/models/robin.glb');
const PICTURE = 256;
/** Wings beat fast, and fewer keys than this blur them into stillness. */
const [BEATS, KEYS_PER_SECOND] = [30, 12];
const FLIES = /^(rise|land|fly|glide)$/;

const work = mkdtempSync(join(tmpdir(), 'robin-'));
const glb = join(work, 'robin.glb');
execFileSync('unzip', ['-q', '-j', join(FOLDER, 'source/eurasian robin_free.zip'), 'eurasian robin_free.fbx', '-d', work]);
// -Y: no script that came inside a file is run.
const said = execFileSync('blender', ['--factory-startup', '-Y', '-b', '--python-exit-code', '3', '-P', join(here, 'robin.py'), '--', join(work, 'eurasian robin_free.fbx'), glb], { encoding: 'utf8', maxBuffer: 1 << 26 });
console.log(said.split('\n').filter((l) => /^(COAT|MOVES|BAKED)/.test(l)).join('\n'));

// Where nothing is painted takes the colour next to it, or black would creep in along the seams.
const { data, info } = await sharp(join(FOLDER, 'textures/UV1_eurasianrobin_color.png')).removeAlpha().toColourspace('srgb').raw().toBuffer({ resolveWithObject: true });
const step = info.width / PICTURE;
let sums = Array.from({ length: PICTURE * PICTURE }, (_, i) => {
	const sum = [0, 0, 0, 0];
	for (let y = 0; y < step; y++)
		for (let x = 0; x < step; x++) {
			const p = ((Math.floor(i / PICTURE) * step + y) * info.width + (i % PICTURE) * step + x) * 3;
			if (data[p] + data[p + 1] + data[p + 2] === 0) continue;
			for (let k = 0; k < 3; k++) sum[k] += data[p + k];
			sum[3]++;
		}
	return sum;
});
for (let pass = 0; pass < 8; pass++)
	sums = sums.map((s, i) => {
		if (s[3]) return s;
		const [x, y] = [i % PICTURE, Math.floor(i / PICTURE)];
		const sum = [0, 0, 0, 0];
		for (const [dx, dy] of [[-1, 0], [1, 0], [0, -1], [0, 1]]) {
			const n = x + dx >= 0 && x + dx < PICTURE && y + dy >= 0 && y + dy < PICTURE ? sums[i + dx + dy * PICTURE] : s;
			if (n[3]) for (let k = 0; k < 4; k++) sum[k] += k < 3 ? n[k] / n[3] : 1;
		}
		return sum;
	});
const page = await sharp(Buffer.from(sums.flatMap((s) => [0, 1, 2].map((k) => (s[3] ? Math.round(s[k] / s[3]) : 0)))), { raw: { width: PICTURE, height: PICTURE, channels: 3 } })
	.png({ palette: true, colours: 128, dither: 0.5 })
	.toBuffer();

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
		if (c.getTargetPath() === 'scale') {
			c.dispose();
			s.dispose();
			continue;
		}
		const value = (i) => output.getElement(i, []);
		const all = input.getCount();
		const first = value(0);
		const moves = Array.from({ length: all }, (_, i) => value(i)).some((v) => v.some((e, k) => Math.abs(e - first[k]) > (turn ? 2e-3 : 1e-4)));
		const at = input.getArray();
		const rate = FLIES.test(clip.getName()) ? BEATS : KEYS_PER_SECOND;
		const keys = moves ? [] : [0];
		for (let i = 0; moves && i < all; i++) if (!keys.length || i === all - 1 || at[i] - at[keys.at(-1)] > 1 / rate - 1e-3) keys.push(i);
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
