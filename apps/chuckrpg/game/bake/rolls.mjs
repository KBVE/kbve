// Cuts rentearth's roll and its leaps back and aside down to the character's bones, as public/models/rolls.glb: node bake/rolls.mjs [rentearth's character.glb]
import { statSync } from 'node:fs';
import { join } from 'node:path';
import { Document, NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { Quaternion, Vector3 } from 'three';
import { MeshoptDecoder } from 'meshoptimizer/decoder';

const here = import.meta.dirname;
const SOURCE = process.argv[2] ?? join(here, '../../../rentearth/game/assets/models/rentearth-lucky/character.glb');
const OUT = join(here, '../public/models/rolls.glb');
const RATE = 24;
/** Each clip, what it is there, and from when, in seconds: the roll there begins in the air. */
const CLIPS = { roll: ['land_roll', 1.15], leap_back: ['dash_b', 0.03], leap_left: ['dash_l', 0.03], leap_right: ['dash_r', 0.03] };
const LONG = 1;

await MeshoptDecoder.ready;
const io = new NodeIO().registerExtensions(ALL_EXTENSIONS).registerDependencies({ 'meshopt.decoder': MeshoptDecoder });
const [source, own] = await Promise.all([SOURCE, join(here, '../public/models/character.glb')].map((f) => io.read(f)));
const joints = own.getRoot().listSkins()[0].listJoints();
const named = new Map(source.getRoot().listNodes().map((n) => [n.getName(), n]));

const out = new Document();
const buffer = out.createBuffer();
const nodes = new Map(joints.map((n) => [n, out.createNode(n.getName()).setTranslation(n.getTranslation()).setRotation(n.getRotation()).setScale(n.getScale())]));
const scene = out.createScene();
for (const [n, copy] of nodes) (nodes.get(n.getParentNode()) ?? scene).addChild(copy);

const count = LONG * RATE + 1;
for (const [name, [from, start]] of Object.entries(CLIPS)) {
	const clip = source.getRoot().listAnimations().find((a) => a.getName() === from);
	const tracks = new Map(clip.listChannels().map((c) => [`${c.getTargetNode().getName()} ${c.getTargetPath()}`, c.getSampler()]));
	const sample = (bone, path, t) => {
		const make = (v) => (path === 'rotation' ? new Quaternion(...v).normalize() : new Vector3(...v));
		const s = tracks.get(`${bone} ${path}`);
		if (!s) return make(path === 'rotation' ? named.get(bone).getRotation() : named.get(bone).getTranslation());
		const [times, values] = [s.getInput().getArray(), s.getOutput()];
		const i = times.findIndex((x) => x >= t);
		if (i <= 0) return make(values.getElement(i ? times.length - 1 : 0, []));
		const [a, b] = [i - 1, i].map((k) => make(values.getElement(k, [])));
		const k = (t - times[i - 1]) / (times[i] - times[i - 1]);
		return path === 'rotation' ? a.slerp(b, k) : a.lerp(b, k);
	};
	const made = out.createAnimation(name);
	const times = out.createAccessor().setType('SCALAR').setArray(Float32Array.from({ length: count }, (_, i) => i / RATE)).setBuffer(buffer);
	const track = (n, path, type, array, normalized = false) => {
		const sampler = out.createAnimationSampler().setInput(times).setOutput(out.createAccessor().setType(type).setArray(array).setNormalized(normalized).setBuffer(buffer)).setInterpolation('LINEAR');
		made.addSampler(sampler).addChannel(out.createAnimationChannel().setTargetNode(nodes.get(n)).setTargetPath(path).setSampler(sampler));
	};
	const frames = Array.from({ length: count }, (_, i) => start + i / RATE);
	for (const n of joints) {
		if (!named.has(n.getName())) throw new Error(`no ${n.getName()} in ${SOURCE}`);
		let last = null;
		const turns = frames.flatMap((t) => {
			const q = sample(n.getName(), 'rotation', t);
			if (last && last.dot(q) < 0) q.set(-q.x, -q.y, -q.z, -q.w);
			last = q;
			return q.toArray();
		});
		track(n, 'rotation', 'VEC4', Int16Array.from(turns, (v) => Math.round(v * 32767)), true);
		if (n.getName() === 'pelvis') track(n, 'translation', 'VEC3', Float32Array.from(frames.flatMap((t) => sample('pelvis', 'translation', t).toArray())));
	}
}
await io.write(OUT, out);
console.log(`${joints.length} bones, ${Object.keys(CLIPS).length} clips, ${statSync(OUT).size} bytes`);
