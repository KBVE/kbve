import { BufferAttribute, BufferGeometry, Mesh, Vector3 } from 'three';
import type { Skin } from './decal';
import type { Face, Struck } from './room';
import { Shell, type Stood } from './shell';
import { KINDS, WOOD, type Shape } from './tree';
import { HAMLET, floor, stopped, sunk, woods, type Tree } from './valley';

/** How high up a tree blood is looked for on its bark, in metres, and how far off the round it is stopped by that may be. */
const STEM = 5;
const BARK = 0.35;
/** Half the side of what a stain lies on where that is not known better, and how far off its face it is kept, in metres. */
const WIDE = 1.5;
const OFF = 0.006;

const shells = new Map<number, { shell: Shell; on: Stood }>();
const timbers = new Map<number, Shell>();
/** What is still being taken in, a part of it each time. */
const works: Generator<void>[] = [];

/** Has house `i` of the village be struck as it is drawn, made of `shell`. */
export function raised(i: number, shell: Shell): void {
	const { x, z, yaw } = HAMLET[i];
	shells.set(i, { shell, on: { x, y: floor(i), z, yaw } });
}
/** Takes in what something is made of, over the frames to come. */
export function take(meshes: readonly Mesh[], top?: number): Shell {
	const shell = new Shell();
	works.push(shell.take(meshes, top));
	return shell;
}
/** Goes on with what is being taken in, for no more than `most` milliseconds. */
export function build(most = 1): void {
	const from = performance.now();
	while (works.length && performance.now() - from < most) if (works[0].next().done) works.shift();
}
/** Takes in the wood of a kind of tree, as it is drawn near by. What lies in the woods has kinds past those of trees, and is not taken in. */
export function timber(kind: number, { position, lie, index }: Shape): void {
	if (timbers.has(kind) || !KINDS[kind] || KINDS[kind].build === 'bush') return;
	const wood = index.filter((_, i) => lie[index[i - (i % 3)] * 2] <= WOOD / 2);
	timbers.set(kind, take([new Mesh(new BufferGeometry().setAttribute('position', new BufferAttribute(position, 3)).setIndex(new BufferAttribute(wood, 1)))], STEM));
}

let [of, stand]: [Tree[] | null, Map<string, Tree>] = [null, new Map()];
const treeAt = (x: number, z: number): Tree | undefined => {
	const all = woods();
	if (all !== of) [of, stand] = [all, new Map(all.map((t) => [`${t.x},${t.z}`, t]))];
	return stand.get(`${x},${z}`);
};

/** A flat face about a place, under the open sky. */
const slab = (at: Vector3, normal: Vector3): Skin => (_lo, _hi, each) => {
	const u = new Vector3(normal.z, normal.x, normal.y).cross(normal).normalize().multiplyScalar(WIDE);
	const v = normal.clone().cross(u);
	const corners = [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([a, b]) => at.clone().addScaledVector(u, a).addScaledVector(v, b).addScaledVector(normal, OFF));
	const g = new BufferGeometry().setFromPoints(corners);
	g.setAttribute('normal', new BufferAttribute(new Float32Array(corners.flatMap(() => normal.toArray())), 3));
	g.setAttribute('uv', new BufferAttribute(new Float32Array([1, 0, 1, 0, 1, 0, 1, 0]), 2));
	each(g.setIndex([0, 1, 2, 0, 2, 3]), null, [0, 3], 0.02, 0.02);
};
/** What swings or is gone through keeps no blood. */
const none: Skin = () => {};

/** Where something in flight lands in the valley: on the ground, a house as it is drawn, a trunk or whatever else stands there. */
export const struck: Struck = (from, to) => {
	const long = from.distanceTo(to);
	const near = [...shells].filter(([, { shell, on }]) => shell.whole && Math.hypot(on.x - from.x, on.z - from.z) < shell.reach + long);
	const drawn = new Set(near.map(([i]) => i));
	const box = stopped(from, to, drawn);
	let best: Pick<Face, 'at' | 'normal' | 'of' | 'skin' | 'soft'> | null = null;
	if (box) {
		const tree = box.round && box.round.y === undefined ? treeAt(box.round.x, box.round.z) : undefined;
		const wood = tree && timbers.get(tree.kind);
		best = { at: box.at, normal: box.normal, of: box.of, soft: !!box.round && !tree, skin: box.of ? none : wood?.whole ? wood.skin(tree!, box.normal, BARK) : slab(box.at, box.normal) };
	}
	for (const [, { shell, on }] of near) best = shell.struck(from, best?.at ?? to, on) ?? best;
	const soil = sunk(from, best?.at ?? to);
	if (soil) best = { ...soil, soft: true };
	return best && { ...best, lo: best.at, hi: best.at };
};
