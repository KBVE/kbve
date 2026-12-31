import { readFileSync } from 'node:fs';
import { AnimationClip, Bone, QuaternionKeyframeTrack, Skeleton, VectorKeyframeTrack, type SkinnedMesh } from 'three';
import type { Figures } from './figures';

interface Gltf {
	nodes: { name: string; children?: number[]; translation?: number[]; rotation?: number[] }[];
	skins?: { joints: number[] }[];
	animations: { name: string; samplers: { input: number; output: number }[]; channels: { sampler: number; target: { node: number; path: string } }[] }[];
	accessors: { bufferView: number; byteOffset?: number; componentType: number; count: number; type: string }[];
	bufferViews: { byteOffset?: number }[];
}

/** What a turn is packed into: a whole number of two bytes. */
const SHORT = 5122;

function read(file: string) {
	const glb = readFileSync(new URL(`../public/models/${file}.glb`, import.meta.url));
	const long = glb.readUInt32LE(12);
	const json = JSON.parse(glb.subarray(20, 20 + long).toString()) as Gltf;
	const values = (i: number) => {
		const { bufferView, byteOffset = 0, componentType, count, type } = json.accessors[i];
		const from = 28 + long + (json.bufferViews[bufferView].byteOffset ?? 0) + byteOffset;
		return Float32Array.from({ length: count * { SCALAR: 1, VEC3: 3, VEC4: 4 }[type]! }, (_, k) => (componentType === SHORT ? glb.readInt16LE(from + k * 2) / 32767 : glb.readFloatLE(from + k * 4)));
	};
	const clips = json.animations.map(({ name, samplers, channels }) => new AnimationClip(name, -1, channels.map(({ sampler, target }) => {
		const { input, output } = samplers[sampler];
		const { name } = json.nodes[target.node];
		return target.path === 'rotation' ? new QuaternionKeyframeTrack(`${name}.quaternion`, values(input), values(output)) : new VectorKeyframeTrack(`${name}.position`, values(input), values(output));
	})));
	return { json, clips };
}

let made: Pick<Figures, 'body' | 'clip'> | null = null;
/** Everyone's bones and clips, without their skin, for tests. */
export function people(): Pick<Figures, 'body' | 'clip'> {
	if (made) return made;
	const [{ json, clips }, fights] = [read('character'), read('fights')];
	const { joints } = json.skins![0];
	const bones = new Map(joints.map((j) => {
		const [{ name, translation, rotation }, bone] = [json.nodes[j], new Bone()];
		bone.name = name;
		if (translation) bone.position.fromArray(translation);
		if (rotation) bone.quaternion.fromArray(rotation);
		return [j, bone];
	}));
	for (const j of joints) for (const c of json.nodes[j].children ?? []) if (bones.has(c)) bones.get(j)!.add(bones.get(c)!);
	const all = [...clips, ...fights.clips];
	new Bone().add(bones.get(joints[0])!);
	return (made = { body: { skeleton: new Skeleton([...bones.values()]) } as SkinnedMesh, clip: (name) => all.find((c) => c.name === name)! });
}
