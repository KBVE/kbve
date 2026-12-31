// Hair and beards of Unreal's MetaHuman library, as the cards its artists cut them into, each moved from the head it was combed on to
// ours: the two heads have their pictures laid out alike, so every spot of one is known on the other. Bake after armour.mjs, for hats.
// Needs Unreal 5.9 with that library, and macOS; HAIR_SOURCE names an export already made, to skip it.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS, EXTTextureWebP } from '@gltf-transform/extensions';
import { prune } from '@gltf-transform/functions';
import { MeshoptDecoder } from 'meshoptimizer/decoder';
import sharp from 'sharp';
import { apply, dot, meets, sub, times, undo, unit } from './matrix.mjs';

const here = import.meta.dirname;
const MODELS = join(here, '../public/models');
const OUT = process.env.OUT ?? join(MODELS, 'hair.glb');
const EDITOR = join(homedir(), 'Games/UE_5.9/Engine/Binaries/Mac/UnrealEditor.app/Contents/MacOS/UnrealEditor');

/** How far up and forward the library's grooms go to be rooted in its one head, in metres, for they were combed on people of several heights: measured, as where the cards of all of a kind come nearest to its skin. */
const WOMEN = [0.124, 0.003];
const MEN = [-0.012, 0.008];
const BEARDS = [-0.008, 0.001];
/** Each style: the library's groom, the most triangles its cards may have, of the details it comes in, and how it was combed. */
const STYLES = {
	bun: ['Hair_S_UpdoBuns', 7000, WOMEN],
	updo: ['Hair_S_Updo', 7000, WOMEN],
	braids: ['Hair_S_UpdoBraids', 7000, WOMEN],
	tail: ['Hair_S_LowPonytail', 7000, WOMEN],
	bob: ['Hair_S_BobLayered', 7000, WOMEN],
	long: ['Hair_L_Straight', 7000, WOMEN],
	shaggy: ['Hair_M_Layered', 7000, MEN],
	swept: ['Hair_S_SweptUp', 8000, MEN],
	cropped: ['Hair_S_Casual', 7000, MEN],
	curly: ['Beard_M_Curly', 3000, BEARDS],
	full: ['Beard_L_Full', 4000, BEARDS],
	goatee: ['Goatee_M_Pointed', 2500, BEARDS],
	moustache: ['Mustache_L_Full', 1500, BEARDS],
};
const only = process.env.ONLY?.split(',');
/** What is worn on the head with hair under it; under a helm or a coif there is none to see. */
const HATS = ['bycocket', 'ranger-hood', 'hooded-cloak'];
/** How far inside a hat hair must lie to be left there, in metres. */
const INSIDE = 0.004;
const SIDE = 512;
/** Hair this far below the middle of the head goes with the neck and back it lies on, in metres. */
const FALLS = [0.1, 0.2];

let source = process.env.HAIR_SOURCE;
if (!source) {
	source = mkdtempSync(join(tmpdir(), 'hair-'));
	const project = join(source, 'Hair.uproject');
	const on = (Name, Enabled = true) => ({ Name, Enabled });
	writeFileSync(project, JSON.stringify({ FileVersion: 3, EngineAssociation: '5.9', Plugins: [on('MetaHumanCharacter'), on('HairStrands'), on('GLTFExporter'), on('PythonScriptPlugin'), on('Fab', false)] }));
	execFileSync(EDITOR, [project, '-RenderOffscreen', '-unattended', '-nosplash', '-nosound', `-ExecutePythonScript=${join(here, 'hair_export.py')}`], { env: { ...process.env, HAIR_OUT: source, HAIR_STYLES: Object.values(STYLES).map(([groom]) => groom).join() }, stdio: 'ignore' });
}
const { styles: made } = JSON.parse(readFileSync(join(source, 'hair.json'), 'utf8'));

await MeshoptDecoder.ready;
const io = new NodeIO().registerExtensions(ALL_EXTENSIONS).registerDependencies({ 'meshopt.decoder': MeshoptDecoder });
const doc = await io.read(join(MODELS, 'character.glb'));
const root = doc.getRoot();
const buffer = root.listBuffers()[0];
const accessor = (type, array, normalized = false) => doc.createAccessor().setType(type).setArray(array).setNormalized(normalized).setBuffer(buffer);
const rig = root.listSkins()[0];
const names = rig.listJoints().map((j) => j.getName());
const HEAD = names.indexOf('head');
/** A metre in the bind's space. */
const METRE = 100 / Math.hypot(...rig.getInverseBindMatrices().getElement(names.indexOf('pelvis'), []).slice(0, 3));

/** The finer head ours was cut from, in our bind's space, with where each corner is on its picture. */
async function ourHead() {
	const from = (await io.read(join(here, 'source/rentearth-lucky/character.glb'))).getRoot();
	const node = from.listNodes().find((n) => n.getMesh()?.listPrimitives().some((p) => p.getMaterial().getName().startsWith('head_LOD1')));
	const prim = node.getMesh().listPrimitives().find((p) => p.getMaterial().getName().startsWith('head_LOD1'));
	const [first, own] = [from.listSkins()[0], node.getSkin()];
	const at = own.listJoints().indexOf(first.listJoints()[0]);
	const shift = times(undo(first.getInverseBindMatrices().getElement(0, [])), own.getInverseBindMatrices().getElement(at, []));
	const [p, uv] = [prim.getAttribute('POSITION'), prim.getAttribute('TEXCOORD_0')];
	const all = Array.from({ length: p.getCount() }, (_, i) => ({ at: apply(shift, p.getElement(i, [])), uv: uv.getElement(i, []) }));
	const low = [0, 1].map((k) => Math.floor(all.reduce((m, v) => Math.min(m, v.uv[k]), Infinity)));
	return all.map((v) => ({ at: v.at, uv: v.uv.map((x, k) => x - low[k]) }));
}
/** Spots of the head hair is combed on, each with where the same spot of ours is. */
async function pairs() {
	const skin = (await new NodeIO().read(join(source, 'head.glb'))).getRoot().listMeshes()[0].listPrimitives()[0];
	const [p, uv, index] = [skin.getAttribute('POSITION'), skin.getAttribute('TEXCOORD_0'), skin.getIndices().getArray()];
	const CELLS = 128;
	const cells = new Map();
	for (let t = 0; t < index.length; t += 3) {
		const c = [0, 1, 2].map((k) => uv.getElement(index[t + k], []));
		const [lo, hi] = [Math.min, Math.max].map((f) => [0, 1].map((k) => Math.floor(f(...c.map((q) => q[k])) * CELLS)));
		for (let x = lo[0]; x <= hi[0]; x++) for (let y = lo[1]; y <= hi[1]; y++) (cells.get(x * 1000 + y) ?? cells.set(x * 1000 + y, []).get(x * 1000 + y)).push({ c, t });
	}
	const out = [];
	for (const { at, uv: q } of await ourHead())
		for (const { c, t } of cells.get(Math.floor(q[0] * CELLS) * 1000 + Math.floor(q[1] * CELLS)) ?? []) {
			const area = (a, b, d) => (b[0] - a[0]) * (d[1] - a[1]) - (b[1] - a[1]) * (d[0] - a[0]);
			const whole = area(...c);
			const share = [area(c[1], c[2], q), area(c[2], c[0], q), area(c[0], c[1], q)].map((a) => a / whole);
			if (!share.every((a) => a >= -1e-4)) continue;
			const from = [0, 1, 2].map((k) => share.reduce((sum, a, i) => sum + a * p.getElement(index[t + i], [])[k], 0));
			out.push({ from, to: at });
			break;
		}
	return out;
}
const known = await pairs();
const mean = (list) => list.reduce((sum, p) => sum.map((v, k) => v + p[k] / list.length), [0, 0, 0]);
const [middle, ours] = [mean(known.map((k) => k.from)), mean(known.map((k) => k.to))];
const about = (list, centre) => Math.sqrt(list.reduce((sum, p) => sum + sub(p, centre).reduce((s, v) => s + v * v, 0), 0) / list.length);
const size = about(known.map((k) => k.to), ours) / about(known.map((k) => k.from), middle);
/** Ours, but for the difference in shape. */
const placed = (p) => p.map((v, k) => (v - middle[k]) * size + ours[k]);
for (const k of known) (k.near = placed(k.from)), (k.off = sub(k.to, k.near));
console.log(`heads: ${known.length} spots, ${(size / METRE).toFixed(3)} the size, ${((1000 * about(known.map((k) => k.off), [0, 0, 0])) / METRE).toFixed(1)} mm apart`);
/** Where a corner combed on the library's head is on ours: moved as the spots nearest it are. */
const REACH = 0.018 * METRE;
function moved(p) {
	const q = placed(p);
	let far = Infinity;
	for (const k of known) far = Math.min(far, (k.near[0] - q[0]) ** 2 + (k.near[1] - q[1]) ** 2 + (k.near[2] - q[2]) ** 2);
	const [off, wide] = [[0, 0, 0], REACH ** 2 + far * 0.5];
	let all = 0;
	for (const k of known) {
		const w = Math.exp((far - (k.near[0] - q[0]) ** 2 - (k.near[1] - q[1]) ** 2 - (k.near[2] - q[2]) ** 2) / wide);
		if (w < 1e-4) continue;
		all += w;
		for (let i = 0; i < 3; i++) off[i] += k.off[i] * w;
	}
	return q.map((v, i) => v + off[i] / all);
}

/** How finely the head's two cells of the page are felt for how thick hair stands over them, and how far out it is looked for, in metres. */
const FELT = 64;
const STANDS = 0.05;
const CELLED = [[0, 256], [512, 256]];
/** Our head as it is drawn: where each spot of those cells is, and which way it faces. */
const spots = (() => {
	const prim = root.listMeshes().find((m) => m.getName() === 'body').listPrimitives()[0];
	const [p, n, uv] = ['POSITION', 'NORMAL', 'TEXCOORD_0'].map((a) => prim.getAttribute(a));
	const index = prim.getIndices().getArray();
	const out = new Array(FELT * FELT * CELLED.length);
	for (let t = 0; t < index.length; t += 3) {
		const v = [0, 1, 2].map((k) => index[t + k]);
		const at = v.map((i) => uv.getElement(i, []));
		const cell = CELLED.findIndex(([x, y]) => at.every((q) => q[0] * 1024 >= x && q[0] * 1024 <= x + 256 && q[1] * 512 >= y && q[1] * 512 <= y + 256));
		if (cell < 0) continue;
		const c = at.map((q) => [((q[0] * 1024 - CELLED[cell][0]) / 256) * FELT, ((q[1] * 512 - CELLED[cell][1]) / 256) * FELT]);
		const area = (a, b, d) => (b[0] - a[0]) * (d[1] - a[1]) - (b[1] - a[1]) * (d[0] - a[0]);
		const [lo, hi] = [Math.min, Math.max].map((f) => [0, 1].map((k) => Math.min(FELT - 1, Math.max(0, Math.floor(f(...c.map((q) => q[k])))))));
		for (let y = lo[1]; y <= hi[1]; y++)
			for (let x = lo[0]; x <= hi[0]; x++) {
				const share = [area(c[1], c[2], [x + 0.5, y + 0.5]), area(c[2], c[0], [x + 0.5, y + 0.5]), area(c[0], c[1], [x + 0.5, y + 0.5])].map((a) => a / area(...c));
				if (!share.every((a) => a >= -0.05)) continue;
				const mix = (a) => [0, 1, 2].map((k) => share.reduce((sum, w, i) => sum + w * a.getElement(v[i], [])[k], 0));
				out[(cell * FELT + y) * FELT + x] = { at: mix(p), way: unit(mix(n)) };
			}
	}
	return out;
})();
/** How thick hair stands over each of those spots, a byte each, its edge softened. */
function thick(at, index) {
	const reach = STANDS * METRE;
	const cells = new Map();
	for (let t = 0; t < index.length; t += 3) {
		const tri = [0, 1, 2].map((k) => Array.from(at.subarray(index[t + k] * 3, index[t + k] * 3 + 3)));
		const [lo, hi] = [Math.min, Math.max].map((f) => [0, 1, 2].map((k) => Math.floor(f(...tri.map((q) => q[k])) / reach)));
		for (let x = lo[0]; x <= hi[0]; x++) for (let y = lo[1]; y <= hi[1]; y++) for (let z = lo[2]; z <= hi[2]; z++) (cells.get(`${x},${y},${z}`) ?? cells.set(`${x},${y},${z}`, []).get(`${x},${y},${z}`)).push(tri);
	}
	let out = Float32Array.from(spots, (s) => {
		if (!s) return 0;
		const [lo, hi] = [Math.min, Math.max].map((f) => [0, 1, 2].map((k) => Math.floor(f(s.at[k], s.at[k] + s.way[k] * reach) / reach)));
		const near = new Set();
		for (let x = lo[0]; x <= hi[0]; x++) for (let y = lo[1]; y <= hi[1]; y++) for (let z = lo[2]; z <= hi[2]; z++) for (const t of cells.get(`${x},${y},${z}`) ?? []) near.add(t);
		let hits = 0;
		for (const [a, b, c] of near) if (meets(s.at, s.way, a, b, c, -0.004 * METRE, reach) && ++hits === 4) break;
		return hits / 4;
	});
	for (let pass = 0; pass < 2; pass++)
		out = out.map((_, i) => {
			const [x, y, cell] = [i % FELT, Math.floor(i / FELT) % FELT, Math.floor(i / FELT / FELT)];
			let [sum, all] = [0, 0];
			for (let dy = -1; dy <= 1; dy++) for (let dx = -1; dx <= 1; dx++) if (x + dx >= 0 && x + dx < FELT && y + dy >= 0 && y + dy < FELT) (sum += out[(cell * FELT + y + dy) * FELT + x + dx]), all++;
			return sum / all;
		});
	return Buffer.from(Uint8Array.from(out, (v) => Math.round(v * 255))).toString('base64');
}

/** Our body, whose neck and back long hair lies on. */
const body = (() => {
	const prim = root.listMeshes().find((m) => m.getName() === 'body').listPrimitives()[0];
	const [p, j, w] = ['POSITION', 'JOINTS_0', 'WEIGHTS_0'].map((a) => prim.getAttribute(a));
	return Array.from({ length: p.getCount() }, (_, i) => ({ at: p.getElement(i, []), on: j.getElement(i, []).map((b, k) => [b, w.getElement(i, [])[k]]).filter(([, x]) => x > 0) })).filter(({ on }) => on.every(([b]) => /^(neck|spine|head)/.test(names[b])));
})();
const centre = mean(known.filter((k) => k.to[1] > ours[1]).map((k) => k.to));
function weighed(p) {
	const k = Math.min(1, Math.max(0, ((centre[1] - p[1]) / METRE - FALLS[0]) / (FALLS[1] - FALLS[0])));
	if (!k) return [[HEAD, 1]];
	const near = body.reduce((best, b) => (Math.hypot(...sub(b.at, p)) < Math.hypot(...sub(best.at, p)) ? b : best));
	const out = new Map([[HEAD, 1 - k]]);
	for (const [b, w] of near.on) out.set(b, (out.get(b) ?? 0) + w * k);
	return [...out].filter(([, w]) => w > 0.01).sort((a, b) => b[1] - a[1]).slice(0, 4);
}

/** A groom's picture: how light each strand is, for a head of hair to colour, and how much of each texel is hair. */
async function picture(name) {
	const png = join(source, 'pictures', `${name}.png`);
	if (!existsSync(png)) execFileSync('sips', ['-s', 'format', 'png', join(source, 'pictures', `${name}.tga`), '--out', png], { stdio: 'ignore' });
	const from = await sharp(png).removeAlpha().resize(SIDE, SIDE, { kernel: 'mitchell' }).raw().toBuffer();
	const out = Buffer.alloc(SIDE * SIDE * 4);
	for (let i = 0; i < SIDE * SIDE; i++) {
		const [cover, depth, seed] = [0, 1, 2].map((k) => from[i * 3 + k] / 255);
		out.fill(Math.round(255 * Math.min(1, (0.42 + 0.38 * depth) * (0.75 + 0.5 * seed))), i * 4, i * 4 + 3);
		// A strand is thinner than a texel, and would be lost.
		out[i * 4 + 3] = Math.round(255 * Math.min(1, cover * 2.2));
	}
	return sharp(out, { raw: { width: SIDE, height: SIDE, channels: 4 } }).webp({ quality: 82, alphaQuality: 90 }).toBuffer();
}

const armour = (await io.read(join(MODELS, 'armour.glb'))).getRoot();
const hats = HATS.map((ref) => {
	const prims = armour.listNodes().find((n) => n.getName() === `${ref}@body`).getMesh().listPrimitives();
	const all = prims.flatMap((p) => Array.from({ length: p.getIndices().getCount() / 3 }, (_, t) => [0, 1, 2].map((k) => p.getAttribute('POSITION').getElement(p.getIndices().getScalar(t * 3 + k), []))));
	const round = (t) => {
		const ways = t.map((p) => unit(sub(p, centre)));
		const way = unit(mean(ways));
		return Object.assign(t, { way, wide: Math.min(...ways.map((w) => dot(w, way))) - 1e-4 });
	};
	return { ref, tris: all.filter((t) => t.some((p) => p[1] > centre[1] - 0.2 * METRE)).map(round) };
});
/** Which triangles lie wholly within a hat, as a bit each. */
function within({ tris }, at, index) {
	const out = Uint8Array.from({ length: at.length / 3 }, (_, i) => {
		const way = sub(Array.from(at.subarray(i * 3, i * 3 + 3)), centre);
		const margin = (INSIDE * METRE) / Math.hypot(...way);
		const u = unit(way);
		return tris.some((t) => dot(u, t.way) >= t.wide && meets(centre, way, ...t, 0, 1 + margin)) ? 1 : 0;
	});
	const bits = new Uint8Array(Math.ceil(index.length / 24));
	for (let t = 0; t < index.length / 3; t++) if (![0, 1, 2].some((k) => out[index[t * 3 + k]])) bits[t >> 3] |= 1 << (t & 7);
	return Buffer.from(bits).toString('base64');
}

for (const n of root.listNodes().filter((n) => n.getMesh())) n.getMesh().dispose(), n.dispose();
for (const list of [root.listAnimations(), root.listMaterials(), root.listTextures()]) for (const a of list) a.dispose();
doc.createExtension(EXTTextureWebP).setRequired(true);
const scene = root.listScenes()[0];
const pictures = new Map();
for (const [style, [groom, most, [up, forth]]] of Object.entries(STYLES)) {
	if (only && !only.includes(style)) continue;
	const cards = made[groom].filter((c) => c.mesh);
	/** The coarsest detail each group of strands has that is no coarser than `lod`. */
	const at = (lod) => [...new Set(cards.map((c) => c.group))].map((g) => cards.filter((c) => c.group === g).reduce((best, c) => (c.lod <= lod && (best.lod > lod || c.lod > best.lod) ? c : best)));
	let best;
	for (let lod = 0; lod < 5; lod++) {
		best = await Promise.all(at(lod).map(async (c) => ({ ...c, prim: (await new NodeIO().read(join(source, `${c.mesh}.glb`))).getRoot().listMeshes()[0].listPrimitives()[0] })));
		if (best.reduce((n, c) => n + c.prim.getIndices().getCount() / 3, 0) <= most) break;
	}
	const flat = (name) => Float32Array.from(best.flatMap((c) => Array.from(c.prim.getAttribute(name).getArray())));
	const [loose, laid] = [flat('POSITION'), flat('TEXCOORD_0')];
	let base = 0;
	const drawn = best.flatMap((c) => {
		const shifted = Array.from(c.prim.getIndices().getArray(), (v) => v + base);
		base += c.prim.getAttribute('POSITION').getCount();
		return shifted;
	});
	// Some of the library's cards share no corners between their triangles.
	const [first, kept] = [new Map(), []];
	const index = Uint32Array.from(drawn, (v) => {
		const key = [loose[v * 3], loose[v * 3 + 1], loose[v * 3 + 2], laid[v * 2], laid[v * 2 + 1]].map((x) => x.toFixed(5)).join();
		if (!first.has(key)) first.set(key, kept.length), kept.push(v);
		return first.get(key);
	});
	const whole = { position: Float32Array.from(kept.flatMap((v) => [loose[v * 3], loose[v * 3 + 1], loose[v * 3 + 2]])), uv: Float32Array.from(kept.flatMap((v) => [laid[v * 2], laid[v * 2 + 1]])), index };
	const count = kept.length;
	const memo = new Map();
	const now = new Float32Array(count * 3);
	const [normal, joints, weights] = [new Int8Array(count * 3), new Uint8Array(count * 4), new Uint8Array(count * 4)];
	for (let i = 0; i < count; i++) {
		const p = Array.from(whole.position.subarray(i * 3, i * 3 + 3));
		const key = p.map((v) => v.toFixed(5)).join();
		if (!memo.has(key)) memo.set(key, moved([p[0], p[1] + up, p[2] + forth]));
		const q = memo.get(key);
		now.set(q, i * 3);
		// Lit as the round of the head they make: each card on its own would glitter.
		normal.set(unit(sub(q, centre)).map((v) => Math.round(v * 127)), i * 3);
		const on = weighed(q);
		const sum = on.reduce((a, [, w]) => a + w, 0);
		on.forEach(([b, w], k) => ((joints[i * 4 + k] = b), (weights[i * 4 + k] = Math.round((w / sum) * 255))));
		weights[i * 4] += 255 - weights.subarray(i * 4, i * 4 + 4).reduce((a, b) => a + b, 0);
	}
	const named = (c) => c.pictures.find((p) => /Attribute|Texture2D/.test(p ?? ''));
	const mesh = doc.createMesh(style);
	const shared = Object.entries({ POSITION: accessor('VEC3', now), NORMAL: accessor('VEC3', normal, true), TEXCOORD_0: accessor('VEC2', whole.uv), JOINTS_0: accessor('VEC4', joints), WEIGHTS_0: accessor('VEC4', weights, true) });
	const names = new Set(best.map(named));
	if (names.size > 1) throw new Error(`${groom} is drawn with ${[...names]}, and there is room for one`);
	const [name] = names;
	if (!pictures.has(name)) pictures.set(name, doc.createMaterial(name).setBaseColorTexture(doc.createTexture(name).setImage(await picture(name)).setMimeType('image/webp')).setAlphaMode('MASK'));
	const prim = doc.createPrimitive().setIndices(accessor('SCALAR', Uint16Array.from(index))).setMaterial(pictures.get(name));
	for (const [key, a] of shared) prim.setAttribute(key, a);
	const under = Object.fromEntries(hats.map((hat) => [hat.ref, within(hat, now, index)]));
	scene.addChild(doc.createNode(style).setMesh(mesh.addPrimitive(prim)).setSkin(rig).setExtras({ under, scalp: thick(now, index) }));
	console.log(`${style}: ${groom} at detail ${best.map((c) => c.lod)}, ${index.length / 3} triangles, ${count} corners`);
}
await doc.transform(prune({ keepLeaves: true }));
await io.write(OUT, doc);
console.log(`hair.glb: ${(readFileSync(OUT).length / 1024).toFixed(0)} KB`);
