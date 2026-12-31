import { createHash, randomUUID } from 'node:crypto';
import { mkdir, readFile, readdir, rename, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { NodeIO, type Node, type Primitive } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { Bone, BufferAttribute, BufferGeometry, Matrix4, PropertyBinding, Skeleton } from 'three';
import { SEAMS as BEAST } from './beast';
import { bundled } from './cuts';
import { cutting, owned, packed } from './cutting';
import { DRAPED, hang } from './drape';
import { PEOPLE, type Seams } from './sever';
import { SEAMS as WOLF } from './wolf';

/** The models whose skins come apart, how, and which of their meshes do; `rig` is whose bones theirs are numbered as. */
const MODELS: { file: string; seams: Seams; only: RegExp; rig?: string }[] = [
	{ file: 'character', seams: PEOPLE, only: /^(body|outline)$/ },
	{ file: 'armour', seams: PEOPLE, only: /@body$/, rig: 'character' },
	{ file: 'hair', seams: PEOPLE, only: /./, rig: 'character' },
	{ file: 'skeleton', seams: PEOPLE, only: /^(body|outline)$/, rig: 'character' },
	{ file: 'triceratops', seams: BEAST, only: /^(body|outline)$/ },
	{ file: 'wolf', seams: WOLF, only: /^wolf$/ },
];

function rig(node: Node): Skeleton {
	const skin = node.getSkin()!;
	const joints = skin.listJoints();
	// As the loader names them.
	const bones = joints.map((j) => Object.assign(new Bone(), { name: PropertyBinding.sanitizeNodeName(j.getName()) }));
	joints.forEach((j, i) => j.listChildren().forEach((c) => joints.includes(c) && bones[i].add(bones[joints.indexOf(c)])));
	const rest = skin.getInverseBindMatrices()!;
	return new Skeleton(bones, joints.map((_, i) => new Matrix4().fromArray(rest.getElement(i, []))));
}

function skin(p: Primitive): BufferGeometry {
	const g = new BufferGeometry();
	for (const [of, name] of [['POSITION', 'position'], ['JOINTS_0', 'skinIndex'], ['WEIGHTS_0', 'skinWeight']]) {
		const a = p.getAttribute(of)!;
		const size = a.getElementSize();
		const all = new (name === 'skinIndex' ? Uint16Array : Float32Array)(a.getCount() * size);
		for (let i = 0; i < a.getCount(); i++) all.set(a.getElement(i, []), i * size);
		g.setAttribute(name, new BufferAttribute(all, size));
	}
	// As the loader does.
	const { array } = g.getAttribute('skinWeight');
	for (let i = 0; i < array.length; i += 4) {
		const sum = array[i] + array[i + 1] + array[i + 2] + array[i + 3];
		if (sum > 0) for (let k = i; k < i + 4; k++) array[k] /= sum;
	}
	const index = p.getIndices()?.getArray();
	return index ? g.setIndex(new BufferAttribute(Uint32Array.from(index), 1)) : g;
}

/** What a piece's plan depends on: its shape, the bones it is on, the cuts that reach it, and `code`, how it is worked out. */
export function print(g: BufferGeometry, skeleton: Skeleton, seams: Seams, code: string): string {
	const hash = createHash('sha256').update(code);
	for (const a of [...['position', 'skinIndex', 'skinWeight'].map((name) => g.getAttribute(name)), g.index]) if (a) hash.update(`${a.count} ${a.itemSize}`).update(new Uint8Array(a.array.buffer, a.array.byteOffset, a.array.byteLength));
	const [bones, weights] = [g.getAttribute('skinIndex').array, g.getAttribute('skinWeight').array];
	const on = new Set<number>();
	weights.forEach((w, i) => w > 0 && on.add(bones[i]));
	const order = skeleton.bones.map((b) => b.name);
	owned(skeleton, seams).forEach((mine, n) => {
		const reached = mine && [...on].filter((b) => mine.has(b)).sort((a, b) => a - b);
		if (!reached?.length) return;
		const cut = seams.cuts[n];
		hash.update(JSON.stringify([n, cut, reached, ...[cut.bone, cut.to].map((b) => skeleton.boneInverses[order.indexOf(b)].elements)]));
	});
	return hash.digest('hex');
}

export interface Baked {
	file: Uint8Array;
	/** The pieces, and those of them that had to be worked out. */
	all: string[];
	fresh: string[];
}

export interface Skin {
	name: string;
	node: string;
	geometry: BufferGeometry;
	skeleton: Skeleton;
	seams: Seams;
}

/** Every skin that comes apart in the models, each of which is `at` a path. */
export async function skins(at: (model: string) => string): Promise<Skin[]> {
	const all: Skin[] = [];
	const rigs = new Map<string, Skeleton>();
	for (const { file, seams, only, rig: of } of MODELS) {
		const root = (await new NodeIO().registerExtensions(ALL_EXTENSIONS).read(at(file))).getRoot();
		const meshes = root.listMeshes();
		for (const node of root.listNodes()) {
			const mesh = node.getMesh();
			if (!mesh || !only.test(node.getName())) continue;
			const skeleton = of ? rigs.get(of)! : rig(node);
			if (!rigs.has(file)) rigs.set(file, skeleton);
			for (const [j, p] of mesh.listPrimitives().entries()) {
				const geometry = skin(p);
				if (DRAPED.test(node.getName())) hang(geometry, skeleton, new Matrix4());
				all.push({ name: `${file} ${meshes.indexOf(mesh)} ${j}`, node: node.getName(), geometry, skeleton, seams });
			}
		}
	}
	return all;
}

/** The plans of `all`; those in `cache` are not worked out again. */
export async function bake(all: readonly Skin[], cache: string, code: string): Promise<Baked> {
	await mkdir(cache, { recursive: true });
	const plans = new Map<string, Uint32Array>();
	const fresh: string[] = [];
	const used = new Set<string>();
	for (const { name, geometry, skeleton, seams } of all) {
		const id = print(geometry, skeleton, seams, code);
		used.add(id);
		const at = join(cache, id);
		const had = await readFile(at).catch(() => null);
		const plan = had ? new Uint32Array(Uint8Array.from(had).buffer) : packed(cutting(geometry, skeleton, seams));
		plans.set(name, plan);
		if (had) continue;
		fresh.push(name);
		const part = `${at}.${randomUUID()}`;
		await writeFile(part, new Uint8Array(plan.buffer));
		await rename(part, at);
	}
	for (const id of await readdir(cache)) if (/^[0-9a-f]{64}$/.test(id) && !used.has(id)) await rm(join(cache, id), { force: true });
	return { file: bundled(plans), all: [...plans.keys()], fresh };
}
