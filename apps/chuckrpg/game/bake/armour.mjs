// The clothes and armour of Moore's RPG Template (Fab, see public/CREDITS.txt), each put on our one skeleton: moved from the
// template's MetaHuman rest to ours bone by bone, fewer triangles, a small picture, and which of the skin's triangles it hides.
// Needs Unreal 5.8, Blender and macOS; ARMOUR_SOURCE names an export already made, to skip both.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { prune } from '@gltf-transform/functions';
import { MeshoptDecoder } from 'meshoptimizer/decoder';
import { MeshoptSimplifier } from 'meshoptimizer/simplifier';
import sharp from 'sharp';
import { backpack } from './backpack.mjs';
import { cross, dot, meets, sub, undo, unit } from './matrix.mjs';
import { relieve } from './relief.mjs';
import { FAR, NEAR, faced, lifts, packed, passes, settled } from '../src/loft.ts';

const here = import.meta.dirname;
const PROJECT = process.argv[2];
const OUT = process.env.OUT ?? join(here, '../public/models/armour.glb');
const CHARACTER = join(here, '../public/models/character.glb');
const EDITOR = join(homedir(), 'Games/UE_5.8/Engine/Binaries/Mac/UnrealEditor.app/Contents/MacOS/UnrealEditor');

/** Gloves the template has none of, made from her own hands. */
const HANDS = 'own hands';
/** The pack, which the template has none of, made to fit her. */
const PACKED = 'made pack';
/**
 * Each item that is worn: the template's mesh, how many triangles it keeps (or each of its slots keeps), its picture's side,
 * a dye of the men's plate or a tint of our own, and for a piece the template has only as part of another, how high and how
 * far forward of the back of her rest, in metres, all of a triangle must be to be kept.
 */
const PIECES = {
	'vanguard-breastplate': ['SKM_Plate_Torso_C_Female_MH', 8000, 256],
	'blackened-breastplate': ['SKM_Plate_Torso_C_Female_MH', 8000, 256, 'Black'],
	'verdant-breastplate': ['SKM_Plate_Torso_C_Female_MH', 8000, 256, 'Green'],
	'vanguard-greaves': ['SKM_Plate_Legs_C_Female_MH', 4500, 256],
	'blackened-greaves': ['SKM_Plate_Legs_C_Female_MH', 4500, 256, 'Black'],
	'verdant-greaves': ['SKM_Plate_Legs_C_Female_MH', 4500, 256, 'Green'],
	'vanguard-gauntlets': ['SKM_Plate_Gauntlets_C_Female_MH', 3600, 256],
	'iron-gauntlets': ['SKM_Plate_Gauntlets_C_Female_MH', 3600, 256],
	'blackened-gauntlets': ['SKM_Plate_Gauntlets_C_Female_MH', 3600, 256, 'Black'],
	'verdant-gauntlets': ['SKM_Plate_Gauntlets_C_Female_MH', 3600, 256, 'Green'],
	'vanguard-sabatons': ['SKM_Sabatons_C_Female_MH', 2200, 128],
	'blackened-sabatons': ['SKM_Sabatons_C_Female_MH', 2200, 128, 'Black'],
	'verdant-sabatons': ['SKM_Sabatons_C_Female_MH', 2200, 128, 'Green'],
	'vanguard-helm': ['SKM_Barbute_A_Female_MH', 2400, 128],
	'blackened-barbute': ['SKM_Barbute_A_Female_MH', 2400, 128, 'Black'],
	'verdant-barbute': ['SKM_Barbute_A_Female_MH', 2400, 128, 'Green'],
	'chain-mail': ['SKM_Chain_Torso_A_Female_MH1', [Infinity, 3000, 2400], 256],
	'chain-coif': ['SKM_Chain_Hood_A_Female_MH', 1600, 128],
	'chain-leggings': ['SKM_Chain_Trousers_A_Female_MH', 2200, 256],
	'chain-gauntlets': ['SKM_Chain_Gauntlets_A_Female_MH', 2400, 256],
	'chain-boots': ['SKM_Chain_Boots_A_Female_MH', 2000, 128],
	'blue-jacket': ['SKM_Civilian_Jacket_A_Female_Blue_MH', 4000, 256],
	'green-jacket': ['SKM_Civilian_Jacket_A_Female_Green_MH', 4000, 256],
	'red-jacket': ['SKM_Civilian_Jacket_A_Female_Red_MH', 4000, 256],
	'yellow-jacket': ['SKM_Civilian_Jacket_A_Female_Yellow_MH', 4000, 256],
	'blue-trousers': ['SKM_Civilian_Trousers_A_Female_Blue_MH', 2600, 256],
	'green-trousers': ['SKM_Civilian_Trousers_A_Female_Green_MH', 2600, 256],
	'red-trousers': ['SKM_Civilian_Trousers_A_Female_Red_MH', 2600, 256],
	'yellow-trousers': ['SKM_Civilian_Trousers_A_Female_Yellow_MH', 2600, 256],
	'leather-shoes': ['SKM_Civilian_Shoes_A_Female_MH', 2000, 128],
	'leather-boots': ['SKM_Civilian_Shoes_A_Female_MH', 2000, 128, { name: 'Dark', tint: [0.45, 0.36, 0.3] }],
	'leather-vest': ['SKM_Civilian_Jacket_A_Female_Yellow_MH', 4000, 256, { name: 'Leather', tint: [0.42, 0.25, 0.12] }],
	'leather-gloves': [HANDS, Infinity, 64],
	pack: [PACKED, Infinity, 128],
	'ranger-hood': ['SKM_Cloak_A_Plate_Female_HoodUp_MH', 6000, 256, { name: 'Ranger', tint: [0.3, 0.36, 0.2] }, { y: 1.42, z: -0.28 }],
	bycocket: ['SKM_Civilian_Bycocket_A_Female_MH', 1400, 128],
	'blue-dress': ['SKM_Dress_A_Female_Blue_MH', 4000, 256],
	'green-dress': ['SKM_Dress_A_Female_Green_MH', 4000, 256],
	'red-dress': ['SKM_Dress_A_Female_Red_MH', 4000, 256],
	'yellow-dress': ['SKM_Dress_A_Female_Yellow_MH', 4000, 256],
	'long-cloak': ['SKM_Cloak_A_Plate_Female_HoodDown_MH', 6800, 256],
	'hooded-cloak': ['SKM_Cloak_A_Plate_Female_HoodUp_MH', 7000, 256],
	'knights-cape': ['SKM_Cape_C_Walking_ForPlateArmour_Female_MH', 4500, 256],
};
/** The template's bones are in metres, ours in centimetres. */
const UNITS = 100;
/** How far out from the skin, and in under it, something worn hides it, in centimetres. */
const OVER = 7;
const UNDER = 1.5;
/** What is shut about the head: all else stands open at the neck or the face, and hides nothing of them. */
const SHUT = /Barbute|Chain_Hood|Bycocket/;
/** How far above the elbow the first-person arm is cut, as the character's is, in centimetres. */
const SLEEVE = 12;
const BELOW_ELBOW = /^(lowerarm|hand|thumb|index|middle|ring|pinky)/;
/** What looking down shows, as the character's legs do. */
const LOWER = /^(pelvis|spine_0[1-2]|(thigh|calf|foot|ball)_[lr])$/;

let source = process.env.ARMOUR_SOURCE;
if (!source) {
	source = join(mkdtempSync(join(tmpdir(), 'armour-')), 'source');
	// FBX export draws its meshes, so the editor runs whole, off screen, and quits itself.
	execFileSync(EDITOR, [join(PROJECT, 'MooreSRPGTemplate.uproject'), '-RenderOffscreen', '-unattended', '-nosplash', '-nosound', `-ExecutePythonScript=${join(here, 'armour_export.py')}`], { env: { ...process.env, ARMOUR_OUT: source }, stdio: 'ignore' });
	execFileSync('blender', ['-b', '--python', join(here, 'armour_fbx.py'), '--', source], { stdio: 'ignore' });
}
if (!existsSync(join(source, 'pieces.json'))) throw new Error(`the editor exported nothing to ${source}`);
const { pieces: made, dyes } = JSON.parse(readFileSync(join(source, 'pieces.json'), 'utf8'));

await Promise.all([MeshoptDecoder.ready, MeshoptSimplifier.ready]);
const io = new NodeIO().registerExtensions(ALL_EXTENSIONS).registerDependencies({ 'meshopt.decoder': MeshoptDecoder });

// The output is the character's own file with its meshes taken out, so its skin and bones are ours exactly.
const doc = await io.read(CHARACTER);
const root = doc.getRoot();
const buffer = root.listBuffers()[0];
const accessor = (type, array) => doc.createAccessor().setType(type).setArray(array).setBuffer(buffer);
const rig = root.listSkins()[0];
const joints = rig.listJoints();
const names = joints.map((j) => j.getName());
const binds = joints.map((_, i) => rig.getInverseBindMatrices().getElement(i, []));
/** A centimetre in the bind's space. */
const CM = 1 / Math.hypot(...binds[names.indexOf('pelvis')].slice(0, 3));

/** The skin of each of the character's meshes, in its own order of triangles. */
const skins = Object.fromEntries(
	['arms', 'body', 'legs'].map((name) => {
		const prim = root.listMeshes().find((m) => m.getName() === name).listPrimitives()[0];
		const position = prim.getAttribute('POSITION');
		const normal = prim.getAttribute('NORMAL');
		const [joint, weight] = ['JOINTS_0', 'WEIGHTS_0'].map((a) => prim.getAttribute(a));
		const onHead = (i) => joint.getElement(i, []).reduce((sum, j, k) => sum + (/^(head|neck)/.test(names[j]) ? weight.getElement(i, [])[k] : 0), 0) > 0.4;
		return [name, { index: prim.getIndices().getArray(), at: (i) => position.getElement(i, []), normal: (i) => normal.getElement(i, []), onHead, count: position.getCount() }];
	}),
);
/** Her body as a cloak hangs on it. */
const skin = (() => {
	const prim = root.listMeshes().find((m) => m.getName() === 'body').listPrimitives()[0];
	return Object.fromEntries(['POSITION', 'NORMAL', 'JOINTS_0', 'WEIGHTS_0'].map((a, k) => [['position', 'normal', 'joints', 'weights'][k], prim.getAttribute(a).getArray().slice()]));
})();
/** Gloves from her hands and wrists, as far out from the skin as leather is thick: on others from the body's hands, and in the player's view from the finer ones of the arms. */
const GLOVE = { thick: 0.25, hand: /^(hand|thumb|index|middle|ring|pinky)/, holds: 0.3, colour: [86, 56, 34] };
const gloved = ['body', 'arms'].map((mesh) => {
	const prim = root.listMeshes().find((m) => m.getName() === mesh).listPrimitives()[0];
	const [p, n, uv, j, w] = ['POSITION', 'NORMAL', 'TEXCOORD_0', 'JOINTS_0', 'WEIGHTS_0'].map((a) => prim.getAttribute(a));
	const on = (i) => j.getElement(i, []).map((b, k) => [b, w.getElement(i, [])[k]]).filter(([, x]) => x > 0).sort((a, b) => b[1] - a[1]);
	const covered = (i) => on(i).reduce((all, [b, x]) => all + (GLOVE.hand.test(names[b]) ? x : 0), 0) >= GLOVE.holds;
	const all = prim.getIndices().getArray();
	const kept = [];
	for (let t = 0; t < all.length; t += 3) if ([0, 1, 2].every((k) => covered(all[t + k]))) kept.push(all[t], all[t + 1], all[t + 2]);
	const used = [...new Set(kept)];
	const to = new Map(used.map((v, i) => [v, i]));
	const part = { slot: 0, only: mesh, position: new Float32Array(used.length * 3), normal: new Float32Array(used.length * 3), uv: new Float32Array(used.length * 2), on: [], index: Uint32Array.from(kept, (v) => to.get(v)) };
	used.forEach((v, i) => {
		const normal = n.getElement(v, []);
		part.position.set(p.getElement(v, []).map((x, k) => x + normal[k] * GLOVE.thick * CM), i * 3);
		part.normal.set(normal, i * 3);
		part.uv.set(uv.getElement(v, []), i * 2);
		const weights = on(v);
		const sum = weights.reduce((a, [, x]) => a + x, 0);
		part.on.push(weights.map(([b, x]) => [b, x / sum]));
	});
	return part;
});
/** Leather, a little mottled, as the glove's picture: what part of the page the hands use does not matter. */
async function leather(side, colour = GLOVE.colour) {
	const out = Buffer.alloc(side * side * 3);
	let seed = 7;
	const random = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
	for (let i = 0; i < side * side; i++) {
		const [x, y] = [i % side, Math.floor(i / side)];
		const k = 0.8 + 0.12 * Math.sin(x * 0.4 + Math.sin(y * 0.3) * 2) * Math.sin(y * 0.35) + 0.1 * random();
		for (let c = 0; c < 3; c++) out[i * 3 + c] = Math.min(255, colour[c] * k);
	}
	return sharp(out, { raw: { width: side, height: side, channels: 3 } }).png({ palette: true, colours: 32 }).toBuffer();
}
/** Canvas, its weave a little uneven, for the pack. */
async function canvas(side) {
	const out = Buffer.alloc(side * side * 3);
	let seed = 11;
	const random = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
	for (let i = 0; i < side * side; i++) {
		const [x, y] = [i % side, Math.floor(i / side)];
		const k = ((x + y) % 2 ? 0.9 : 1.04) * (0.88 + 0.08 * Math.sin(y * 0.21) + 0.1 * random());
		for (let c = 0; c < 3; c++) out[i * 3 + c] = Math.min(255, BAG.canvas[c] * k);
	}
	return sharp(out, { raw: { width: side, height: side, channels: 3 } }).png({ palette: true, colours: 32 }).toBuffer();
}
/** The pack's canvas and the darker leather of its flap and straps. */
const BAG = { canvas: [128, 114, 82], leather: [72, 46, 28] };

const nodes = root.listNodes().filter((n) => n.getMesh());
for (const node of nodes) node.getMesh().dispose(), node.dispose();
for (const a of root.listAnimations()) a.dispose();
for (const m of root.listMaterials()) m.dispose();
for (const t of root.listTextures()) t.dispose();

/** A picture as raw pixels of a side, from TGA or PNG. */
const raws = new Map();
async function pixels(name, side, channels) {
	const key = `${name} ${side} ${channels}`;
	if (raws.has(key)) return raws.get(key);
	let file = join(source, 'pictures', name);
	// sharp reads no TGA.
	if (file.endsWith('.tga')) {
		const png = join(source, 'pictures', name.replace('.tga', '.png'));
		if (!existsSync(png)) execFileSync('sips', ['-s', 'format', 'png', file, '--out', png], { stdio: 'ignore' });
		file = png;
	}
	let image = sharp(file).resize(side, side, { fit: 'fill', kernel: 'mitchell' });
	image = channels === 1 ? image.extractChannel(0) : image.removeAlpha();
	const data = await image.raw().toBuffer();
	raws.set(key, data);
	return data;
}

/** A slot's picture, tinted where its masks say, with what is cut out of it in alpha. */
async function picture(slot, side) {
	const { textures, vectors, scalars } = slot;
	const albedo = textures.Albedo ?? textures.Diffuse;
	const out = Buffer.from(await pixels(albedo, side, 3));
	const tint = async (colour, mask, mix) => {
		if (!colour || colour.slice(0, 3).every((v) => Math.abs(v - 1) < 1e-3)) return;
		const where = mask ? await pixels(mask, side, 1) : null;
		for (let i = 0; i < side * side; i++) {
			const k = where ? where[i] / 255 : 1;
			for (let c = 0; c < 3; c++) out[i * 3 + c] = Math.min(255, mix(out[i * 3 + c], colour[c] ** (1 / 2.2) * 255, k));
		}
	};
	// The master materials multiply by their tints; a logo is laid over in its own colour.
	for (const [name, colour] of Object.entries(vectors)) {
		if (/Spell/.test(name)) continue;
		if (/Tint/.test(name)) await tint(colour, textures[`${name} Mask`], (v, c, k) => v * (1 - k + (k * c) / 255));
		else if (name === 'Logo Color') await tint(colour, textures['Logo Mask'], (v, c, k) => v + (c - v) * k);
	}
	const normal = textures.Normal && !/Flat|WhiteMask/.test(textures.Normal) ? await pixels(textures.Normal, side, 3) : null;
	const metal = textures.Metallic && !/WhiteMask/.test(textures.Metallic) ? await pixels(textures.Metallic, side, 1) : null;
	relieve(out, side, normal, metal, scalars.Metallic ?? 1);
	const cut = textures.OpacityMask ?? (scalars['Use Additional Alpha for Opacity'] ? textures['Additional alpha'] : undefined);
	const alpha = cut && !/WhiteMask/.test(cut) ? await pixels(cut, side, 1) : null;
	const rgba = Buffer.alloc(side * side * 4, 255);
	for (let i = 0; i < side * side; i++) {
		out.copy(rgba, i * 4, i * 3, i * 3 + 3);
		if (alpha) rgba[i * 4 + 3] = alpha[i] > 127 ? 255 : 0;
	}
	return { image: await sharp(rgba, { raw: { width: side, height: side, channels: 4 } }).png({ palette: true, colours: alpha ? 64 : 96, dither: 0.5 }).toBuffer(), cut: !!alpha };
}

/** The weights of a mesh Blender made from the editor's FBX, by where each corner is, on our bones. */
async function weights(file) {
	const path = join(source, file + '.weights.glb');
	const out = new Map();
	if (!existsSync(path)) return { out, rest: null };
	const root = (await new NodeIO().read(path)).getRoot();
	const skin = root.listSkins()[0];
	const theirs = skin.listJoints();
	const parent = new Map(root.listNodes().flatMap((n) => n.listChildren().map((c) => [c, n])));
	/** The bone of ours each of theirs goes with: itself, or the nearest of its parents we keep. */
	const ours = theirs.map((j) => {
		for (let n = j; n; n = parent.get(n)) if (names.includes(n.getName())) return names.indexOf(n.getName());
		return names.indexOf('pelvis');
	});
	const points = [];
	for (const prim of root.listMeshes().flatMap((m) => m.listPrimitives())) {
		const [p, j, w] = ['POSITION', 'JOINTS_0', 'WEIGHTS_0'].map((a) => prim.getAttribute(a));
		for (let i = 0; i < p.getCount(); i++) {
			const own = new Map();
			const weight = w.getElement(i, []);
			j.getElement(i, []).forEach((b, n) => weight[n] && own.set(ours[b], (own.get(ours[b]) ?? 0) + weight[n]));
			const sum = [...own.values()].reduce((a, b) => a + b, 0) || 1;
			const on = [...own].sort((a, b) => b[1] - a[1]).map(([b, v]) => [b, v / sum]);
			const at = p.getElement(i, []);
			out.set(spot(at), on);
			points.push({ at, on });
		}
	}
	const rest = new Map(theirs.map((n) => [n.getName(), n.getWorldTranslation()]));
	return { out, points, rest };
}
const spot = (p) => p.map((v) => Math.round(v * 2e4)).join();

/** Her body's corners by the cells of a grid, to give what the cloth moves the weights of the skin nearest it. */
const body = await weights('body');
const GRID = 0.05;
const near = new Map();
for (const point of body.points) {
	const k = point.at.map((v) => Math.floor(v / GRID)).join();
	if (!near.has(k)) near.set(k, []);
	near.get(k).push(point);
}
const ARM = /^(upperarm|lowerarm|hand|thumb|index|middle|ring|pinky)/;
/** How far from an arm cloth must hang before it is not a sleeve, in metres. */
const SLEEVED = 0.04;
/** What has wide sleeves: over the hips, what hangs off its arms is one however far out it is. */
const SLEEVES = /^SKM_(Civilian_Jacket|Dress)_/;
/** The weights of the skin nearest a point, leaving out the arms where it hangs off them, as a cloak or a skirt does. */
function nearest(p, armless = false, sleeves = false) {
	const c = p.map((v) => Math.floor(v / GRID));
	for (let r = 1; r < 40; r++) {
		let best = null;
		for (let x = -r; x <= r; x++)
			for (let y = -r; y <= r; y++)
				for (let z = -r; z <= r; z++)
					for (const q of near.get(`${c[0] + x},${c[1] + y},${c[2] + z}`) ?? []) {
						if (armless && ARM.test(names[q.on[0][0]])) continue;
						const far = Math.hypot(...sub(q.at, p));
						if (!best || far < best.far) best = { far, on: q.on };
					}
		if (best && best.far < r * GRID) return !armless && !(sleeves && p[1] > body.rest.get('pelvis')[1]) && best.far > SLEEVED && ARM.test(names[best.on[0][0]]) ? nearest(p, true) : best.on;
	}
	return [[names.indexOf('pelvis'), 1]];
}

/** Where each of our bones starts and which way and how far it runs to its first child, in her rest in metres and in ours in our bind's units; one with no child runs on as its parent does. */
const above = new Map(joints.flatMap((j) => j.listChildren().map((c) => [c, j])));
const ends = (at) => {
	const out = names.map((name, k) => {
		const child = joints[k].listChildren().find((c) => joints.includes(c));
		return { from: at(name), way: child ? sub(at(child.getName()), at(name)) : null };
	});
	joints.forEach((j, k) => {
		for (let p = above.get(j); !out[k].way; p = above.get(p)) out[k].way = p ? out[joints.indexOf(p)]?.way : [0, 1, 0];
	});
	return out;
};
const hers = ends((name) => body.rest.get(name));
const mine = ends((name) => undo(binds[names.indexOf(name)]).slice(12, 15));
/** The turn that takes one way to another, as a column-major 3x3. */
function turn(a, b) {
	const [u, v] = [unit(a), unit(b)];
	const axis = cross(u, v);
	const c = dot(u, v);
	const k = 1 / (1 + c || 1e-9);
	const [x, y, z] = axis;
	return [c + x * x * k, z + x * y * k, -y + x * z * k, -z + x * y * k, c + y * y * k, x + y * z * k, y + x * z * k, -x + y * z * k, c + z * z * k];
}
const rot = (m, p) => [0, 1, 2].map((r) => m[r] * p[0] + m[r + 3] * p[1] + m[r + 6] * p[2]);
const METRE = UNITS * CM;
/** How each of our bones carries a point of her rest to ours: turned with the bone, and scaled as much longer or shorter as it is. */
const carries = names.map((_, k) => {
	const [h, m] = [hers[k], mine[k]];
	const way = h.way.map((v) => v * METRE);
	const size = Math.min(1.25, Math.max(0.8, Math.hypot(...m.way) / (Math.hypot(...way) || 1)));
	return { turn: turn(way, m.way), size, from: h.from.map((v) => v * METRE), to: m.from };
});

/**
 * A cloak's tail lies in its rest as cloth is laid out before it falls, a sheet trailing back level with the shoulders.
 * It is turned down about where it leaves the back, as it hangs, and flares a little toward the hem; in metres, from her rest.
 */
const FOLD = { z: -0.3, y: 1.32, slope: 0.16, flare: 0.08 };
const DRAPED = /^SKM_Cloak_/;
function hung([x, y, z]) {
	if (z >= FOLD.z) return [x, y, z];
	const along = FOLD.z - z;
	const above = y - (FOLD.y - along * FOLD.slope);
	return [x, FOLD.y - along, FOLD.z - above - along * FOLD.flare];
}
const hungWay = ([x, y, z]) => [x, z, -y];

/** How many times the weights of a skirt are evened with those about them: enough to reach across it. Over the hips a shirt and the coat on it would come apart. */
const EVENS = 200;
/** How far over the hips that goes, to just past the belt, in metres. */
const BELTED = 0.2;
/** Evens the weights of the corners of a mesh that are `loose`, each with those it shares an edge with, so that cloth does not crease where the skin under it changes bones. */
function evened({ index }, at, on, loose) {
	const key = new Map();
	const one = on.map((_, i) => {
		const k = spot(at(i));
		if (!key.has(k)) key.set(k, key.size);
		return key.get(k);
	});
	const beside = Array.from({ length: key.size }, () => new Set());
	for (let t = 0; t < index.length; t += 3) for (const [a, b] of [[0, 1], [1, 2], [2, 0]]) beside[one[index[t + a]]].add(one[index[t + b]]), beside[one[index[t + b]]].add(one[index[t + a]]);
	const bones = [...new Set(on.flatMap((w) => w.map(([b]) => b)))];
	const n = bones.length;
	let now = new Float32Array(key.size * n);
	const moves = new Uint8Array(key.size);
	on.forEach((w, i) => {
		for (let k = 0; k < n; k++) now[one[i] * n + k] = 0;
		for (const [b, v] of w) now[one[i] * n + bones.indexOf(b)] = v;
		if (loose[i]) moves[one[i]] = 1;
	});
	for (let pass = 0; pass < EVENS; pass++) {
		const next = now.slice();
		beside.forEach((all, i) => {
			if (!moves[i] || !all.size) return;
			for (let k = 0; k < n; k++) {
				let sum = 0;
				for (const j of all) sum += now[j * n + k];
				next[i * n + k] = (now[i * n + k] + sum / all.size) / 2;
			}
		});
		now = next;
	}
	return on.map((w, i) => (loose[i] ? bones.map((b, k) => [b, now[one[i] * n + k]]).filter(([, v]) => v > 1e-3).sort((a, b) => b[1] - a[1]) : w));
}

/** How far below the head's own joint a hood that is up has all gone from the head to the shoulders, in metres. */
const COWL = 0.1;
/** The weights of a corner of a hood that is up, which goes with the head it is round, for a bowed face would come through it. */
function hooded(p, on) {
	const head = names.indexOf('head');
	const k = Math.min(1, Math.max(0, 1 + (p[1] - body.rest.get('head')[1]) / COWL));
	if (!k || p[2] < FOLD.z) return on;
	return [[head, k + (1 - k) * (on.find(([b]) => b === head)?.[1] ?? 0)], ...on.filter(([b]) => b !== head).map(([b, w]) => [b, w * (1 - k)])].filter(([, w]) => w > 0).sort((a, b) => b[1] - a[1]);
}

/** Each of the template's primitives in our bind's space, its weights on our bones. */
async function read(file, slots) {
	const from = await new NodeIO().read(join(source, file + '.glb'));
	const { out: weighed } = await weights(file);
	let loose = 0;
	const parts = from
		.getRoot()
		.listMeshes()
		.flatMap((m) => m.listPrimitives())
		.map((prim, slot) => ({ prim, slot }))
		// A slot with no picture holds Unreal's stand-in grid, on what is not meant to show.
		.filter(({ slot }) => slots[slot]?.textures.Albedo ?? slots[slot]?.textures.Diffuse)
		.map(({ prim, slot }) => {
			const get = (name) => prim.getAttribute(name);
			const count = get('POSITION').getCount();
			const out = { slot, position: new Float32Array(count * 3), normal: new Float32Array(count * 3), uv: new Float32Array(count * 2), on: [], index: Uint32Array.from(prim.getIndices().getArray()), rest: new Float32Array(count * 3) };
			const place = (i) => get('POSITION').getElement(i, []);
			const free = [];
			let bound = Array.from({ length: count }, (_, i) => {
				const at = place(i);
				const own = DRAPED.test(file) && at[2] < FOLD.z ? null : weighed.get(spot(at));
				free.push(!own);
				return own ?? nearest(DRAPED.test(file) && at[2] < FOLD.z ? hung(at) : at, false, SLEEVES.test(file));
			});
			if (/HoodUp/.test(file)) bound = bound.map((on, i) => hooded(place(i), on));
			loose += free.filter(Boolean).length;
			if (SLEEVES.test(file)) bound = evened(out, place, bound, free.map((f, i) => f && place(i)[1] < body.rest.get('pelvis')[1] + BELTED));
			for (let i = 0; i < count; i++) {
				const at = place(i);
				const draped = DRAPED.test(file) && at[2] < FOLD.z;
				const p = draped ? hung(at) : at;
				const on = bound[i].slice(0, 4);
				const sum = on.reduce((a, b) => a + b[1], 0);
				out.on.push(on.map(([b, w]) => [b, w / sum]));
				const n = draped ? hungWay(get('NORMAL').getElement(i, [])) : get('NORMAL').getElement(i, []);
				const [q, m] = [[0, 0, 0], [0, 0, 0]];
				for (const [b, w] of out.on[i]) {
					const c = carries[b];
					const there = rot(c.turn, sub(p.map((v) => v * METRE), c.from)).map((v, k) => c.to[k] + v * c.size);
					there.forEach((v, k) => (q[k] += v * w));
					rot(c.turn, n).forEach((v, k) => (m[k] += v * w));
				}
				out.position.set(q, i * 3);
				out.normal.set(unit(m), i * 3);
				out.uv.set(get('TEXCOORD_0').getElement(i, []), i * 2);
				out.rest.set(at, i * 3);
			}
			return out;
		});
	if (loose) console.log(`  ${file}: ${loose} corners weighed by the body under them`);
	return parts;
}

/** A part's triangles that lie wholly `within`, by where their corners are in her rest. */
function inside(part, within) {
	const keeps = (v) => part.rest[v * 3 + 1] >= within.y && part.rest[v * 3 + 2] >= within.z;
	const out = [];
	for (let t = 0; t < part.index.length; t += 3) if ([0, 1, 2].every((k) => keeps(part.index[t + k]))) out.push(part.index[t], part.index[t + 1], part.index[t + 2]);
	return Uint32Array.from(out);
}

/** What share of its triangles sewn clothes keep for what is on them, and how: belts, laces and toggles would be lost beside the cloth. */
const TRIMS = 0.3;
/** A part's triangles by the pieces it is made of, the largest first. */
function pieced({ index, position }) {
	const root = new Map();
	const at = (v) => spot(position.subarray(v * 3, v * 3 + 3));
	const find = (k) => {
		while (root.get(k) !== k) root.set(k, root.get(root.get(k))), (k = root.get(k));
		return k;
	};
	const keys = Array.from({ length: position.length / 3 }, (_, v) => at(v));
	for (const k of keys) root.set(k, k);
	for (let t = 0; t < index.length; t += 3) for (const k of [1, 2]) root.set(find(keys[index[t + k]]), find(keys[index[t]]));
	const pieces = new Map();
	for (let t = 0; t < index.length; t += 3) {
		const k = find(keys[index[t]]);
		if (!pieces.has(k)) pieces.set(k, []);
		pieces.get(k).push(index[t], index[t + 1], index[t + 2]);
	}
	return [...pieces.values()].sort((a, b) => b.length - a.length);
}
/** A part's triangles as its largest piece of cloth, and all that is only laid on that. */
function sewn(part) {
	const [cloth, ...trims] = pieced(part);
	return { cloth: Uint32Array.from(cloth), trims: Uint32Array.from(trims.flat()) };
}

/** What is beaten metal, whose edges stay hard, and how far apart in degrees two of its faces must lie for one. */
const HARD = /Plate_(Torso|Legs|Gauntlets)|Sabatons|Barbute|Chain_(Boots|Gauntlets)/;
const CREASE = Math.cos((38 * Math.PI) / 180);
/** A part with the corners its kept triangles need, each facing as those of them do that lie nearly level there. */
function creased(part) {
	const { kept } = part;
	const at = (v) => Array.from(part.position.subarray(v * 3, v * 3 + 3));
	const faces = Array.from({ length: kept.length / 3 }, (_, t) => {
		const [a, b, c] = [0, 1, 2].map((k) => at(kept[t * 3 + k]));
		const wide = cross(sub(b, a), sub(c, a));
		return { wide, way: unit(wide) };
	});
	const about = new Map();
	kept.forEach((v, i) => {
		const k = spot(at(v));
		if (!about.has(k)) about.set(k, []);
		about.get(k).push(faces[Math.floor(i / 3)]);
	});
	const made = new Map();
	const [from, normal] = [[], []];
	const index = Uint32Array.from(kept, (v, i) => {
		const { way } = faces[Math.floor(i / 3)];
		const n = unit(about.get(spot(at(v))).reduce((sum, f) => (dot(f.way, way) > CREASE ? sum.map((x, k) => x + f.wide[k]) : sum), [0, 0, 0]));
		const key = `${v} ${n.map((x) => Math.round(x * 40))}`;
		if (!made.has(key)) made.set(key, from.length), from.push(v), normal.push(...n);
		return made.get(key);
	});
	const pick = (array, size) => Float32Array.from(from.flatMap((v) => Array.from(array.subarray(v * size, v * size + size))));
	return { ...part, position: pick(part.position, 3), uv: pick(part.uv, 2), rest: pick(part.rest, 3), normal: Float32Array.from(normal), on: from.map((v) => part.on[v]), kept: index };
}

/** Fewer triangles, keeping the seams of the picture. */
function fewer(part, triangles, { sews = false, hard = false } = {}) {
	if (process.env.WHOLE || part.index.length / 3 <= triangles) return part.index;
	const less = (from, n, ...flags) => (from.length / 3 <= n ? from : MeshoptSimplifier.simplifyWithAttributes(from, part.position, 3, part.uv, 2, [0.5, 0.5], null, Math.round(n) * 3, 0.05, flags)[0]);
	if (hard) {
		// Every plate and strap has a share of its own, a small one more for its size, or the mail under them would take most.
		const pieces = pieced(part);
		const share = (piece) => piece.length ** 0.8;
		const all = pieces.reduce((sum, piece) => sum + share(piece), 0);
		return Uint32Array.from(pieces.flatMap((piece) => Array.from(less(Uint32Array.from(piece), Math.max(8, (triangles * share(piece)) / all)))));
	}
	if (!sews) return less(part.index, triangles);
	const { cloth, trims } = sewn(part);
	const share = Math.min(trims.length / 3, triangles * TRIMS);
	return Uint32Array.from([...less(cloth, triangles - share, 'RegularizeLight'), ...less(trims, share)]);
}

/** Which triangles of each of the character's meshes lie under these, as a bit each. */
function hides(parts, shut = false) {
	const tris = parts.flatMap((part) => Array.from({ length: part.kept.length / 3 }, (_, t) => [0, 1, 2].map((k) => Array.from(part.position.subarray(part.kept[t * 3 + k] * 3, part.kept[t * 3 + k] * 3 + 3)))));
	const lo = tris.flat().reduce((m, p) => m.map((v, k) => Math.min(v, p[k])), [Infinity, Infinity, Infinity]);
	const hi = tris.flat().reduce((m, p) => m.map((v, k) => Math.max(v, p[k])), [-Infinity, -Infinity, -Infinity]);
	const reach = OVER * CM;
	// Triangles by the cells of a grid they reach into, so each line is tried only against those near it.
	const size = 2 * reach;
	const cells = new Map();
	for (const t of tris) {
		const [a, b] = [0, 1].map((top) => [0, 1, 2].map((k) => Math.floor((top ? Math.max : Math.min)(...t.map((p) => p[k])) / size)));
		for (let x = a[0]; x <= b[0]; x++)
			for (let y = a[1]; y <= b[1]; y++)
				for (let z = a[2]; z <= b[2]; z++) {
					const k = `${x},${y},${z}`;
					if (!cells.has(k)) cells.set(k, []);
					cells.get(k).push(t);
				}
	}
	const near = (p) => {
		const found = new Set();
		const c = p.map((v) => Math.floor(v / size));
		for (let x = -1; x <= 1; x++) for (let y = -1; y <= 1; y++) for (let z = -1; z <= 1; z++) for (const t of cells.get(`${c[0] + x},${c[1] + y},${c[2] + z}`) ?? []) found.add(t);
		return found;
	};
	return Object.fromEntries(
		Object.entries(skins).map(([name, skin]) => {
			const covered = new Uint8Array(skin.count);
			for (let i = 0; i < skin.count; i++) {
				const p = skin.at(i);
				if (p.some((v, k) => v < lo[k] - reach || v > hi[k] + reach)) continue;
				if (!shut && skin.onHead(i)) continue;
				const d = unit(skin.normal(i));
				for (const [a, b, c] of near(p))
					if (meets(p, d, a, b, c, -UNDER * CM, reach)) {
						covered[i] = 1;
						break;
					}
			}
			const bits = new Uint8Array(Math.ceil(skin.index.length / 3 / 8));
			let n = 0;
			for (let t = 0; t < skin.index.length / 3; t++)
				if ([0, 1, 2].every((k) => covered[skin.index[t * 3 + k]])) {
					bits[t >> 3] |= 1 << (t & 7);
					n++;
				}
			return [name, { bits: Buffer.from(bits).toString('base64'), n }];
		}),
	);
}

/** Which way each corner of a cloak is lifted off what is under it: as the skin nearest it faces, evened out over the cloth, and one way for all of a brooch. */
function outward(part) {
	const n = part.position.length / 3;
	const at = (i) => part.position.subarray(i * 3, i * 3 + 3);
	let way = Array.from({ length: n }, (_, i) => {
		const p = at(i);
		let [best, far] = [0, Infinity];
		for (let j = 0; j < skin.position.length; j += 3) {
			const d = (skin.position[j] - p[0]) ** 2 + (skin.position[j + 1] - p[1]) ** 2 + (skin.position[j + 2] - p[2]) ** 2;
			if (d < far) [best, far] = [j, d];
		}
		return unit(Array.from(skin.normal.subarray(best, best + 3)));
	});
	const key = new Map();
	const one = way.map((_, i) => {
		const k = spot(at(i));
		return key.get(k) ?? (key.set(k, i), i);
	});
	const beside = Array.from({ length: n }, () => new Set());
	for (let t = 0; t < part.kept.length; t += 3) for (const [a, b] of [[0, 1], [1, 2], [2, 0]]) beside[one[part.kept[t + a]]].add(one[part.kept[t + b]]), beside[one[part.kept[t + b]]].add(one[part.kept[t + a]]);
	for (let pass = 0; pass < 40; pass++) way = way.map((w, i) => (one[i] === i ? unit([...beside[i]].reduce((sum, j) => sum.map((v, k) => v + way[j][k]), w)) : w));
	const { trims } = sewn({ index: part.kept, position: part.position });
	const small = new Set(trims);
	if (small.size) {
		const mean = unit([...small].reduce((sum, v) => sum.map((x, k) => x + way[one[v]][k]), [0, 0, 0]));
		for (const v of small) way[one[v]] = mean;
	}
	return Float32Array.from(one.flatMap((i) => way[i]));
}

/** The triangles of each view: all of it for others, what is below the elbow for the hands, what looking down shows. */
function views(part) {
	const name = (v) => names[part.on[v][0][0]];
	const elbow = ['l', 'r'].map((s) => undo(binds[names.indexOf(`lowerarm_${s}`)]).slice(12, 15));
	const arm = (v) => {
		if (BELOW_ELBOW.test(name(v))) return true;
		if (!/^upperarm/.test(name(v))) return false;
		const p = part.position.subarray(v * 3, v * 3 + 3);
		return elbow.some((e) => Math.hypot(...sub(p, e)) < SLEEVE * CM);
	};
	const pick = (keep) => {
		const out = [];
		for (let t = 0; t < part.kept.length; t += 3) if ([0, 1, 2].every((k) => keep(part.kept[t + k]))) out.push(part.kept[t], part.kept[t + 1], part.kept[t + 2]);
		return Uint32Array.from(out);
	};
	const none = new Uint32Array();
	if (part.only) return { body: part.only === 'body' ? part.kept : none, arms: part.only === 'arms' ? part.kept : none, legs: none };
	return { body: part.kept, arms: pick(arm), legs: pick((v) => LOWER.test(name(v))) };
}

/** A part's corners, once, for each of its views to draw from, and its triangles in a view as indices into them. */
function corners(part) {
	const used = [...new Set(part.kept)].sort((a, b) => a - b);
	const to = new Map(used.map((v, i) => [v, i]));
	const pick = (array, size) => Float32Array.from(used.flatMap((v) => Array.from(array.subarray(v * size, v * size + size))));
	const bones = used.flatMap((v) => [0, 1, 2, 3].map((k) => part.on[v][k]?.[0] ?? 0));
	// Weights a byte each, the largest given what rounding leaves so they still add to one.
	const weights = used.flatMap((v) => {
		const w = [0, 1, 2, 3].map((k) => Math.round((part.on[v][k]?.[1] ?? 0) * 255));
		w[0] += 255 - w.reduce((a, b) => a + b, 0);
		return w;
	});
	const normals = Int8Array.from(used.flatMap((v) => Array.from(part.normal.subarray(v * 3, v * 3 + 3), (n) => Math.round(n * 127))));
	return {
		to,
		position: accessor('VEC3', pick(part.position, 3)),
		normal: accessor('VEC3', normals).setNormalized(true),
		uv: accessor('VEC2', pick(part.uv, 2)),
		joints: accessor('VEC4', Uint8Array.from(bones)),
		weights: accessor('VEC4', Uint8Array.from(weights)).setNormalized(true),
		lift: part.lift ? accessor('VEC3', pick(part.lift, 3)) : null,
	};
}

const primitive = (shared, index, material) =>
	doc
		.createPrimitive()
		.setIndices(accessor('SCALAR', Uint16Array.from(index, (v) => shared.to.get(v))))
		.setAttribute('POSITION', shared.position)
		.setAttribute('NORMAL', shared.normal)
		.setAttribute('TEXCOORD_0', shared.uv)
		.setAttribute('JOINTS_0', shared.joints)
		.setAttribute('WEIGHTS_0', shared.weights)
		.setAttribute('_LIFT', shared.lift)
		.setMaterial(material);

const scene = root.listScenes()[0];
const pictures = new Map();
/** Each of the template's meshes made once, for all the colours it comes in. */
const cut = new Map();
const only = process.env.ONLY?.split(',');
for (const [ref, [file, triangles, side, dye, within]] of Object.entries(PIECES)) {
	if (only && !only.includes(ref)) continue;
	const plain = (material) => ({ material, textures: {}, vectors: {}, scalars: {} });
	const { slots } = file === HANDS ? { slots: [plain('MI_Leather_Gloves')] } : file === PACKED ? { slots: [plain('MI_Canvas_Pack'), plain('MI_Leather_Pack')] } : made[file];
	const shape = `${file} ${triangles} ${within?.y ?? ''}`;
	if (!cut.has(shape)) {
		const parts = file === HANDS ? gloved.map((part) => ({ ...part })) : file === PACKED ? backpack({ skin, bones: names, neck: undo(binds[names.indexOf('neck_01')]).slice(12, 15), metre: METRE, loose: ARM }) : (await read(file, slots)).map((part) => (within ? { ...part, index: inside(part, within) } : part)).filter((part) => part.index.length);
		const all = parts.reduce((n, p) => n + p.index.length / 3, 0);
		for (const part of parts) part.kept = fewer(part, Array.isArray(triangles) ? triangles[part.slot] : Math.max(60, Math.round((triangles * part.index.length) / 3 / all)), { sews: SLEEVES.test(file), hard: HARD.test(file) });
		if (HARD.test(file)) parts.forEach((part, i) => (parts[i] = creased(part)));
		if (/Cloak|Cape/.test(file)) for (const part of parts) part.lift = outward(part);
		const hidden = hides(parts, SHUT.test(file));
		const kept = parts.reduce((n, p) => n + p.kept.length / 3, 0);
		console.log(`${file}: ${kept} of ${all} triangles; hides ${Object.entries(hidden).map(([k, v]) => `${k} ${v.n}`).join(', ')}`);
		cut.set(shape, { parts, hidden, views: parts.map(views), shared: parts.map(corners) });
	}
	const { parts, hidden, views: cuts, shared } = cut.get(shape);
	const materials = [];
	for (const part of parts) {
		const own = slots[part.slot];
		const slot = !dye ? own : typeof dye === 'string' ? dyes[`${own.material}_${dye}`] : { ...own, material: `${own.material}_${dye.name}`, vectors: { ...own.vectors, 'Color Tint': dye.tint } };
		const key = `${slot.material} ${side}`;
		if (!pictures.has(key)) {
			const ours = { MI_Leather_Gloves: () => leather(side), MI_Canvas_Pack: () => canvas(side), MI_Leather_Pack: () => leather(side, BAG.leather) }[slot.material];
			const { image, cut } = ours ? { image: await ours(), cut: false } : await picture(slot, side);
			const m = doc.createMaterial(slot.material).setBaseColorTexture(doc.createTexture(slot.material).setImage(image).setMimeType('image/png'));
			if (cut) m.setAlphaMode('MASK').setAlphaCutoff(0.5);
			pictures.set(key, m);
		}
		materials.push(pictures.get(key));
	}
	for (const view of ['body', 'arms', 'legs']) {
		const prims = parts.flatMap((_, i) => (cuts[i][view].length ? [primitive(shared[i], cuts[i][view], materials[i])] : []));
		if (!prims.length) continue;
		const mesh = doc.createMesh(`${ref}@${view}`);
		for (const p of prims) mesh.addPrimitive(p);
		scene.addChild(doc.createNode(`${ref}@${view}`).setMesh(mesh).setSkin(rig).setExtras({ hides: hidden[view].bits }));
	}
}
/** How far each corner of a cloak, cape or pack is lifted over each other thing worn under it, so that the game takes the most of those it is worn over; a pack goes under a cloak. */
const CLOTH = /cape|cloak/;
const OVER_ALL = /cape|cloak|^pack$/;
{
	const bones = rig.listJoints().map((j) => j.getName());
	const corners = (p) => ({ position: p.getAttribute('POSITION').getArray(), normal: p.getAttribute('_LIFT')?.getArray() ?? Float32Array.from(p.getAttribute('NORMAL').getArray(), (n) => n / 127), joints: p.getAttribute('JOINTS_0').getArray(), weights: p.getAttribute('WEIGHTS_0').getArray(), index: p.getIndices().getArray() });
	const top = undo(binds[names.indexOf('neck_01')])[13];
	const hung = new Set();
	for (const node of scene.listChildren().filter((n) => /cloak/.test(n.getName())).sort((a, b) => b.getName().endsWith('@body') - a.getName().endsWith('@body')))
		for (const p of node.getMesh().listPrimitives()) {
			const at = p.getAttribute('POSITION');
			if (hung.has(at)) continue;
			hung.add(at);
			const was = at.getArray();
			const now = settled({ position: was, joints: p.getAttribute('JOINTS_0').getArray(), weights: p.getAttribute('WEIGHTS_0').getArray(), index: p.getIndices().getArray() }, skin, top, (b) => ARM.test(bones[b] ?? ''));
			const normal = p.getAttribute('NORMAL').getArray();
			const fresh = faced(now, p.getIndices().getArray());
			for (let i = 0; i < now.length / 3; i++) if (now[i * 3 + 2] !== was[i * 3 + 2] && fresh[i * 3] + fresh[i * 3 + 1] + fresh[i * 3 + 2] !== 0) for (let k = 0; k < 3; k++) normal[i * 3 + k] = Math.round(fresh[i * 3 + k] * 127);
			at.setArray(now);
		}
	const worn = scene.listChildren().filter((n) => n.getName().endsWith('@body')).map((node) => ({ node, ref: node.getName().split('@')[0], prims: node.getMesh().listPrimitives().map(corners) }));
	// The pack first, for a cloak goes over it as far back as anything has it lifted.
	const pack = worn.find((w) => w.ref === 'pack');
	const whole = (p, i) => p.normal[i * 3 + 2] === -1 && p.normal[i * 3] === 0 && p.normal[i * 3 + 1] === 0;
	let back = 0;
	for (const cloth of [pack, ...worn.filter((w) => w !== pack && OVER_ALL.test(w.ref))]) {
		const over = {};
		for (const under of worn.filter((w) => w !== cloth && !CLOTH.test(w.ref))) {
			const out = under === pack ? pack.prims.map((p) => ({ ...p, position: p.position.map((v, i) => (i % 3 === 2 && whole(p, (i - 2) / 3) ? v - back : v)) })) : under.prims;
			const each = cloth.prims.map((p) => lifts(p, out, (b, on) => passes(bones[b] ?? '', bones[on] ?? ''), under === pack ? FAR : NEAR));
			if (CLOTH.test(cloth.ref))
				cloth.prims.forEach((p, k) => {
					const { trims } = sewn(p);
					const top = trims.reduce((most, i) => Math.max(most, each[k][i]), 0);
					for (const i of trims) each[k][i] = top;
				});
			if (cloth === pack) {
				// It goes back whole, the most any of it must.
				const most = Math.max(0, ...cloth.prims.flatMap((p, k) => Array.from(each[k]).filter((_, i) => whole(p, i))));
				cloth.prims.forEach((p, k) => each[k].forEach((_, i) => whole(p, i) && (each[k][i] = most)));
				back = Math.max(back, most);
			}
			if (each.some((need) => need.some((m) => m > 0))) over[under.ref] = each.map((need) => Buffer.from(packed(need)).toString('base64'));
		}
		cloth.node.setExtras({ ...cloth.node.getExtras(), lifts: over });
		console.log(`${cloth.ref}: lifted over ${Object.keys(over).length} of ${worn.length - 1}`);
	}
}
/** How far trousers are drawn in under a coat or a dress, how far over its hem that is all of it, and how far out from them it may hang, in metres: a leg bends out through a skirt that follows both. */
const TUCKS = { most: 0.024, over: 0.12, out: 0.25 };
const TUCKED = /trousers$|^chain-leggings$/;
{
	const worn = scene.listChildren().filter((n) => n.getMesh());
	const coats = worn.filter((n) => n.getName().endsWith('@body') && SLEEVES.test(PIECES[n.getName().split('@')[0]][0]));
	const done = new Map();
	const tuck = (under, coat) => {
		const at = under.getAttribute('POSITION');
		const key = `${worn.findIndex((n) => n.getMesh().listPrimitives().some((p) => p.getAttribute('POSITION') === at))} ${worn.findIndex((n) => n.getMesh().listPrimitives().some((p) => p.getAttribute('POSITION') === coat[0].getAttribute('POSITION')))}`;
		if (done.has(key)) return done.get(key);
		const tris = coat.flatMap((p) => Array.from({ length: p.getIndices().getCount() / 3 }, (_, t) => [0, 1, 2].map((k) => p.getAttribute('POSITION').getElement(p.getIndices().getScalar(t * 3 + k), []))));
		const hem = tris.flat().reduce((low, p) => Math.min(low, p[1]), Infinity);
		const [spots, first] = [new Map(), []];
		for (let i = 0; i < at.getCount(); i++) {
			const p = at.getElement(i, []);
			const k = spot(p);
			if (!spots.has(k)) {
				const n = under.getAttribute('NORMAL').getElement(i, []);
				const over = Math.min(1, Math.max(0, (p[1] - hem) / TUCKS.over));
				spots.set(k, { much: over && tris.some(([a, b, c]) => meets(p, n, a, b, c, -0.02, TUCKS.out)) ? over * TUCKS.most : 0, by: new Set() });
			}
			first.push(spots.get(k));
		}
		const index = under.getIndices().getArray();
		for (let t = 0; t < index.length; t += 3) for (const [a, b] of [[0, 1], [1, 2], [2, 0]]) first[index[t + a]].by.add(first[index[t + b]]), first[index[t + b]].by.add(first[index[t + a]]);
		for (let pass = 0; pass < 3; pass++) {
			const next = [...spots.values()].map((s) => [s, (s.much + [...s.by].reduce((sum, o) => sum + o.much, 0) / (s.by.size || 1)) / 2]);
			for (const [s, much] of next) s.much = much;
		}
		const out = Buffer.from(packed(Float32Array.from(first, (s) => s.much))).toString('base64');
		done.set(key, out);
		return out;
	};
	// Every view of them draws from the same corners, and the whole of them is first.
	for (const node of worn.filter((n) => TUCKED.test(n.getName().split('@')[0])))
		node.setExtras({ ...node.getExtras(), tucks: Object.fromEntries(coats.map((c) => [c.getName().split('@')[0], node.getMesh().listPrimitives().map((p) => tuck(p, c.getMesh().listPrimitives()))])) });
}
await doc.transform(prune({ keepLeaves: true }));
await io.write(OUT, doc);
console.log(`armour.glb: ${(readFileSync(OUT).length / 1024).toFixed(0)} KB`);
