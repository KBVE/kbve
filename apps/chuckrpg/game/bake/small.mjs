// What Nestaeric's animals have in common once Blender is done with them: one small picture and fewer keys.
import { statSync } from 'node:fs';
import { NodeIO } from '@gltf-transform/core';
import { prune } from '@gltf-transform/functions';
import sharp from 'sharp';

/** A picture made `side` texels wide, as its values. Where nothing is painted takes the colour next to it, or black would creep in along the seams. */
export async function small(file, side) {
	const { data, info } = await sharp(file).removeAlpha().toColourspace('srgb').raw().toBuffer({ resolveWithObject: true });
	const step = info.width / side;
	let sums = Array.from({ length: side * side }, (_, i) => {
		const sum = [0, 0, 0, 0];
		for (let y = 0; y < step; y++)
			for (let x = 0; x < step; x++) {
				const p = ((Math.floor(i / side) * step + y) * info.width + (i % side) * step + x) * 3;
				if (data[p] + data[p + 1] + data[p + 2] === 0) continue;
				for (let k = 0; k < 3; k++) sum[k] += data[p + k];
				sum[3]++;
			}
		return sum;
	});
	for (let pass = 0; pass < 8; pass++)
		sums = sums.map((s, i) => {
			if (s[3]) return s;
			const [x, y] = [i % side, Math.floor(i / side)];
			const sum = [0, 0, 0, 0];
			for (const [dx, dy] of [[-1, 0], [1, 0], [0, -1], [0, 1]]) {
				const n = x + dx >= 0 && x + dx < side && y + dy >= 0 && y + dy < side ? sums[i + dx + dy * side] : s;
				if (n[3]) for (let k = 0; k < 4; k++) sum[k] += k < 3 ? n[k] / n[3] : 1;
			}
			return sum;
		});
	return sums.flatMap((s) => [0, 1, 2].map((k) => (s[3] ? Math.round(s[k] / s[3]) : 0)));
}

/** The same as a file. */
export const paged = (values, side) => sharp(Buffer.from(values), { raw: { width: side, height: side, channels: 3 } }).png({ palette: true, colours: 128, dither: 0.5 }).toBuffer();

/** Puts `page` on all of a model, with as many keys a second in each clip as `rates` says, and writes it. */
export async function pack(glb, page, rates, out) {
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
			const rate = rates(clip.getName());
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
	await new NodeIO().write(out, doc);
	for (const n of root.listNodes()) if (n.getMesh()) console.log(n.getName(), n.getMesh().listPrimitives()[0].getIndices().getCount() / 3, 'triangles', n.getMesh().listPrimitives()[0].getAttribute('POSITION').getCount(), 'corners', n.getSkin()?.listJoints().length, 'bones');
	console.log(`${out}: ${(statSync(out).size / 1024).toFixed(0)} KB`);
}
