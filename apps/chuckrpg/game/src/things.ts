import { Box3, BufferAttribute, BufferGeometry, Ray, Sphere, Vector3 } from 'three';

/** What the bake says of one thing within a house, in house-local metres. */
export interface Tag {
	id: number;
	name: string;
	x: number;
	y: number;
	z: number;
	half: number;
	high: number;
	on?: number;
	top?: number;
}

/** One thing within a merged house draw: its range of the index and its box. */
export interface Item {
	id: number;
	name: string;
	start: number;
	count: number;
	box: Box3;
}

const SIZES: [string, number][] = [
	['position', 3],
	['normal', 3],
	['uv', 2],
	['aOpen', 1],
];
/** Half the least size a thing is picked by, in metres. */
const LEAST = 0.06;
const whole = new WeakMap<BufferGeometry, Uint32Array>();

/** Every part as one indexed geometry, with the range and box of each tagged part. */
export function gather(parts: { geometry: BufferGeometry; tag?: Tag }[]): { geometry: BufferGeometry; items: Item[] } {
	let verts = 0;
	let indices = 0;
	for (const { geometry } of parts) {
		verts += geometry.getAttribute('position').count;
		indices += geometry.index ? geometry.index.count : geometry.getAttribute('position').count;
	}
	const out = SIZES.map(([, size]) => new Float32Array(verts * size));
	const index = new Uint32Array(indices);
	const items: Item[] = [];
	let base = 0;
	let at = 0;
	for (const { geometry, tag } of parts) {
		const count = geometry.getAttribute('position').count;
		SIZES.forEach(([name, size], k) => {
			const a = geometry.getAttribute(name);
			if (!a) return;
			const to = out[k]!;
			for (let i = 0; i < count; i++) for (let c = 0; c < size; c++) to[(base + i) * size + c] = a.getComponent(i, c);
		});
		const start = at;
		if (geometry.index) for (let i = 0; i < geometry.index.count; i++) index[at++] = geometry.index.getX(i) + base;
		else for (let i = 0; i < count; i++) index[at++] = base + i;
		if (tag) {
			const box = new Box3();
			const p = out[0]!;
			const v = new Vector3();
			for (let i = base; i < base + count; i++) box.expandByPoint(v.set(p[i * 3]!, p[i * 3 + 1]!, p[i * 3 + 2]!));
			items.push({ id: tag.id, name: tag.name, start, count: at - start, box });
		}
		base += count;
	}
	const geometry = new BufferGeometry();
	SIZES.forEach(([name, size], k) => geometry.setAttribute(name, new BufferAttribute(out[k]!, size)));
	geometry.setIndex(new BufferAttribute(index, 1));
	whole.set(geometry, index.slice());
	return { geometry, items };
}

const mark = (geometry: BufferGeometry, item: Item) => {
	const index = geometry.index!;
	index.addUpdateRange(item.start, item.count);
	index.needsUpdate = true;
};

/** The item alone, as a geometry of its own over the draw's own attributes. */
export function lone(geometry: BufferGeometry, item: Item): BufferGeometry {
	const was = whole.get(geometry);
	const out = new BufferGeometry();
	for (const [name] of SIZES) if (geometry.getAttribute(name)) out.setAttribute(name, geometry.getAttribute(name));
	out.setIndex(new BufferAttribute((was ?? (geometry.index!.array as Uint32Array)).slice(item.start, item.start + item.count), 1));
	out.boundingBox = item.box.clone();
	out.boundingSphere = item.box.getBoundingSphere(new Sphere());
	return out;
}

/** Takes the item out of the draw, leaving the draw one call. */
export function hide(geometry: BufferGeometry, item: Item): void {
	const was = whole.get(geometry);
	if (!was || !item.count) return;
	const a = geometry.index!.array as Uint32Array;
	const first = was[item.start]!;
	let same = true;
	for (let i = item.start; i < item.start + item.count; i++) if (a[i] !== first) same = false;
	if (same) return;
	a.fill(first, item.start, item.start + item.count);
	mark(geometry, item);
}

/** Puts a hidden item back as it was gathered. */
export function show(geometry: BufferGeometry, item: Item): void {
	const was = whole.get(geometry);
	if (!was || !item.count) return;
	const a = geometry.index!.array as Uint32Array;
	let same = true;
	for (let i = item.start; i < item.start + item.count; i++) if (a[i] !== was[i]) same = false;
	if (same) return;
	a.set(was.subarray(item.start, item.start + item.count), item.start);
	mark(geometry, item);
}

const ray = new Ray();
const padded = new Box3();
const hit = new Vector3();
const centre = new Vector3();
const size = new Vector3();

/** Where the ray enters the item's box, padded so the least of things is still met, or Infinity. */
function enters(item: Item): number {
	item.box.getCenter(centre);
	item.box.getSize(size).multiplyScalar(0.5);
	size.set(Math.max(size.x, LEAST), Math.max(size.y, LEAST), Math.max(size.z, LEAST));
	padded.min.copy(centre).sub(size);
	padded.max.copy(centre).add(size);
	return ray.intersectBox(padded, hit) ? hit.distanceTo(ray.origin) : Infinity;
}

/** How much room an item's box takes. */
export const bulk = ({ box: { min, max } }: { box: Box3 }) => (max.x - min.x) * (max.y - min.y) * (max.z - min.z);

/** The item the ray meets first within reach, leaving out those hidden, and how far along; of what stands within that, as fruit in a basket, the least the ray meets. */
export function pick(items: readonly Item[], origin: Vector3, way: Vector3, reach: number, hidden?: ReadonlySet<number>): { item: Item; far: number } | null {
	ray.origin.copy(origin);
	ray.direction.copy(way).normalize();
	let [first, near]: [Item | null, number] = [null, Infinity];
	for (const item of items) {
		if (hidden?.has(item.id)) continue;
		const far = enters(item);
		if (far <= reach && far < near) [first, near] = [item, far];
	}
	if (!first) return null;
	let [best, least, at] = [first, bulk(first), near];
	for (const item of items) {
		if (item === first || hidden?.has(item.id) || !first.box.containsPoint(item.box.getCenter(centre)) || bulk(item) >= least) continue;
		const far = enters(item);
		if (far <= reach) [best, least, at] = [item, bulk(item), far];
	}
	return { item: best, far: at };
}

/** Whether a line along the ground from `a` to `b` goes through any of `walls`, each a box `w` by `d` about its middle turned by `yaw`; not one `b` is in, as a thing on a shelf built into it. */
export function walled(walls: readonly { x: number; z: number; yaw: number; w: number; d: number }[], a: { x: number; z: number }, b: { x: number; z: number }): boolean {
	return walls.some(({ x, z, yaw, w, d }) => {
		const [c, s] = [Math.cos(yaw), Math.sin(yaw)];
		const local = (p: { x: number; z: number }) => [(p.x - x) * c - (p.z - z) * s, (p.x - x) * s + (p.z - z) * c];
		const [from, to] = [local(a), local(b)];
		if (Math.abs(to[0]) <= w / 2 && Math.abs(to[1]) <= d / 2) return false;
		let [t0, t1] = [0, 1];
		for (const [k, half] of [[0, w / 2], [1, d / 2]] as const) {
			const step = to[k] - from[k];
			if (Math.abs(step) < 1e-9) {
				if (Math.abs(from[k]) > half) return false;
				continue;
			}
			const [u, v] = [(-half - from[k]) / step, (half - from[k]) / step];
			[t0, t1] = [Math.max(t0, Math.min(u, v)), Math.min(t1, Math.max(u, v))];
			if (t0 > t1) return false;
		}
		return true;
	});
}
