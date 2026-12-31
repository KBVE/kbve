// Puts sword blows, punches and the steps about them onto the character's skeleton, as public/models/fights.glb: node bake/fights.mjs [library] [mounts]
// `mounts` is the folder bake/mount_export.py writes: getting on a horse, from Moore's RPG Template (Fab, see public/CREDITS.txt).
//
// They are Quaternius's Universal Animation Library 1 and 2 (CC0), whose bones carry the mannequin's names but stand in
// a T-pose. Each bone is first laid along its own there, then turned as it turns.
import { homedir } from 'node:os';
import { join } from 'node:path';
import { statSync } from 'node:fs';
import { Document, NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { Matrix4, Quaternion, Vector3 } from 'three';

const here = import.meta.dirname;
const LIBRARY = process.argv[2] ?? join(homedir(), 'Desktop/Quat');
const MOUNTS = process.argv[3];
const OUT = join(here, '../public/models/fights.glb');
const ONE = 'Universal Animation Library[Source]/Unreal-Godot/UAL1.glb';
const TWO = 'Universal Animation Library 2[Source]/Unreal-Godot/UAL2.glb';
// The template's dismount is its mount, played backward; its root stands at the floor, where the mount's is raised.
const MOUNT = 'Anim_Dismount_Horse_A.glb';
const RIDE = 'Anim_Mounted_On_Horse_A.glb';
/** Each clip, and what it is made of, one after another; a number ends the one before it there, in seconds. */
const CLIPS = {
	guard: [ONE, 'Sword_Idle'],
	sword_a: [TWO, 'Sword_Regular_A', 'Sword_Regular_A_Rec'],
	sword_b: [TWO, 'Sword_Regular_B', 'Sword_Regular_B_Rec'],
	sword_c: [TWO, 'Sword_Regular_C'],
	punch_a: [ONE, 'Punch_Jab'],
	punch_b: [ONE, 'Punch_Cross'],
	step_back: [TWO, 'Walk_Bwd_Loop'],
	step_left: [TWO, 'Walk_L_Loop'],
	step_right: [TWO, 'Walk_R_Loop'],
	jog: [ONE, 'Jog_Fwd_Loop'],
	bow: [TWO, 'Bow_Notch', 1.4, 'Bow_Shoot'],
	pick: [ONE, 'PickUp_Kneeling'],
	...(MOUNTS && { mount: [MOUNT, 'Anim_Dismount_Horse_A_0'], saddle: [RIDE, 'Anim_Mounted_On_Horse_A_0'] }),
};
/** Those done with the other hand: the right has a sword in it. */
const MIRRORED = new Set(['pick']);
const RATE = 30;

const io = new NodeIO().registerExtensions(ALL_EXTENSIONS);

/** A skeleton as it was bound: each bone's turn and place in the body's own space. */
function rig(doc) {
	const skin = doc.getRoot().listSkins()[0];
	const joints = skin.listJoints();
	const parent = new Map();
	for (const n of doc.getRoot().listNodes()) for (const c of n.listChildren()) parent.set(c, n);
	const rest = new Map(
		joints.map((n, i) => {
			const [at, turn, size] = [new Vector3(), new Quaternion(), new Vector3()];
			new Matrix4().fromArray(skin.getInverseBindMatrices().getElement(i, [])).invert().decompose(at, turn, size);
			return [n.getName().toLowerCase(), { at, turn }];
		}),
	);
	return { joints, parent, rest };
}

const target = await io.read(join(here, '../public/models/character.glb'));
const own = rig(target);
const sources = Object.fromEntries(await Promise.all([ONE, TWO, ...(MOUNTS ? [MOUNT, RIDE] : [])].map(async (f) => {
	const doc = await io.read([MOUNT, RIDE].includes(f) ? join(MOUNTS, f) : join(LIBRARY, f));
	return [f, { doc, ...rig(doc) }];
})));

/** Whose turn each of the character's bones takes; the spine and neck have more bones than the library's, so some take a share of two. */
const FROM = { pelvis: ['pelvis'], spine_01: ['spine_01'], spine_02: ['spine_01', 'spine_02', 0.5], spine_03: ['spine_02'], spine_04: ['spine_02', 'spine_03', 0.5], spine_05: ['spine_03'], neck_01: ['neck_01'], neck_02: ['neck_01', 'head', 0.5], head: ['head'] };
for (const s of 'lr') for (const b of ['clavicle', 'upperarm', 'lowerarm', 'hand', 'thigh', 'calf', 'foot', 'ball']) FROM[`${b}_${s}`] = [`${b}_${s}`];
/** The bone each limb's bone points at. */
const NEXT = { upperarm: 'lowerarm', lowerarm: 'hand', thigh: 'calf', calf: 'foot' };

/** The turn that lays the character's bone along the library's, both at rest. */
function lay(name, { rest }) {
	const [, bone, side] = name.match(/^(.*)_([lr])$/) ?? [];
	const way = (r, a, b) => r.get(b).at.clone().sub(r.get(a).at).normalize();
	if (NEXT[bone]) return new Quaternion().setFromUnitVectors(way(own.rest, name, `${NEXT[bone]}_${side}`), way(rest, name, `${NEXT[bone]}_${side}`));
	if (bone !== 'hand') return new Quaternion();
	// A palm has a side as well as a way.
	const frame = (r) => {
		const x = way(r, name, `middle_01_${side}`);
		const z = x.clone().cross(way(r, `pinky_01_${side}`, `index_01_${side}`)).normalize();
		return new Quaternion().setFromRotationMatrix(new Matrix4().makeBasis(x, z.clone().cross(x), z));
	};
	return frame(rest).multiply(frame(own.rest).invert());
}

/** The library's bones at each frame of a clip: every joint's turn and place in the body's space. */
function frames(source, name) {
	const clip = source.doc.getRoot().listAnimations().find((a) => a.getName() === name);
	if (!clip) throw new Error(`no ${name}`);
	const tracks = new Map();
	let long = 0;
	for (const c of clip.listChannels()) {
		const times = c.getSampler().getInput().getArray();
		long = Math.max(long, times.at(-1));
		tracks.set(`${c.getTargetNode().getName()} ${c.getTargetPath()}`, { times, out: c.getSampler().getOutput() });
	}
	const sample = (n, path, t, rest) => {
		const track = tracks.get(`${n.getName()} ${path}`);
		const make = (v) => (path === 'rotation' ? new Quaternion(...v) : new Vector3(...v));
		if (!track) return make(rest);
		const { times, out } = track;
		let i = times.findIndex((x) => x >= t - 1e-5);
		if (i < 0) i = times.length - 1;
		if (!i) return make(out.getElement(0, []));
		const k = (t - times[i - 1]) / (times[i] - times[i - 1]);
		const [a, b] = [make(out.getElement(i - 1, [])), make(out.getElement(i, []))];
		return path === 'rotation' ? a.slerp(b, k) : a.lerp(b, k);
	};
	return Array.from({ length: Math.round(long * RATE) + 1 }, (_, f) => {
		const world = new Map();
		const of = (n) => {
			if (!n) return new Matrix4();
			if (!world.has(n)) world.set(n, of(source.parent.get(n)).clone().multiply(new Matrix4().compose(sample(n, 'translation', f / RATE, n.getTranslation()), sample(n, 'rotation', f / RATE, n.getRotation()), new Vector3(...n.getScale()))));
			return world.get(n);
		};
		return new Map(source.joints.map((n) => {
			const [at, turn] = [new Vector3(), new Quaternion()];
			of(n).decompose(at, turn, new Vector3());
			return [n.getName().toLowerCase(), { at, turn }];
		}));
	});
}

const out = new Document();
const buffer = out.createBuffer();
const nodes = new Map(own.joints.map((n) => [n, out.createNode(n.getName()).setTranslation(n.getTranslation()).setRotation(n.getRotation()).setScale(n.getScale())]));
const scene = out.createScene();
for (const [n, copy] of nodes) (nodes.get(own.parent.get(n)) ?? scene).addChild(copy);
/** What a bone the library does not move stands at: as it is when nothing is going on. */
const idle = target.getRoot().listAnimations().find((a) => a.getName() === 'idle');
const still = new Map(idle.listChannels().filter((c) => c.getTargetPath() === 'rotation').map((c) => [c.getTargetNode(), new Quaternion(...c.getSampler().getOutput().getElement(0, [])).normalize()]));

for (const [name, [file, ...parts]] of Object.entries(CLIPS)) {
	const source = sources[file];
	const all = parts.flatMap((p, i) => (typeof p === 'number' ? [] : frames(source, p).slice(i ? 1 : 0, typeof parts[i + 1] === 'number' ? Math.round(parts[i + 1] * RATE) + 1 : undefined)));
	const laid = Object.fromEntries(Object.keys(FROM).filter((n) => own.rest.has(n)).map((n) => [n, lay(n, source)]));
	// The character's skin is packed into a smaller space, so only its bones say how high its hips are.
	const pelvis = own.joints.find((n) => n.getName() === 'pelvis');
	const high = new Vector3(...pelvis.getWorldTranslation());
	const size = high.y / source.rest.get('pelvis').at.y;
	const turns = new Map(own.joints.map((n) => [n, []]));
	const hips = [];
	for (const f of all) {
		const turned = (b) => f.get(b).turn.clone().multiply(source.rest.get(b).turn.clone().invert());
		const other = (b) => b.replace(/_[lr]$/, (s) => (s === '_l' ? '_r' : '_l'));
		const flip = ({ x, y, z, w }) => new Quaternion(x, -y, -z, w);
		const moved = (b) => (MIRRORED.has(name) ? flip(turned(other(b))) : turned(b));
		const world = new Map();
		const of = (n) => {
			const key = n.getName().toLowerCase();
			const up = own.parent.get(n);
			const above = nodes.has(up) ? of(up) : new Quaternion(...up.getWorldRotation());
			if (!world.has(n)) {
				const from = laid[key] && FROM[key];
				const turn = from ? moved(from[0]) : null;
				if (from?.[1]) turn.slerp(moved(from[1]), from[2]);
				world.set(n, turn ? turn.multiply(laid[key]).multiply(own.rest.get(key).turn) : above.clone().multiply(still.get(n) ?? new Quaternion(...n.getRotation())));
				const local = above.clone().invert().multiply(world.get(n)).normalize();
				const last = turns.get(n).at(-1);
				if (last && last.dot(local) < 0) local.set(-local.x, -local.y, -local.z, -local.w);
				turns.get(n).push(local);
			}
			return world.get(n);
		};
		own.joints.forEach(of);
		const sway = f.get('pelvis').at.clone().sub(source.rest.get('pelvis').at);
		if (MIRRORED.has(name)) sway.x *= -1;
		hips.push(sway.multiplyScalar(size).add(high));
	}
	const clip = out.createAnimation(name);
	const times = out.createAccessor().setType('SCALAR').setArray(Float32Array.from(all, (_, i) => i / RATE)).setBuffer(buffer);
	const track = (n, path, type, array, normalized = false) => {
		const sampler = out.createAnimationSampler().setInput(times).setOutput(out.createAccessor().setType(type).setArray(array).setNormalized(normalized).setBuffer(buffer)).setInterpolation('LINEAR');
		clip.addSampler(sampler).addChannel(out.createAnimationChannel().setTargetNode(nodes.get(n)).setTargetPath(path).setSampler(sampler));
	};
	for (const [n, list] of turns) track(n, 'rotation', 'VEC4', Int16Array.from(list.flatMap((q) => q.toArray()), (v) => Math.round(v * 32767)), true);
	const back = new Matrix4().fromArray(own.parent.get(pelvis).getWorldMatrix()).invert();
	hips.forEach((v) => v.applyMatrix4(back));
	track(pelvis, 'translation', 'VEC3', Float32Array.from(hips.flatMap((v) => v.toArray())));
	const went = all.slice(1).map((f, i) => {
		const low = ['ball_l', 'ball_r'].reduce((a, b) => (f.get(b).at.y < f.get(a).at.y ? b : a));
		const way = f.get(low).at.clone().sub(all[i].get(low).at);
		return Math.hypot(way.x, way.z) * size * RATE;
	});
	console.log(name, (all.length - 1) / RATE, 's, its lower foot goes', (went.reduce((a, b) => a + b, 0) / went.length).toFixed(2), 'm/s');
}
await io.write(OUT, out);
console.log(statSync(OUT).size, 'bytes');
