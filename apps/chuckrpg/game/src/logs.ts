import { Vector3 } from 'three';
import { chance } from './masonry';
import { BARK, WOOD, type Shape } from './tree';

/** One shape of what lies in the woods: a log so long, or for none the stump of a tree so high, and how wide it is from its middle at its thick end, in metres. */
export interface Log {
	seed: number;
	long: number;
	high: number;
	wide: number;
}
export const LOGS: readonly Log[] = [
	{ seed: 1, long: 4.6, high: 0, wide: 0.33 },
	{ seed: 2, long: 6.2, high: 0, wide: 0.4 },
	{ seed: 3, long: 3.2, high: 0, wide: 0.27 },
	{ seed: 4, long: 0, high: 0.5, wide: 0.38 },
	{ seed: 5, long: 0, high: 0.95, wide: 0.31 },
];
/** How much of its width at its thick end a log has left at its thin one, and how far its middle is over the ground, as a share of its width. */
const TAPER = 0.72;
const LIES = 0.72;
/** How far about its middle a stump's foot spreads, as a share of its width. */
const SPREADS = 1.5;

/** The rounds that stop whoever walks into one of size 1 that is not turned: along x, how far from its middle, how wide and how high. */
export function rounds({ long, high, wide }: Log): { off: number; r: number; top: number }[] {
	if (!long) return [{ off: 0, r: wide * 1.1, top: high }];
	const n = Math.ceil(long / (wide * 1.5));
	return Array.from({ length: n }, (_, i) => {
		const t = (i + 0.5) / n;
		const r = wide * (1 + (TAPER - 1) * t);
		return { off: (t - 0.5) * long, r, top: wide * LIES + r };
	});
}

/** Makes shapes out of tubes of bark. What is in `grain` is that it follows the ground, how much light reaches it, and past 1 that it is bare wood, broken or cut. */
function wood(wide: number) {
	const [position, normal, lie, grain, index]: number[][] = [[], [], [], [], []];
	const add = (p: Vector3, n: Vector3, u: number, v: number, light: number) => {
		position.push(p.x, p.y, p.z);
		normal.push(n.x, n.y, n.z);
		lie.push(WOOD + u, v);
		grain.push(-1, light, 0);
		return position.length / 3 - 1;
	};
	const quads = (from: number, sides: number) => {
		for (let k = 0; k < sides; k++) index.push(...[0, 1, sides + 1, 1, sides + 2, sides + 1].map((c) => from + k + c));
	};
	/** A tube of bark along `way`, from `at`, `side` across it; `width` and `past` are its own at each corner. */
	const tube = (at: Vector3, way: Vector3, side: Vector3, much: number, rows: number, sides: number, width: (t: number, k: number) => number, past: (t: number, k: number) => number, light = 0.75) => {
		const other = way.clone().cross(side);
		const about = Math.max(1, Math.round((wide * Math.PI * 2) / BARK)) * BARK;
		let first = 0;
		for (let i = 0; i <= rows; i++)
			for (let k = 0; k <= sides; k++) {
				const [t, a] = [i / rows, (k / sides) * Math.PI * 2];
				const off = side.clone().multiplyScalar(Math.cos(a)).addScaledVector(other, Math.sin(a));
				const along = t * much + past(t, k % sides);
				const n = add(at.clone().addScaledVector(way, along).addScaledVector(off, width(t, k % sides)), off, (k / sides) * about, along, light);
				if (i && !k) quads(n - sides - 1, sides);
				if (i === rows && !k) first = n;
			}
		return first;
	};
	/** Closes a tube at the corners from `rim`, its wood sunk `deep` in, facing `way`. */
	const close = (rim: number, sides: number, way: Vector3, deep: number) => {
		const all = Array.from({ length: sides }, (_, k) => new Vector3().fromArray(position, (rim + k) * 3));
		const middle = all.reduce((sum, p) => sum.add(p), new Vector3()).divideScalar(sides);
		const put = (p: Vector3) => add(p, way, p.distanceTo(middle), 0, 2);
		const heart = put(middle.clone().addScaledVector(way, -deep));
		const ring = all.map((p) => put(p.clone()));
		ring.forEach((a, k) => index.push(a, ring[(k + 1) % sides], heart));
	};
	const shape = (): Shape => ({ position: new Float32Array(position), normal: new Float32Array(normal), lie: new Float32Array(lie), grain: new Float32Array(grain), index: new Uint16Array(index) });
	return { position, tube, close, shape };
}
const [ahead, up, aside] = [new Vector3(1, 0, 0), new Vector3(0, 1, 0), new Vector3(0, 0, 1)];

/** One of them in metres, `fine` or as it is far off. */
export function log({ seed, long, high, wide }: Log, fine: boolean): Shape {
	const own = (n: number, salt: number) => chance(n, seed, 300 + salt);
	const { position, tube, close, shape } = wood(wide);
	const sides = fine ? 10 : 6;
	if (!long) {
		const rows = fine ? 4 : 2;
		const lobes = (k: number) => 0.75 + 0.5 * own(k, 1);
		const rim = tube(new Vector3(0, -0.35, 0), up, aside, high + 0.35, rows, sides, (t, k) => wide * (1 + (SPREADS * lobes(k) - 1) * (1 - t) ** 3), (t, k) => (t === 1 ? (own(k, 2) - 0.5) * (high > 0.7 ? 0.5 : 0.06) : 0), 0.7);
		close(rim, sides, up, high > 0.7 ? 0.16 : 0.02);
	} else {
		const rows = Math.ceil(long / (fine ? 0.55 : 1.6));
		const width = (t: number, k: number) => wide * (1 + (TAPER - 1) * t) * (0.93 + 0.14 * own(k + Math.round(t * rows) * 20, 3));
		const from = new Vector3(-long / 2, wide * LIES, 0);
		const jags = (t: number, k: number) => (t === 0 || t === 1 ? (own(k + t * 40, 4) - 0.5) * 0.36 : 0);
		const start = position.length / 3;
		const end = tube(from, ahead, aside, long, rows, sides, width, jags);
		close(end, sides, ahead, 0.18);
		close(start, sides, ahead.clone().negate(), 0.22);
		// What is left of its boughs.
		for (let b = 0; fine && b < 3; b++) {
			const t = 0.25 + 0.25 * b + 0.12 * own(b, 5);
			const turn = (own(b, 6) - 0.5) * 2.4;
			const way = new Vector3(0.5, Math.cos(turn), Math.sin(turn)).normalize();
			const across = way.clone().cross(ahead).normalize();
			const thick = wide * (0.2 + 0.12 * own(b, 7));
			const at = from.clone().addScaledVector(ahead, long * t);
			const much = wide + 0.25 + 0.4 * own(b, 8);
			close(tube(at, way, across, much, 1, 5, (s) => thick * (1 - 0.35 * s), (s, k) => (s === 1 ? (own(k + b * 9, 9) - 0.5) * 0.12 : 0)), 5, way, 0.02);
		}
	}
	return shape();
}

/** A branch that came down: how long and how wide it is, in metres. It lies flat, and nothing is stopped by it. */
export interface Branch {
	seed: number;
	length: number;
	wide: number;
}
export const BRANCHES: readonly Branch[] = [
	{ seed: 21, length: 2.1, wide: 0.045 },
	{ seed: 22, length: 1.4, wide: 0.032 },
	{ seed: 23, length: 0.8, wide: 0.022 },
];
export function branch({ seed, length, wide }: Branch, fine: boolean): Shape {
	const own = (n: number, salt: number) => chance(n, seed, 320 + salt);
	const { tube, close, shape } = wood(wide);
	/** One stroke of it in pieces that bend, and what goes off to its sides. */
	const stroke = (at: Vector3, turn: number, much: number, thick: number, n: number, deep: number) => {
		const [sides, pieces] = fine ? [5 - deep, deep < 2 ? 3 : 1] : [3, 2];
		for (let i = 0; i < pieces; i++) {
			const bent = turn + (own(n + i, 1) - 0.5) * 0.7;
			const way = new Vector3(Math.cos(bent), (own(n + i, 2) - 0.45) * 0.16, Math.sin(bent)).normalize();
			const [from, to] = [i / pieces, (i + 1) / pieces];
			const across = way.clone().cross(up).normalize();
			const rim = tube(at, way, across, much / pieces, 1, sides, (t) => thick * (1 - 0.75 * (from + (to - from) * t)), () => 0, 0.7);
			if (!i && !deep) close(rim - sides - 1, sides, way.clone().negate(), 0);
			at = at.clone().addScaledVector(way, much / pieces);
			at.y = Math.max(thick * 0.6, at.y);
			if (deep < (fine ? 2 : 1)) stroke(at, bent + (i % 2 ? 1 : -1) * (0.5 + own(n + i, 3) * 0.5), much * (0.42 - 0.08 * i), thick * 0.55, n * 5 + i + 7, deep + 1);
		}
	};
	stroke(new Vector3(-length / 2, wide * 0.8, 0), 0, length, wide, 1, 0);
	return shape();
}
