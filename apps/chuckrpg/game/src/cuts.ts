import type { BufferGeometry, Skeleton, SkinnedMesh } from 'three';
import type { GLTF } from 'three/addons/loaders/GLTFLoader.js';
import { opened, type Plan } from './cutting';
import { Anatomy, type Seams } from './sever';

/** Plans by name in one file: how long the list of them is, the list, and then the numbers of each. */
export function bundled(plans: ReadonlyMap<string, Uint32Array>): Uint8Array {
	const names = JSON.stringify([...plans].map(([name, p]) => [name, p.length]));
	const list = new TextEncoder().encode(names.padEnd(Math.ceil(names.length / 4) * 4));
	const out = new Uint8Array(4 + list.length + [...plans.values()].reduce((n, p) => n + p.byteLength, 0));
	out.set(new Uint8Array(Uint32Array.of(list.length).buffer));
	out.set(list, 4);
	let at = 4 + list.length;
	for (const p of plans.values()) {
		out.set(new Uint8Array(p.buffer, p.byteOffset, p.byteLength), at);
		at += p.byteLength;
	}
	return out;
}

export function unbundled(file: ArrayBuffer): Map<string, Uint32Array> {
	const [long] = new Uint32Array(file, 0, 1);
	const list = JSON.parse(new TextDecoder().decode(new Uint8Array(file, 4, long))) as [string, number][];
	let at = 4 + long;
	return new Map(list.map(([name, n]) => [name, new Uint32Array(file, (at += n * 4) - n * 4, n)]));
}

let all: Promise<Map<string, Uint32Array>> | undefined;
/** How a skin comes apart, and which of the triangles that was worked out for it has, if not all. */
interface Known {
	plan: Plan;
	only?: ReadonlySet<number>;
}
const plans = new WeakMap<BufferGeometry, Known>();

/** The file the build made of them. Without it each is worked out when it is first needed. */
async function fetched(): Promise<Map<string, Uint32Array>> {
	const { default: url } = await import('virtual:cuts');
	const got = await fetch(url, { signal: AbortSignal.timeout(20_000) });
	if (!got.ok) throw new Error(`${url}: ${got.status}`);
	return unbundled(await got.arrayBuffer());
}

/** Fetches the plans, once. */
export const ready = () => (all ??= fetched().catch((e) => (console.warn('no cuts', e), new Map())));

/** Has the skins of the model `file` known by the plans that were made of them. */
export async function known(file: string, { scene, parser }: GLTF): Promise<void> {
	const of = await ready();
	scene.traverse((o) => {
		if (!(o as SkinnedMesh).isMesh) return;
		const at = parser.associations.get(o) as { meshes?: number; primitives?: number } | undefined;
		const plan = at?.meshes !== undefined && of.get(`${file} ${at.meshes} ${at.primitives ?? 0}`);
		if (plan) plans.set((o as SkinnedMesh).geometry, { plan: opened(plan) });
	});
}

/** How a skin comes apart, worked out now if the build did not. */
export function anatomy(g: BufferGeometry, skeleton: Skeleton, seams?: Seams): Anatomy {
	const { plan, only } = plans.get(g) ?? {};
	return new Anatomy(g, skeleton, seams, plan, only);
}

/** Has `made`, the skin `of` with its corners moved or with `only` some of its triangles, come apart as that does. */
export function like(made: BufferGeometry, of: BufferGeometry, only?: ReadonlySet<number>): BufferGeometry {
	const its = plans.get(of);
	if (its) plans.set(made, only ? { ...its, only } : its);
	return made;
}
