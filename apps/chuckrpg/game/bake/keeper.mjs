// Cuts rentearth's technician, in his soldier's gear, down to one mesh on one page: who keeps the soul realm.
// His bones are longer than the others', so he has a rig and an idle of his own.
import { statSync } from 'node:fs';
import { join } from 'node:path';
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { prune } from '@gltf-transform/functions';
import { MeshoptSimplifier } from 'meshoptimizer/simplifier';
import sharp from 'sharp';

const here = import.meta.dirname;
const SOURCE = process.argv[2] ?? join(here, '../../../rentearth/game/assets/models/rentearth-technician');
const OUT = join(here, '../public/models/keeper.glb');
const PAGE = 1024;
const CLIP = 'relaxed_idle';
const KEYS_PER_SECOND = 10;
const FACE_TRIANGLES = 3000;
const HELMET_TRIANGLES = 4000;
const BEARD = [52, 38, 29];
/** The gear is nearly black, and the realm is dim. */
const LIFT = { gain: 1.5, add: 14 };
/** Anything paler would be the brightest there: the strap under his chin looked like teeth. */
const PALEST = { gear: 92, Helmet: 48 };
/** Strands are thinner than a texel of this page. */
const THICKER = 2.4;
/** Where each picture goes: left, top, width, height. */
const CELLS = {
	set_2: [0, 0, 256, 256], set_3: [256, 0, 256, 256], set_4: [512, 0, 256, 256], set_6: [768, 0, 256, 256],
	set_1: [0, 256, 256, 256], set_5: [256, 256, 256, 256], set_7: [512, 256, 256, 256], Helmet: [768, 256, 256, 256],
	head: [0, 512, 512, 512], beard: [512, 512, 512, 256], mustache: [512, 768, 256, 128], eyebrows: [512, 896, 256, 128], eye: [768, 768, 64, 64],
};
const KEPT = new RegExp('^(pelvis|spine_0[1-5]|neck_0[12]|head|(clavicle|upperarm|lowerarm|hand|thigh|calf|foot|ball|(index|middle|ring|pinky)_(metacarpal|0[1-3])|thumb_0[1-3])_[lr]|lowerarm_twist_0[12]_[lr])$');

await MeshoptSimplifier.ready;
const io = new NodeIO().registerExtensions(ALL_EXTENSIONS);
const doc = await io.read(join(SOURCE, 'character.glb'));
const root = doc.getRoot();
const buffer = root.listBuffers()[0];
const accessor = (type, array, normalized = false) => doc.createAccessor().setType(type).setArray(array).setNormalized(normalized).setBuffer(buffer);

const skin = root.listSkins()[0];
const joints = skin.listJoints();
const named = new Map(joints.map((j, i) => [j.getName(), i]));
const parent = new Map(root.listNodes().flatMap((n) => n.listChildren().map((c) => [c, n])));
const bones = [];
(function walk(n) {
	if (KEPT.test(n.getName())) bones.push(n);
	n.listChildren().forEach(walk);
})(joints[named.get('pelvis')]);
for (const b of bones.slice(1)) if (!bones.includes(parent.get(b))) throw new Error(`${b.getName()} hangs from a bone that is cut`);

const times = (a, b) => Array.from({ length: 16 }, (_, i) => [0, 1, 2, 3].reduce((sum, k) => sum + a[k * 4 + (i % 4)] * b[(i & ~3) + k], 0));
/** The inverse of a matrix that only turns, scales evenly and shifts. */
function undo(m) {
	const k = m[0] ** 2 + m[1] ** 2 + m[2] ** 2;
	const turn = [0, 4, 8, 0, 1, 5, 9, 0, 2, 6, 10, 0].map((from, i) => (i % 4 === 3 ? 0 : m[from] / k));
	return [...turn, ...[0, 1, 2].map((r) => -(turn[r] * m[12] + turn[r + 4] * m[13] + turn[r + 8] * m[14])), 1];
}
const bindAt = (name) => skin.getInverseBindMatrices().getElement(named.get(name), []);
function bindOf(n) {
	if (named.has(n.getName())) return bindAt(n.getName());
	for (const c of n.listChildren()) {
		const b = bindOf(c);
		if (b) return times(c.getMatrix(), b);
	}
	return null;
}
/** The kept bone a bone of any of the files goes with. */
const onto = (name) => {
	let n = joints[named.get(name)];
	while (n && !bones.includes(n)) n = parent.get(n);
	return Math.max(0, bones.indexOf(n));
};
const HEAD = bones.findIndex((b) => b.getName() === 'head');

/** A primitive's vertices in the body's space, each on at most four kept bones. */
function read(file, node, prim) {
	const own = node.getSkin();
	const names = own?.listJoints().map((j) => j.getName());
	let shift;
	if (own) {
		const i = names.findIndex((n) => named.has(n));
		shift = times(undo(bindAt(names[i])), own.getInverseBindMatrices().getElement(i, []));
	} else shift = times(undo(bindAt('head')), node.getMatrix());
	const get = (name) => prim.getAttribute(name);
	const count = get('POSITION').getCount();
	const out = { index: Uint32Array.from(prim.getIndices().getArray()), position: new Float32Array(count * 3), normal: new Float32Array(count * 3), uv: [], on: [] };
	// The gear has helper bones the body does not; those go with what they hang from.
	const up = own && new Map(file.getRoot().listNodes().flatMap((j) => j.listChildren().map((c) => [c, j])));
	const known = (j) => (!j ? HEAD : named.has(j.getName()) ? onto(j.getName()) : known(up.get(j)));
	const to = own ? own.listJoints().map(known) : null;
	for (let i = 0; i < count; i++) {
		const p = get('POSITION').getElement(i, []);
		const n = get('NORMAL').getElement(i, []);
		const turned = [0, 1, 2].map((k) => shift[k] * n[0] + shift[k + 4] * n[1] + shift[k + 8] * n[2]);
		out.position.set([0, 1, 2].map((k) => shift[k] * p[0] + shift[k + 4] * p[1] + shift[k + 8] * p[2] + shift[k + 12]), i * 3);
		out.normal.set(turned.map((v) => v / (Math.hypot(...turned) || 1)), i * 3);
		out.uv.push(get('TEXCOORD_0').getElement(i, []));
		if (!to) {
			out.on.push([[HEAD, 1]]);
			continue;
		}
		const sums = new Map();
		const w = get('WEIGHTS_0').getElement(i, []);
		get('JOINTS_0').getElement(i, []).forEach((j, k) => w[k] && sums.set(to[j], (sums.get(to[j]) ?? 0) + w[k]));
		const best = [...sums].sort((a, b) => b[1] - a[1]).slice(0, 4);
		const sum = best.reduce((a, b) => a + b[1], 0);
		out.on.push(best.map(([b, v]) => [b, v / sum]));
	}
	out.image = Buffer.from(prim.getMaterial().getBaseColorTexture().getImage());
	out.material = prim.getMaterial().getName();
	return out;
}
const partsOf = (file, mesh) =>
	file.getRoot().listNodes().filter((n) => n.getMesh() && mesh.test(n.getMesh().getName())).flatMap((n) => n.getMesh().listPrimitives().map((p) => read(file, n, p)));

const own = partsOf(doc, /./);
const find = (material, n = 0) => own.filter((p) => p.material.startsWith(material))[n];
const gear = [];
for (const piece of ['head', 'torso', 'legs', 'feet', 'hands', 'back']) gear.push(...partsOf(await io.read(join(SOURCE, `gear/soldier_v1/${piece}.glb`)), /\.lod1$/));
const simpler = (part, triangles) => ({ ...part, index: MeshoptSimplifier.simplify(part.index, part.position, 3, Math.min(part.index.length, triangles * 3), 1)[0] });

const pixels = Buffer.alloc(PAGE * PAGE * 4, 255);
const lay = ([x, y, w, h], data) => {
	for (let row = 0; row < h; row++) data.copy(pixels, ((y + row) * PAGE + x) * 4, row * w * 4, (row + 1) * w * 4);
};
const into = ([x, y, w, h]) => ([u, v]) => [(x + 0.5 + (u - Math.floor(u)) * (w - 1)) / PAGE, (y + 0.5 + (v - Math.floor(v)) * (h - 1)) / PAGE];
const picture = (image, [, , w, h]) => sharp(image).resize(w, h, { fit: 'fill' });

const placed = [];
const drawn = new Set();
for (const part of gear) {
	const cell = part.material.includes('Helmet') ? 'Helmet' : Object.keys(CELLS).find((k) => part.material.includes(k));
	if (!cell) throw new Error(`no room on the page for ${part.material}`);
	if (!drawn.has(cell)) {
		const data = await picture(part.image, CELLS[cell]).removeAlpha().linear(LIFT.gain, LIFT.add).ensureAlpha().raw().toBuffer();
		lay(CELLS[cell], data.map((v, i) => (i % 4 === 3 ? v : Math.min(v, PALEST[cell] ?? PALEST.gear))));
	}
	drawn.add(cell);
	placed.push({ part: cell === 'Helmet' ? simpler(part, HELMET_TRIANGLES) : part, to: into(CELLS[cell]) });
}

const head = find('head_LOD1');
const strands = [['beard', find('hair_beard', 1)], ['mustache', find('hair_mustache', 1)], ['eyebrows', find('hair_eyebrows', 1)]];
{
	// Under the strands the skin is dark, or it would shine through so few of them.
	const [, , w, h] = CELLS.head;
	const data = await picture(head.image, CELLS.head).ensureAlpha().raw().toBuffer();
	const cm = 1 / Math.hypot(...bindAt('head').slice(0, 3));
	const near = 0.9 * (cm > 0.1 ? cm : 1) * (Math.max(...head.position) > 50 ? 1 : 0.01);
	const thick = head.on.map((_, i) => {
		const p = head.position.subarray(i * 3, i * 3 + 3);
		const about = (part, far) => {
			let n = 0;
			for (let k = 0; k < part.position.length; k += 3) if (Math.hypot(part.position[k] - p[0], part.position[k + 1] - p[1], part.position[k + 2] - p[2]) < far) n++;
			return n;
		};
		return Math.min(1, (about(strands[0][1], near) + about(strands[1][1], near)) / 9) || Math.min(0.45, about(strands[2][1], near * 0.4) / 30);
	});
	const dark = new Uint8Array(w * h);
	for (let t = 0; t < head.index.length; t += 3) {
		const v = head.index.subarray(t, t + 3);
		if (!v.some((i) => thick[i])) continue;
		const c = Array.from(v, (i) => [head.uv[i][0] * w, head.uv[i][1] * h]);
		const area = (a, b, p) => (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
		const whole = area(...c);
		for (let y = Math.max(0, Math.floor(Math.min(...c.map((q) => q[1])))); y <= Math.min(h - 1, Math.max(...c.map((q) => q[1]))); y++)
			for (let x = Math.max(0, Math.floor(Math.min(...c.map((q) => q[0])))); x <= Math.min(w - 1, Math.max(...c.map((q) => q[0]))); x++) {
				const share = [area(c[1], c[2], [x + 0.5, y + 0.5]), area(c[2], c[0], [x + 0.5, y + 0.5]), area(c[0], c[1], [x + 0.5, y + 0.5])].map((a) => a / whole);
				if (dark[y * w + x] || share.some((a) => a < -0.02)) continue;
				dark[y * w + x] = 1;
				const k = 0.8 * Math.min(1, share.reduce((sum, a, i) => sum + a * thick[v[i]], 0));
				for (let i = 0; i < 3; i++) data[(y * w + x) * 4 + i] += (BEARD[i] - data[(y * w + x) * 4 + i]) * k;
			}
	}
	lay(CELLS.head, data);
	placed.push({ part: simpler(head, FACE_TRIANGLES), to: into(CELLS.head) });
}
for (const [name, part] of strands) {
	const [, , w, h] = CELLS[name];
	const alpha = await picture(await sharp(part.image).extractChannel(3).png().toBuffer(), CELLS[name]).extractChannel(0).raw().toBuffer();
	const data = Buffer.alloc(w * h * 4);
	for (let i = 0; i < w * h; i++) {
		const shade = 0.75 + 0.6 * (((i % w) * 7919) % 13) / 13;
		BEARD.forEach((v, c) => (data[i * 4 + c] = v * shade));
		data[i * 4 + 3] = Math.min(255, alpha[i] * THICKER);
	}
	lay(CELLS[name], data);
	placed.push({ part, to: into(CELLS[name]) });
}
const ball = find('eyeLeft');
lay(CELLS.eye, await picture(await sharp(ball.image).extract({ left: 220, top: 220, width: 584, height: 584 }).toBuffer(), CELLS.eye).ensureAlpha().raw().toBuffer());
const [ex, ey, ew, eh] = CELLS.eye;
const toEye = (uv) => [ex, ey].map((at, k) => (at + 0.5 + Math.min(1, Math.max(0, (uv[k] - 0.215) / 0.57)) * ([ew, eh][k] - 1)) / PAGE);
const flip = (list) => list.map((v, i) => (i % 3 ? v : -v));
placed.push({ part: ball, to: toEye }, { part: { ...ball, position: flip(ball.position), normal: flip(ball.normal), index: ball.index.map((_, i) => ball.index[i - (i % 3) + 2 - (i % 3)]) }, to: toEye });

const out = { p: [], n: [], uv: [], j: [], w: [], index: [] };
for (const { part, to } of placed) {
	const seen = new Map();
	for (const v of part.index) {
		if (!seen.has(v)) {
			seen.set(v, out.p.length / 3);
			out.p.push(...part.position.subarray(v * 3, v * 3 + 3));
			out.n.push(...Array.from(part.normal.subarray(v * 3, v * 3 + 3), (e) => Math.round(e * 127)), 0);
			out.uv.push(...to(part.uv[v]).map((e) => Math.round(e * 65535)));
			const shares = [0, 1, 2, 3].map((k) => part.on[v][k] ?? [0, 0]);
			const w = shares.map(([, s]) => Math.round(s * 255));
			w[0] += 255 - w.reduce((a, b) => a + b);
			out.j.push(...shares.map(([b]) => b));
			out.w.push(...w);
		}
		out.index.push(seen.get(v));
	}
}
const page = await sharp(pixels, { raw: { width: PAGE, height: PAGE, channels: 4 } }).png({ compressionLevel: 9, palette: false }).toBuffer();
const material = doc.createMaterial('page').setBaseColorTexture(doc.createTexture('page').setImage(page).setMimeType('image/png'));
const count = out.p.length / 3;
const prim = doc.createPrimitive()
	.setIndices(accessor('SCALAR', count < 65536 ? Uint16Array.from(out.index) : Uint32Array.from(out.index)))
	.setAttribute('POSITION', accessor('VEC3', Float32Array.from(out.p)))
	.setAttribute('NORMAL', accessor('VEC3', Int8Array.from(out.n.filter((_, i) => i % 4 < 3)), true))
	.setAttribute('TEXCOORD_0', accessor('VEC2', Uint16Array.from(out.uv), true))
	.setAttribute('JOINTS_0', accessor('VEC4', Uint8Array.from(out.j)))
	.setAttribute('WEIGHTS_0', accessor('VEC4', Uint8Array.from(out.w), true))
	.setMaterial(material);
const body = doc.createNode('body').setMesh(doc.createMesh('body').addPrimitive(prim));

const rig = doc.createSkin('rig').setInverseBindMatrices(accessor('MAT4', Float32Array.from(bones.map(bindOf).flat())));
bones.forEach((b) => rig.addJoint(b));
const above = [];
for (let n = parent.get(bones[0]); n; n = parent.get(n)) above.push(n);
const stay = new Set([...bones, ...above, body]);
for (const n of root.listNodes()) if (!stay.has(n)) n.dispose();
for (const s of root.listSkins()) if (s !== rig) s.dispose();
root.listScenes()[0].addChild(body.setSkin(rig));

for (const clip of root.listAnimations()) {
	if (clip.getName() !== CLIP) {
		for (const s of clip.listSamplers()) s.dispose();
		clip.dispose();
		continue;
	}
	clip.setName('idle');
	for (const c of clip.listChannels()) {
		const [node, s, path] = [c.getTargetNode(), c.getSampler(), c.getTargetPath()];
		if (!node || !bones.includes(node) || !(path === 'rotation' || (path === 'translation' && node === bones[0]))) {
			c.dispose();
			s.dispose();
			continue;
		}
		const at = s.getInput().getArray();
		const keys = [];
		for (let i = 0; i < at.length; i++) if (!keys.length || i === at.length - 1 || at[i] - at[keys.at(-1)] > 1 / KEYS_PER_SECOND - 1e-3) keys.push(i);
		const values = keys.flatMap((i) => s.getOutput().getElement(i, []));
		s.setInput(accessor('SCALAR', Float32Array.from(keys, (k) => at[k])));
		s.setOutput(path === 'rotation' ? accessor('VEC4', Int16Array.from(values, (v) => Math.round(v * 32767)), true) : accessor('VEC3', Float32Array.from(values)));
	}
	console.log(`idle: ${Math.max(...clip.listSamplers().map((s) => s.getInput().getArray().at(-1))).toFixed(1)} s`);
}
for (const e of root.listExtensionsUsed()) e.dispose();
await doc.transform(prune({ keepLeaves: true }));
await io.write(OUT, doc);
console.log(`${bones.length} bones, ${out.index.length / 3} triangles, ${count} vertices, page ${page.length}, ${statSync(OUT).size} bytes`);
