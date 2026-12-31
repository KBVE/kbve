import { Line3, Matrix4, Vector3, type BufferGeometry, type Object3D, type Skeleton } from 'three';
import type { Cut, Seams } from './sever';

/**
 * How a skin comes apart, worked out from where its corners rest and what bones they are on. The build does so ahead of
 * time (cuts.vite.ts), as it takes up to a third of a second. It fits the same skin with its corners moved.
 */
export interface Plan {
	/** How many corners and triangles the skin has. */
	corners: number;
	whole: number;
	/** New corners, each on the edge between two before it, and how far along that. */
	edges: Uint32Array;
	along: Float32Array;
	/** The triangles once cut, three corners each; the limbs each goes with, as bits; and which of the skin's it is of. */
	triangles: Uint32Array;
	goes: Uint32Array;
	from: Uint32Array;
	/** The edges of each cut that is open, as two corners and the triangle of the skin they are on, and the way out along the limb there. */
	rims: { cut: number; way: [number, number, number]; edges: Uint32Array }[];
}

/** The two places a cut lies between, where `stands` has its bones. */
export function ends({ bone, to, part }: Cut, stands: (bone: string) => Matrix4): [Vector3, Vector3] {
	if (part) return [part.from, part.tip].map((p) => new Vector3(...p).applyMatrix4(stands(bone))) as [Vector3, Vector3];
	return [bone, to].map((b) => new Vector3().setFromMatrixPosition(stands(b))) as [Vector3, Vector3];
}

/** For each cut, the bones that go with it, or null where the skeleton has not the bones it is between. */
export function owned({ bones }: Skeleton, { cuts }: Seams): (Set<number> | null)[] {
	const order = bones.map((b) => b.name);
	return cuts.map((j) => {
		if (!order.includes(j.bone) || !order.includes(j.to)) return null;
		const all = new Set<number>();
		(bones[order.indexOf(j.bone)] as Object3D).traverse((o) => all.add(order.indexOf(o.name)));
		return all;
	});
}

interface Triangle {
	at: number[];
	goes: number;
	from: number;
}

const key = (p: number[]) => p.map((v) => Math.round(v * 1e5)).join();

/** The edges between the triangles that go with `bit` and those that stay. */
function torn(cut: Triangle[], places: number[][], bit: number): number[][] {
	const place = (i: number) => key(places[i]);
	const edges = (goes: boolean) => cut.filter((t) => !!(t.goes & bit) === goes).flatMap(({ at, from }) => [0, 1, 2].map((k) => [at[k], at[(k + 1) % 3], from]));
	const stay = new Set(edges(false).flatMap(([a, b]) => [`${place(a)}|${place(b)}`, `${place(b)}|${place(a)}`]));
	return edges(true).filter(([a, b]) => stay.has(`${place(a)}|${place(b)}`));
}

export function cutting(geometry: BufferGeometry, skeleton: Skeleton, seams: Seams): Plan {
	const { cuts } = seams;
	const [position, bones, weights] = ['position', 'skinIndex', 'skinWeight'].map((name) => geometry.getAttribute(name));
	const places = Array.from({ length: position.count }, (_, i) => [0, 1, 2].map((k) => position.getComponent(i, k)));
	const skins = Array.from({ length: position.count }, (_, i) => {
		const skin = new Map<number, number>();
		for (let k = 0; k < weights.itemSize; k++) {
			const [bone, w] = [bones.getComponent(i, k), weights.getComponent(i, k)];
			if (w > 0) skin.set(bone, (skin.get(bone) ?? 0) + w);
		}
		return skin;
	});
	const [edges, along]: number[][] = [[], []];
	const rims: Plan['rims'] = [];
	const { index } = geometry;
	const whole = (index ?? position).count / 3;
	let cut: Triangle[] = Array.from({ length: whole }, (_, t) => ({ at: [0, 1, 2].map((k) => (index ? index.getX(t * 3 + k) : t * 3 + k)), goes: 0, from: t }));
	const order = skeleton.bones.map((b) => b.name);
	const rest = (name: string) => skeleton.boneInverses[order.indexOf(name)].clone().invert();
	const own = owned(skeleton, seams);
	cuts.forEach((j, n) => {
		const mine = own[n];
		if (!mine) return;
		const [from, to] = ends(j, rest);
		const axis = new Line3(from.clone(), to.clone());
		const way = to.sub(from);
		const middle = from.addScaledVector(way, j.at);
		way.normalize();
		const aside = new Vector3(0, 0, 1).cross(way).normalize();
		way.multiplyScalar(Math.cos(j.slant)).addScaledVector(aside, Math.sin(j.slant));
		const near = (p: number[]) => {
			const at = new Vector3(...p);
			return axis.closestPointToPoint(at, false, new Vector3()).distanceTo(at);
		};
		let any = false;
		const part = skins.map((skin, i) => {
			let on = 0;
			for (const [bone, w] of skin) if (mine.has(bone)) on += w;
			const is = on > 0.5 && (!j.part || near(places[i]) < j.part.wide);
			any ||= is;
			return is;
		});
		// Most of what is worn, and all hair, is on few of the limbs.
		if (!any) return;
		const past = places.map(([x, y, z]) => (j.whole ? 1 : (x - middle.x) * way.x + (y - middle.y) * way.y + (z - middle.z) * way.z));
		const halves = new Map<string, number>();
		const half = (a: number, b: number) => {
			const at = a < b ? `${a},${b}` : `${b},${a}`;
			if (!halves.has(at)) {
				const t = past[a] / (past[a] - past[b]);
				const skin = new Map<number, number>();
				for (const [i, share] of [[a, 1 - t], [b, t]]) for (const [bone, w] of skins[i]) skin.set(bone, (skin.get(bone) ?? 0) + w * share);
				skins.push(skin);
				halves.set(at, places.push(places[a].map((v, k) => v + (places[b][k] - v) * t)) - 1);
				edges.push(a, b);
				along.push(t);
			}
			return halves.get(at)!;
		};
		const rim: number[][] = [];
		const next: Triangle[] = [];
		for (const t of cut) {
			const off = t.at.map((i) => past[i] > 0 && part[i]);
			const many = off.filter(Boolean).length;
			const goes = t.goes | (1 << n);
			if (many === 0) next.push(t);
			else if (many === 3) next.push({ ...t, goes });
			else {
				// The one corner on its own side, then the others, the same way round.
				const k = off.findIndex((o) => o === (many === 1));
				const [a, b, c] = [0, 1, 2].map((i) => t.at[(k + i) % 3]);
				if (past[a] > 0 === past[b] > 0 || past[a] > 0 === past[c] > 0) {
					next.push({ ...t, goes: many > 1 ? goes : t.goes });
					continue;
				}
				const [ab, ac] = [half(a, b), half(a, c)];
				const [tip, stub] = many === 1 ? [goes, t.goes] : [t.goes, goes];
				const { from } = t;
				next.push({ at: [a, ab, ac], goes: tip, from }, { at: [ab, b, c], goes: stub, from }, { at: [ab, c, ac], goes: stub, from });
				rim.push(many === 1 ? [ab, ac, from] : [ac, ab, from]);
			}
		}
		cut = next;
		if (j.whole) rim.push(...torn(cut, places, 1 << n));
		if (rim.length) rims.push({ cut: n, way: way.toArray(), edges: Uint32Array.from(rim.flat()) });
	});
	return {
		corners: position.count,
		whole,
		edges: Uint32Array.from(edges),
		along: Float32Array.from(along),
		triangles: Uint32Array.from(cut.flatMap((t) => t.at)),
		goes: Uint32Array.from(cut, (t) => t.goes),
		from: Uint32Array.from(cut, (t) => t.from),
		rims,
	};
}

/** Whether a plan can be of this skin, going by how much there is of it. */
export const suits = (plan: Plan, geometry: BufferGeometry): boolean =>
	plan.corners === geometry.getAttribute('position').count && plan.whole === (geometry.index ?? geometry.getAttribute('position')).count / 3;

/** A plan as numbers of four bytes each. */
export function packed(p: Plan): Uint32Array {
	const out: number[] = [p.corners, p.whole, p.along.length, p.goes.length, p.rims.length];
	const floats = (of: ArrayLike<number>) => out.push(...new Uint32Array(Float32Array.from(of).buffer));
	const all = (of: Uint32Array) => of.forEach((v) => out.push(v));
	all(p.edges);
	for (const v of p.along) floats([v]);
	for (const of of [p.triangles, p.goes, p.from]) all(of);
	for (const r of p.rims) {
		out.push(r.cut, r.edges.length);
		floats(r.way);
		all(r.edges);
	}
	return Uint32Array.from(out);
}

/** The plan that `packed` made these of. */
export function opened(data: Uint32Array): Plan {
	let at = 5;
	const take = (n: number) => data.subarray(at, (at += n));
	const floats = (n: number) => {
		const some = take(n);
		return new Float32Array(some.buffer, some.byteOffset, n);
	};
	const [corners, whole, halves, triangles, rims] = data;
	return {
		corners,
		whole,
		edges: take(halves * 2),
		along: floats(halves),
		triangles: take(triangles * 3),
		goes: take(triangles),
		from: take(triangles),
		rims: Array.from({ length: rims }, () => {
			const [cut, many] = take(2);
			const way = Array.from(floats(3)) as [number, number, number];
			return { cut, way, edges: take(many) };
		}),
	};
}
