// Cuts the MetaHuman down to a PlayStation character: one skeleton, one 1024x512
// texture page, and three meshes on them: `arms` and `legs` for the player's own
// view, `body` for everyone else. Bones keep their names and rest, so its clips play.
import { mkdirSync, statSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { prune } from '@gltf-transform/functions';
import { MeshoptDecoder } from 'meshoptimizer/decoder';
import { MeshoptSimplifier } from 'meshoptimizer/simplifier';
import sharp from 'sharp';

const here = import.meta.dirname;
const SOURCE = process.argv[2] ?? join(here, 'source/rentearth-lucky/character.glb');
const OUT = process.env.OUT ?? join(here, '../public/models/character.glb');
const MAPS = join(here, '../../../rentearth/source/metahuman/lucky/Maps');
const PAGE = [1024, 512];
/** How dark a crease is drawn: hands fill the screen, and a face shows every blotch. */
const CREASE = { hand: 1.5, body: 0.6, face: 0.35 };
/** Shaded skin loses red last. */
const SKIN = [0.7, 1.15, 1.15];
const TRIANGLES = { hand: 1100, forearm: 300, body: 1500, legs: 500, feet: 400, face: 1700, skull: 900 };
/** How far above the elbow the first-person arm is cut, in metres. */
const SLEEVE = 0.12;
const KEYS_PER_SECOND = 12;
const BROW = [88, 54, 42];
/** The part of the head's picture the face is in, which gets a cell of its own. */
const FACE = { u: [0.27, 0.73], v: [0.17, 0.76] };
/** Centimetres a bone may slide in a clip and still count as fixed to its parent. */
const STILL = 0.5;
const KEPT = new RegExp(
	'^(pelvis|spine_0[1-5]|neck_0[12]|head|(clavicle|upperarm|lowerarm|hand|thigh|calf|foot|ball|' +
		'(index|middle|ring|pinky)_(metacarpal|0[1-3])|thumb_0[1-3])_[lr]|lowerarm_twist_0[12]_[lr])$',
);

await Promise.all([MeshoptDecoder.ready, MeshoptSimplifier.ready]);
const io = new NodeIO().registerExtensions(ALL_EXTENSIONS).registerDependencies({ 'meshopt.decoder': MeshoptDecoder });
const doc = await io.read(SOURCE);
const root = doc.getRoot();
const buffer = root.listBuffers()[0];
const accessor = (type, array, normalized = false) =>
	doc.createAccessor().setType(type).setArray(array).setNormalized(normalized).setBuffer(buffer);

const source = root.listSkins()[0];
const joints = source.listJoints();
const parent = new Map(root.listNodes().flatMap((n) => n.listChildren().map((c) => [c, n])));
const bones = [];
(function walk(n) {
	if (KEPT.test(n.getName())) bones.push(n);
	n.listChildren().forEach(walk);
})(parent.get(joints[0]));
for (const b of bones.slice(1)) if (!bones.includes(parent.get(b))) throw new Error(`${b.getName()} hangs from a bone that is cut`);

/** A column-major a * b. */
const times = (a, b) => Array.from({ length: 16 }, (_, i) => [0, 1, 2, 3].reduce((sum, k) => sum + a[k * 4 + (i % 4)] * b[(i & ~3) + k], 0));
/** A bone's inverse bind. The source weights some only through their twist bones, so theirs comes from a child. */
function bindOf(n) {
	const i = joints.indexOf(n);
	if (i >= 0) return source.getInverseBindMatrices().getElement(i, []);
	for (const c of n.listChildren()) {
		const b = bindOf(c);
		if (b) return times(c.getMatrix(), b);
	}
	return null;
}
const binds = bones.map(bindOf);
const boneOf = joints.map((j) => {
	let n = j;
	while (n && !bones.includes(n)) n = parent.get(n);
	return Math.max(0, bones.indexOf(n));
});
const slot = (name) => bones.findIndex((b) => b.getName() === name);

/** The inverse of a matrix that only turns, scales evenly and shifts. */
function undo(m) {
	const k = m[0] ** 2 + m[1] ** 2 + m[2] ** 2;
	const turn = [0, 4, 8, 0, 1, 5, 9, 0, 2, 6, 10, 0].map((from, i) => (i % 4 === 3 ? 0 : m[from] / k));
	return [...turn, ...[0, 1, 2].map((r) => -(turn[r] * m[12] + turn[r + 4] * m[13] + turn[r + 8] * m[14])), 1];
}

/** Where a mesh hung from a bone sits in the body's space. */
function hung(node) {
	let m = node.getMatrix();
	let n = parent.get(node);
	for (; !joints.includes(n); n = parent.get(n)) m = times(n.getMatrix(), m);
	return times(undo(source.getInverseBindMatrices().getElement(joints.indexOf(n), [])), m);
}

/** A primitive's vertices in the body's space, each on at most four kept bones, and its picture. */
function read(prim) {
	// Each mesh was packed to its own scale, which only its skin's binds know.
	const node = root.listNodes().find((n) => n.getMesh()?.listPrimitives().includes(prim));
	const own = node.getSkin();
	const at = own?.listJoints().indexOf(joints[0]);
	const shift = own ? times(undo(source.getInverseBindMatrices().getElement(0, [])), own.getInverseBindMatrices().getElement(at, [])) : hung(node);

	const get = (name) => prim.getAttribute(name);
	const count = get('POSITION').getCount();
	const out = { index: Uint32Array.from(prim.getIndices().getArray()), position: new Float32Array(count * 3), normal: new Float32Array(count * 3), uv: [], on: [] };
	const base = get('TEXCOORD_0').getMin([]).map((_, k) => {
		let lo = Infinity;
		for (let i = 0; i < count; i++) lo = Math.min(lo, get('TEXCOORD_0').getElement(i, [])[k]);
		return Math.floor(lo);
	});
	console.log(prim.getMaterial().getName(), 'scale', shift[0].toFixed(3), 'shift', shift.slice(12, 15).map((v) => v.toFixed(3)).join(' '));
	for (let i = 0; i < count; i++) {
		const p = get('POSITION').getElement(i, []);
		out.position.set([0, 1, 2].map((k) => shift[k] * p[0] + shift[k + 4] * p[1] + shift[k + 8] * p[2] + shift[k + 12]), i * 3);
		out.normal.set(get('NORMAL').getElement(i, []), i * 3);
		out.uv.push(get('TEXCOORD_0').getElement(i, []).map((v, k) => v - base[k]));
		const own = new Map();
		if (!get('JOINTS_0')) {
			out.on.push([]);
			continue;
		}
		const w = get('WEIGHTS_0').getElement(i, []);
		get('JOINTS_0').getElement(i, []).forEach((j, k) => w[k] && own.set(boneOf[j], (own.get(boneOf[j]) ?? 0) + w[k]));
		const best = [...own].sort((a, b) => b[1] - a[1]).slice(0, 4);
		const sum = best.reduce((a, b) => a + b[1], 0);
		out.on.push(best.map(([b, v]) => [b, v / sum]));
	}
	out.image = Buffer.from(prim.getMaterial().getBaseColorTexture().getImage());
	return out;
}

const prims = root.listMeshes().flatMap((m) => m.listPrimitives());
const find = (material) => prims.filter((p) => p.getMaterial().getName().startsWith(material)).map(read);
const [skin] = find('body_shader');
const [head] = find('head_LOD1');
// The source has one eyeball, and a film over both eyes with the same picture squashed onto it.
const [ball] = find('eyeLeft');
const flip = (list) => list.map((v, i) => (i % 3 ? v : -v));
const eyes = [ball, { ...ball, position: flip(ball.position), normal: flip(ball.normal), index: Uint32Array.from(ball.index, (_, i) => ball.index[i - (i % 3) + 2 - (i % 3)]) }];
const [brows] = find('hair_eyebrows');
const [lashes] = find('hair_eyelashes');

const shrink = (part, index, triangles) => MeshoptSimplifier.simplify(index, part.position, 3, triangles * 3, 1)[0];

/** One arm's triangles, from a little above the elbow down. */
function armOf(part, s) {
	const keep = new Set();
	const bind = undo(binds[slot(`lowerarm_${s}`)]);
	const at = bind.slice(12, 15);
	// The skeleton is in centimetres.
	const reach = SLEEVE * 100 * Math.hypot(...bind.slice(0, 3));
	const below = new Set(bones.map((b, i) => [b.getName(), i]).filter(([n]) => n.endsWith(`_${s}`) && /^(lowerarm|hand|thumb|index|middle|ring|pinky)/.test(n)).map(([, i]) => i));
	part.on.forEach((on, i) => {
		const near = Math.hypot(...at.map((v, a) => part.position[i * 3 + a] - v)) < reach;
		if (below.has(on[0][0]) || (near && on[0][0] === slot(`upperarm_${s}`))) keep.add(i);
	});
	const out = [];
	for (let i = 0; i < part.index.length; i += 3) {
		const t = part.index.subarray(i, i + 3);
		if (t.every((v) => keep.has(v))) out.push(...t);
	}
	return Uint32Array.from(out);
}

const cells = [];
/**
 * Draws the part of a picture these triangles use into a rectangle of the page. Creases and nails are only in the
 * normal map, which the game has no use for, so they are shaded into the colour here.
 */
async function paint(part, index, [x, y, w, h], maps, crease = 0, dots = []) {
	const image = maps ? sharp(join(MAPS, `${maps}_Basecolor.png`)) : sharp(part.image);
	const { width, height } = await image.metadata();
	const lo = [1, 1];
	const hi = [0, 0];
	for (const i of index) part.uv[i].forEach((v, k) => ((lo[k] = Math.max(0, Math.min(lo[k], v))), (hi[k] = Math.min(1, Math.max(hi[k], v)))));
	const crop = async (picture, scale) => {
		const size = await picture.metadata();
		const left = Math.floor(lo[0] * size.width);
		const top = Math.floor(lo[1] * size.height);
		const box = { left, top, width: Math.max(1, Math.min(size.width, Math.ceil(hi[0] * size.width)) - left), height: Math.max(1, Math.min(size.height, Math.ceil(hi[1] * size.height)) - top) };
		return { box, data: await picture.extract(box).resize(w * scale, h * scale, { fit: 'fill' }).removeAlpha().raw().toBuffer() };
	};
	const { box, data } = await crop(image, 2);
	const [W, H] = [w * 2, h * 2];
	if (maps) {
		const { data: n } = await crop(sharp(join(MAPS, `${maps}_Normal.png`)), 2);
		const at = (px, py, c) => n[(Math.min(H - 1, Math.max(0, py)) * W + Math.min(W - 1, Math.max(0, px))) * 3 + c] / 127.5 - 1;
		for (let py = 0; py < H; py++)
			for (let px = 0; px < W; px++) {
				// Normals leaning together mark a crease; leaning apart, a ridge.
				const open = at(px + 1, py, 0) - at(px - 1, py, 0) + at(px, py + 1, 1) - at(px, py - 1, 1);
				const shade = Math.min(1.15, Math.max(0.4, 1 + open * crease));
				for (let c = 0; c < 3; c++) data[(py * W + px) * 3 + c] = Math.min(255, data[(py * W + px) * 3 + c] * shade ** SKIN[c]);
			}
	}
	for (const { uv, size, amount, colour } of dots) {
		const [cx, cy] = [((uv[0] * width - box.left) / box.width) * W, ((uv[1] * height - box.top) / box.height) * H];
		const reach = [(size * width * W) / box.width, (size * height * H) / box.height];
		for (let py = Math.max(0, Math.floor(cy - reach[1])); py <= Math.min(H - 1, cy + reach[1]); py++)
			for (let px = Math.max(0, Math.floor(cx - reach[0])); px <= Math.min(W - 1, cx + reach[0]); px++) {
				const k = Math.min(1, amount) * Math.max(0, 1 - Math.hypot((px + 0.5 - cx) / reach[0], (py + 0.5 - cy) / reach[1]));
				for (let c = 0; c < 3; c++) data[(py * W + px) * 3 + c] += (colour[c] - data[(py * W + px) * 3 + c]) * k;
			}
	}
	cells.push({ x, y, w, h, data: await sharp(data, { raw: { width: W, height: H, channels: 3 } }).resize(w, h).ensureAlpha().raw().toBuffer() });
	const into = (t, size, from, span, start, texels, whole) => (start + 0.5 + Math.min(1, Math.max(0, (t * size - from) / span)) * (texels - 1)) / whole;
	return ([u, v]) => [into(u, width, box.left, box.width, x, w, PAGE[0]), into(v, height, box.top, box.height, y, h, PAGE[1])];
}

const material = doc.createMaterial('page');
function mesh(name, parts) {
	const out = { p: [], n: [], uv: [], j: [], w: [], index: [] };
	for (const { part, index, to } of parts) {
		const seen = new Map();
		for (const v of index) {
			if (!seen.has(v)) {
				seen.set(v, out.p.length / 3);
				out.p.push(...part.position.subarray(v * 3, v * 3 + 3));
				out.n.push(...part.normal.subarray(v * 3, v * 3 + 3));
				out.uv.push(...to(part.uv[v]));
				for (let k = 0; k < 4; k++) {
					const [bone, weight] = part.on[v][k] ?? [0, 0];
					out.j.push(bone);
					out.w.push(weight);
				}
			}
			out.index.push(seen.get(v));
		}
	}
	const prim = doc
		.createPrimitive()
		.setIndices(accessor('SCALAR', Uint16Array.from(out.index)))
		.setAttribute('POSITION', accessor('VEC3', Float32Array.from(out.p)))
		.setAttribute('NORMAL', accessor('VEC3', Float32Array.from(out.n)))
		.setAttribute('TEXCOORD_0', accessor('VEC2', Float32Array.from(out.uv)))
		.setAttribute('JOINTS_0', accessor('VEC4', Uint8Array.from(out.j)))
		.setAttribute('WEIGHTS_0', accessor('VEC4', Float32Array.from(out.w)))
		.setMaterial(material);
	console.log(`${name}: ${out.index.length / 3} triangles, ${out.p.length / 3} vertices`);
	return doc.createNode(name).setMesh(doc.createMesh(name).addPrimitive(prim));
}

const corner = (part, i) => Array.from(part.position.subarray(i * 3, i * 3 + 3));
const gap = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);

/** Where on the head's picture strands stand, as dots to draw there. */
function roots(card, reach, size, amount, colour) {
	const faces = head.on.map(() => []);
	for (let i = 0; i < head.index.length; i += 3) for (let k = 0; k < 3; k++) faces[head.index[i + k]].push(i);
	const spots = head.on.map((_, i) => corner(head, i));
	const out = [];
	for (let i = 0; i < card.on.length; i++) {
		const p = corner(card, i);
		const near = spots.map((q, k) => [gap(p, q), k]).filter(([far]) => far < 0.75 * CM).sort((a, b) => a[0] - b[0]).slice(0, 4);
		let best = null;
		for (const f of new Set(near.flatMap(([, k]) => faces[k]))) {
			const v = [0, 1, 2].map((k) => head.index[f + k]);
			const [a, b, c] = v.map((k) => spots[k]);
			const [e, g, d] = [b, c, p].map((q) => q.map((t, k) => t - a[k]));
			const dot = (m, n) => m[0] * n[0] + m[1] * n[1] + m[2] * n[2];
			const [ee, eg, gg, de, dg] = [dot(e, e), dot(e, g), dot(g, g), dot(d, e), dot(d, g)];
			const whole = ee * gg - eg * eg;
			let share = [(gg * de - eg * dg) / whole, (ee * dg - eg * de) / whole];
			share = [1 - share[0] - share[1], ...share].map((t) => Math.max(0, t));
			const sum = share.reduce((t, u) => t + u);
			share = share.map((t) => t / sum);
			const far = gap(p, [0, 1, 2].map((k) => a[k] * share[0] + b[k] * share[1] + c[k] * share[2]));
			if (far < (best?.far ?? reach * CM)) best = { far, uv: [0, 1].map((k) => v.reduce((t, w, n) => t + head.uv[w][k] * share[n], 0)) };
		}
		if (best) out.push({ p, uv: best.uv, size, amount, colour });
	}
	return out;
}

/** Whether a spot by the eyes is under the middle of the nearer one. */
function underEye(p) {
	const spot = (name) => undo(binds[slot(name)]).slice(12, 15);
	const rise = spot('head').map((v, k) => v - spot('pelvis')[k]);
	const near = eyes.map(middleOf).sort((a, b) => gap(a, p) - gap(b, p))[0];
	return p.reduce((sum, v, k) => sum + (v - near[k]) * rise[k], 0) < 0;
}

const middleOf = (part) => [0, 1, 2].map((k) => part.on.reduce((sum, _, i) => sum + part.position[i * 3 + k], 0) / part.on.length);
/** A centimetre in the body's space, from eyes 6.2 cm apart. */
const CM = Math.hypot(...middleOf(eyes[0]).map((v, k) => v - middleOf(eyes[1])[k])) / 6.2;

const arms = ['l', 'r'].map((s) => {
	// Fingers fill the screen and a forearm hardly shows, so each gets its own budget; the seam between them is kept.
	const all = armOf(skin, s);
	const isHand = (v) => !/arm/.test(bones[skin.on[v][0][0]].getName());
	const split = [[], []];
	for (let i = 0; i < all.length; i += 3) split[[0, 1, 2].some((k) => isHand(all[i + k])) ? 0 : 1].push(...all.subarray(i, i + 3));
	const cut = (index, n) => MeshoptSimplifier.simplify(Uint32Array.from(index), skin.position, 3, n * 3, 1, ['LockBorder'])[0];
	return { hand: cut(split[0], TRIANGLES.hand), forearm: cut(split[1], TRIANGLES.forearm) };
});
const torso = shrink(skin, skin.index, TRIANGLES.body);
/** What looking down shows: no head, no arms, and nothing of the chest the eyes would be inside. */
const LOWER = /^(pelvis|spine_0[1-2]|(thigh|calf|foot|ball)_[lr])$/;
const lower = skin.on.map((on) => LOWER.test(bones[on[0][0]].getName()));
const below = [];
for (let i = 0; i < skin.index.length; i += 3) if ([0, 1, 2].every((k) => lower[skin.index[i + k]])) below.push(...skin.index.subarray(i, i + 3));
const FOOT = new Set(['foot_l', 'foot_r', 'ball_l', 'ball_r'].map(slot));
const halves = [[], []];
for (let i = 0; i < below.length; i += 3) halves[[0, 1, 2].some((k) => FOOT.has(skin.on[below[i + k]][0][0])) ? 1 : 0].push(...below.slice(i, i + 3));
const [legs, feet] = halves.map((index, i) => MeshoptSimplifier.simplify(Uint32Array.from(index), skin.position, 3, [TRIANGLES.legs, TRIANGLES.feet][i] * 3, 1, ['LockBorder'])[0]);
/** Closes the cut at the waist, which is seen from above. */
function lid(index) {
	const key = (v) => skin.position.subarray(v * 3, v * 3 + 3).join();
	const edges = new Map();
	for (let i = 0; i < index.length; i += 3)
		for (const [a, b] of [[0, 1], [1, 2], [2, 0]].map((e) => e.map((k) => index[i + k]))) edges.set(`${key(a)}|${key(b)}`, [a, b]);
	const rim = [...edges].filter(([k]) => !edges.has(k.split('|').reverse().join('|'))).map(([, e]) => e).filter(([a]) => /spine/.test(bones[skin.on[a][0][0]].getName()));
	const hub = rim[0][0];
	return Uint32Array.from(rim.filter((e) => !e.includes(hub)).flatMap(([a, b]) => [b, a, hub]));
}
const sides = [[], []];
for (let i = 0; i < head.index.length; i += 3) {
	const t = head.index.subarray(i, i + 3);
	const inside = [FACE.u, FACE.v].every(([lo, hi], k) => t.every((v) => head.uv[v][k] > lo && head.uv[v][k] < hi));
	sides[inside ? 0 : 1].push(...t);
}
const [face, skull] = sides.map((index, i) => MeshoptSimplifier.simplify(Uint32Array.from(index), head.position, 3, [TRIANGLES.face, TRIANGLES.skull][i] * 3, 1, ['LockBorder'])[0]);
/** Triangles split into the pieces their picture is laid out in, largest first. */
function islands(index) {
	const up = new Map();
	const top = (v) => {
		while (up.has(v)) v = up.get(v);
		return v;
	};
	for (let i = 0; i < index.length; i += 3)
		for (const k of [1, 2]) {
			const [a, b] = [top(index[i]), top(index[i + k])];
			if (a !== b) up.set(a, b);
		}
	const out = new Map();
	for (let i = 0; i < index.length; i += 3) {
		const id = top(index[i]);
		if (!out.has(id)) out.set(id, []);
		out.get(id).push(index[i], index[i + 1], index[i + 2]);
	}
	return [...out.values()].sort((a, b) => b.length - a.length);
}

/** A hand's parts: its back and fingers, its palm and the sliver between lie far apart in the body's picture. */
async function handParts(index, x) {
	const spots = [[x, 0, 128, 116], [x, 116, 128, 108], [x, 224, 96, 32]];
	const found = islands(index);
	if (found.length > spots.length) throw new Error(`a hand came in ${found.length} pieces, with room for ${spots.length}`);
	return Promise.all(found.map(async (piece, i) => ({ part: skin, index: piece, to: await paint(skin, piece, spots[i], 'Body', CREASE.hand) })));
}

const toBody = await paint(skin, torso, [256, 256, 256, 192], 'Body', CREASE.body);
/** A spot on the page in the shirt: the greyest of the chest. */
const cloth = await sharp(join(MAPS, 'Body_Basecolor.png')).resize(512, 512).removeAlpha().raw().toBuffer();
const shirt = toBody(
	skin.uv
		.filter((_, i) => /spine_0[34]/.test(bones[skin.on[i][0][0]].getName()))
		.map((uv) => {
			const p = (Math.min(511, Math.floor(uv[1] * 512)) * 512 + Math.min(511, Math.floor(uv[0] * 512))) * 3;
			return { uv, tint: Math.max(...cloth.subarray(p, p + 3)) - Math.min(...cloth.subarray(p, p + 3)) };
		})
		.sort((a, b) => a.tint - b.tint)[0].uv,
);
// Only the front of an eye is ever seen.
const pupil = eyes[0].index.filter((_, i) => [0, 1, 2].every((k) => eyes[0].uv[eyes[0].index[i - (i % 3) + k]].every((t) => t > 0.2 && t < 0.8)));
const toEye = await paint(eyes[0], pupil, [256, 448, 64, 64], null, 0, [
	// The lid's shadow, a darker rim to the iris, the pupil and a glint.
	{ uv: [0.5, 0.18], size: 0.36, amount: 0.75, colour: [70, 42, 38] },
	{ uv: [0.5, 0.5], size: 0.2, amount: 0.6, colour: [52, 50, 28] },
	{ uv: [0.5, 0.5], size: 0.075, amount: 2, colour: [8, 8, 8] },
	{ uv: [0.545, 0.45], size: 0.03, amount: 2, colour: [235, 235, 235] },
]);
const dots = [
	...roots(brows, 0.4, 0.0035, 0.018, BROW),
	...roots(lashes, 0.13, 0.006, 0.5, [30, 18, 18]).map((dot) => (underEye(dot.p) ? { ...dot, size: 0.004, amount: 0.12 } : dot)),
];
const made = [
	mesh('arms', [
		...(await handParts(arms[0].hand, 0)),
		...(await handParts(arms[1].hand, 128)),
		{ part: skin, index: arms[0].forearm, to: await paint(skin, arms[0].forearm, [256, 0, 128, 128], 'Body', CREASE.hand) },
		{ part: skin, index: arms[1].forearm, to: await paint(skin, arms[1].forearm, [384, 0, 128, 128], 'Body', CREASE.hand) },
	]),
	mesh('body', [
		{ part: skin, index: torso, to: toBody },
		{ part: head, index: face, to: await paint(head, face, [0, 256, 256, 256], 'Head', CREASE.face, dots) },
		{ part: head, index: skull, to: await paint(head, skull, [512, 256, 256, 256], 'Head', CREASE.face, dots) },
		...eyes.map((part) => ({ part, index: part.index, to: toEye })),
	]),
	mesh('legs', [
		{ part: skin, index: legs, to: toBody },
		{ part: skin, index: feet, to: toBody },
		// The lid is the shirt's colour all over.
		{ part: skin, index: lid(legs), to: () => shirt },
	]),
	mesh('outline', [[skin, 700], [head, 260]].map(([part, n]) => ({ part, index: shrink(part, Uint32Array.from(part.index), Math.min(n, part.index.length / 3)), to: () => [0, 0] }))),
];
const pixels = Buffer.alloc(PAGE[0] * PAGE[1] * 4, 255);
for (const { x, y, w, h, data } of cells) for (let row = 0; row < h; row++) data.copy(pixels, ((y + row) * PAGE[0] + x) * 4, row * w * 4, (row + 1) * w * 4);
const page = await sharp(pixels, { raw: { width: PAGE[0], height: PAGE[1], channels: 4 } }).png({ compressionLevel: 9 }).toBuffer();
material.setBaseColorTexture(doc.createTexture('page').setImage(page).setMimeType('image/png'));

const inverse = Float32Array.from(binds.flat());
const rig = doc.createSkin('rig').setInverseBindMatrices(accessor('MAT4', inverse));
bones.forEach((b) => rig.addJoint(b));

const scene = root.listScenes()[0];
const stay = new Set([...bones, ...made, parent.get(bones[0])]);
for (const n of root.listNodes()) if (!stay.has(n)) n.dispose();
for (const s of root.listSkins()) if (s !== rig) s.dispose();
made.forEach((n) => scene.addChild(n.setSkin(rig)));

const live = new Set(root.listNodes());
for (const clip of root.listAnimations()) {
	const inputs = new Map();
	for (const c of clip.listChannels()) {
		const node = c.getTargetNode();
		const s = c.getSampler();
		const turn = c.getTargetPath() === 'rotation';
		const rest = turn ? null : node?.getTranslation();
		const all = s.getInput().getCount();
		const value = (i) => s.getOutput().getElement(i, []);
		const still = rest && Array.from({ length: all }, (_, i) => value(i)).every((v) => Math.hypot(...v.map((e, k) => e - rest[k])) < STILL);
		if (!node || !live.has(node) || still) {
			c.dispose();
			s.dispose();
			continue;
		}
		const at = s.getInput().getArray();
		const keys = [];
		for (let i = 0; i < all; i++) if (!keys.length || i === all - 1 || at[i] - at[keys.at(-1)] > 1 / KEYS_PER_SECOND - 1e-3) keys.push(i);
		const values = keys.flatMap(value);
		const id = keys.map((k) => at[k].toFixed(4)).join();
		if (!inputs.has(id)) inputs.set(id, accessor('SCALAR', Float32Array.from(keys, (k) => at[k])));
		s.setInput(inputs.get(id));
		s.setOutput(turn ? accessor('VEC4', Int16Array.from(values, (v) => Math.round(v * 32767)), true) : accessor('VEC3', Float32Array.from(values)));
	}
}
for (const clip of root.listAnimations()) {
	const used = new Set(clip.listChannels().map((c) => c.getSampler()));
	for (const s of clip.listSamplers()) if (!used.has(s)) s.dispose();
}
for (const e of root.listExtensionsUsed()) e.dispose();
await doc.transform(prune({ keepLeaves: true }));
mkdirSync(dirname(OUT), { recursive: true });
await io.write(OUT, doc);
console.log(`${bones.length} bones, ${root.listAnimations().length} clips, ${statSync(OUT).size} bytes`);
