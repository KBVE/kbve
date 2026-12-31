// Ivy: how it climbs whatever it is given to climb, and what it is drawn as. bake/houses.mjs runs this too, so it imports nothing of the game's.
import { BufferAttribute, BufferGeometry, CatmullRomCurve3, DataTexture, Vector3 } from 'three';

/** Where a climber takes hold: a place at the foot of a wall and the way out of it. */
export interface Root {
	at: Vector3;
	out: Vector3;
}
/** How far a look from `from` along the unit `way` goes before it meets what is climbed; nothing or less where it meets none. */
export type Look = (from: Vector3, way: Vector3) => number;
/** A plant grown, in metres. A stem is `[x, y, z, half its width]` for each joint, with `out` its wall's way out; a spray is `[x, y, z, roll, half its side, lean, tile]` from its middle. */
export interface Climber {
	out: [number, number];
	stems: number[][];
	sprays: number[][];
}

/** The picture: four kinds of spray, two by two, painted `LOOKS` times over side by side, above a band of bark. */
const SPRAY = 128;
const LOOKS = 2;
const BARK = 32;
/** How many clear rows part the bark from the sprays over it. */
const CLEAR = 4;
const PAGE = { wide: SPRAY * 2 * LOOKS, high: SPRAY * 2 + BARK };
export const Spray = { deep: 0, full: 1, thin: 2, tip: 3 } as const;
/** How wide a texel is, in metres, on a spray at its full size. */
const TEXEL = 0.0045;
const HALF = (SPRAY * TEXEL) / 2;

const STEP = 0.14;
/** How far off the wall a look is begun, and how far the wall may step in or out between two joints. */
const AWAY = 1;
const JUMP = 0.1;
/** How far from straight up it is ever turned, in radians. */
const BENDS = 1.5;
/** How near each other two sprays of one layer may be, by the size of the lesser. */
const APART = { deep: 0.55, full: 0.42 };
/** How long a twig is at most. */
const TWIG = 0.4;
/** How far off the wall each layer lies. */
const OFF = { stem: 0.012, deep: 0.03, full: 0.07 };

/** The same numbers, 0 to 1, for the same `seed`. */
export function random(seed: number): () => number {
	let a = seed >>> 0;
	return () => {
		a = (a + 0x6d2b79f5) >>> 0;
		let t = Math.imul(a ^ (a >>> 15), 1 | a);
		t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
	};
}

const round = (n: number) => Math.round(n * 1000) / 1000;

/** One plant, grown from `root` about `high` metres up what `look` finds, turning aside from where there is no wall and where `barred`. */
export function grow(root: Root, high: number, look: Look, seed: number, barred: (at: Vector3) => boolean = () => false): Climber {
	const roll = random(seed);
	const { at: foot, out } = root;
	const along = new Vector3(out.z, 0, -out.x);
	const into = out.clone().negate();
	const wall = (u: number, y: number): { at: Vector3; deep: number } | null => {
		const from = foot.clone().addScaledVector(along, u).addScaledVector(out, AWAY).setY(y);
		const t = look(from, into);
		if (!(t > 0)) return null;
		const at = from.addScaledVector(into, t);
		return barred(at) ? null : { at, deep: t - AWAY };
	};

	interface Joint { u: number; y: number; deep: number; at: Vector3 }
	/** `holds` is how many of its joints it needs to reach its last branch or its runner. */
	interface Shoot { joints: Joint[]; from: number; heads: number; holds: number; off?: { shoot: Shoot; joint: number } }
	const shoots: Shoot[] = [];
	const shoot = (u: number, y: number, deep: number, heads: number, long: number, from: number, order: number, off?: Shoot['off']) => {
		const first = wall(u, y);
		if (!first || Math.abs(first.deep - deep) > JUMP) return;
		const joints: Joint[] = [{ u, y, ...first }];
		const own: Shoot = { joints, from, heads, holds: 0, off };
		const lean = heads;
		let side = roll() < 0.5 ? 1 : -1;
		for (let gone = STEP; gone < long; gone += STEP) {
			const last = joints[joints.length - 1];
			// It wanders, and comes back to the way it set out, more upright the further it is.
			heads += (roll() - 0.5) * 0.7 + (lean * 0.6 - heads) * 0.16;
			let next: Joint | null = null;
			for (const turn of [0, 0.5, -0.5, 1, -1, 1.4, -1.4]) {
				const h = heads + turn;
				if (Math.abs(h) > BENDS) continue;
				const [nu, ny] = [last.u + Math.sin(h) * STEP, last.y + Math.cos(h) * STEP];
				const met = wall(nu, ny);
				if (!met || Math.abs(met.deep - last.deep) > JUMP) continue;
				[next, heads] = [{ u: nu, y: ny, ...met }, h];
				break;
			}
			if (!next) break;
			joints.push(next);
			if (order < 2 && gone > 0.35 && roll() < 0.3) {
				side = -side;
				shoot(next.u, next.y, next.deep, heads + side * (0.5 + roll() * 0.6), (long - gone) * (0.35 + roll() * 0.4), from + gone, order + 1, { shoot: own, joint: joints.length });
			}
		}
		own.heads = heads;
		if (joints.length > 2) shoots.push(own);
	};
	const base = wall(0, foot.y + 0.2);
	const leaders = 3 + Math.floor(roll() * 3);
	if (base)
		for (let k = 0; k < leaders; k++) {
			const fan = leaders > 1 ? (k / (leaders - 1)) * 2 - 1 : 0;
			shoot(fan * 0.16, foot.y, base.deep, fan * 0.6 + (roll() - 0.5) * 0.3, high * (1 - Math.abs(fan) * 0.35) * (0.75 + roll() * 0.35), 0, 0);
		}

	const sprays: number[][] = [];
	const laid: { u: number; y: number; half: number; layer: number }[] = [];
	const lay = (u: number, y: number, tile: number, half: number, turned: number): boolean => {
		const layer = tile === Spray.deep ? 0 : 1;
		const apart = layer ? APART.full : APART.deep;
		if (laid.some((o) => o.layer === layer && Math.hypot(o.u - u, o.y - y) < apart * 2 * Math.min(half, o.half))) return false;
		const met = wall(u, y);
		if (!met) return false;
		// It lies on what stands furthest out under it, and not out over a corner or an opening.
		let near = met.deep;
		let held = 0;
		for (const [a, b] of [[-1, -1], [1, -1], [1, 1], [-1, 1]]) {
			const c = wall(u + a * half * 0.7, y + b * half * 0.7);
			if (!c || Math.abs(c.deep - met.deep) > JUMP) continue;
			near = Math.min(near, c.deep);
			held++;
		}
		if (held < 3 || y - half < foot.y - 0.15) return false;
		laid.push({ u, y, half, layer });
		const p = met.at.addScaledVector(out, met.deep - near + (tile === Spray.tip ? OFF.stem : layer ? OFF.full * (0.7 + roll() * 0.6) : OFF.deep * (0.8 + roll() * 0.4)));
		sprays.push([p.x, p.y, p.z, turned, half, tile === Spray.tip ? 0 : layer ? 0.16 + roll() * 0.26 : 0.06, tile].map(round));
		return true;
	};
	// Tips first, so that nothing crowds them out.
	for (const shoot of shoots) {
		const { joints } = shoot;
		const end = joints[joints.length - 1];
		const half = HALF * (0.6 + roll() * 0.25);
		// Its stalk goes on from the stem's end, the way that was going.
		const last = joints[joints.length - 2];
		const way = Math.atan2(end.u - last.u, end.y - last.y);
		if (lay(end.u + Math.sin(way) * half * 0.9, end.y + Math.cos(way) * half * 0.9, Spray.tip, half, way)) shoot.holds = joints.length;
	}
	for (const { joints, from } of shoots)
		joints.forEach(({ u, y }, k) => {
			const left = (joints.length - 1 - k) * STEP;
			// Old growth is thick and spreads; the young end is a thread of small leaves.
			const age = Math.min(1, left / 1.3) * (1 - 0.35 * Math.min(1, (from + k * STEP) / high));
			const spread = 0.04 + age * 0.24;
			const some = (tile: number, half: number) => lay(u + (roll() * 2 - 1) * spread, y + (roll() * 2 - 1) * spread * 0.6, tile, half, (roll() - 0.5) * 0.6);
			if (age > 0.55) some(Spray.deep, HALF * (0.65 + age * 0.35));
			for (let n = 0; n < 1 + age * 3; n++) some(age > 0.45 && roll() < 0.6 ? Spray.full : Spray.thin, HALF * (0.55 + age * 0.4) * (0.85 + roll() * 0.3));
		});

	// None goes on bare past its last leaves, but where it branches; a branch comes before what it is off.
	const clad = shoots.filter((shoot) => {
		const { joints, off } = shoot;
		while (joints.length > shoot.holds && !laid.some((o) => Math.hypot(o.u - joints[joints.length - 1].u, o.y - joints[joints.length - 1].y) < o.half * 0.8)) joints.pop();
		if (joints.length < 2) return false;
		if (off) off.shoot.holds = Math.max(off.shoot.holds, off.joint);
		return true;
	});
	const stems = clad.map(({ joints, from }) =>
		joints.flatMap(({ at }, k) => {
			const p = at.clone().addScaledVector(out, OFF.stem);
			const left = (joints.length - 1 - k) / (joints.length - 1);
			return [p.x, p.y, p.z, 0.006 + 0.02 * left * Math.max(0.3, 1 - from / high)].map(round);
		}),
	);
	// A spray that lies off its stem is held to it by a twig.
	const all = clad.flatMap(({ joints }) => joints);
	const held = sprays.filter(([x, y, z, , half, , tile], k) => {
		if (tile === Spray.tip) return true;
		const { u } = laid[k];
		const near = all.reduce((a, b) => (Math.hypot(b.u - u, b.y - y) < Math.hypot(a.u - u, a.y - y) ? b : a));
		const far = Math.hypot(near.u - u, near.y - y);
		if (far > TWIG) return false;
		if (far > half * (tile === Spray.deep ? 0.6 : 0.25)) stems.push([...near.at.clone().addScaledVector(out, OFF.stem).toArray(), 0.007, x, y, z, 0.004].map(round));
		return true;
	});
	return { out: [round(out.x), round(out.z)], stems, sprays: held };
}

/** How much of the sky each layer sees, from its foot to its top, as `aOpen` has it: what lies beneath is darker. */
const SEES = { stem: [0.12, 0.3], deep: [0.16, 0.28], full: [0.26, 0.42] };

/** How many pieces a stem is drawn in from one joint to the next. */
const SMOOTH = 2;

/** Every one of `plants` as one set of faces, for `ivyPage`'s picture. */
export function leaved(plants: readonly Climber[]): BufferGeometry {
	const position: number[] = [], normal: number[] = [], uv: number[] = [], open: number[] = [], index: number[] = [];
	const corner = (p: Vector3, n: Vector3, u: number, v: number, sees: number) => {
		position.push(p.x, p.y, p.z);
		normal.push(n.x, n.y, n.z);
		uv.push(u / PAGE.wide, v / PAGE.high);
		open.push(sees);
	};
	const [p, n, r, up] = [new Vector3(), new Vector3(), new Vector3(), new Vector3()];
	for (const { out: [x, z], stems, sprays } of plants) {
		const out = new Vector3(x, 0, z);
		const along = new Vector3(z, 0, -x);
		for (const s of stems) {
			const joints = Array.from({ length: s.length / 4 }, (_, k) => new Vector3(s[k * 4], s[k * 4 + 1], s[k * 4 + 2]));
			const curve = new CatmullRomCurve3(joints);
			const many = (joints.length - 1) * SMOOTH;
			for (let k = 0; k <= many; k++) {
				const t = k / many;
				const [at, part] = [Math.min(joints.length - 2, Math.floor(k / SMOOTH)), (k % SMOOTH) / SMOOTH];
				const thick = k === many ? s[s.length - 1] : s[at * 4 + 3] * (1 - part) + s[at * 4 + 7] * part;
				curve.getPoint(t, p);
				r.crossVectors(curve.getTangent(t, up), out).normalize();
				const first = position.length / 3;
				const middle = p.clone();
				// Round to the eye: its middle stands off the wall and its sides turn away.
				for (const side of [-1, 0, 1]) corner(p.copy(middle).addScaledVector(r, side * thick).addScaledVector(out, side ? 0 : thick * 1.1), n.copy(out).addScaledVector(r, side * 1.6).normalize(), 2 + Math.abs(((k * 9) % 960) - 480), SPRAY * 2 + CLEAR + 1 + ((side + 1) / 2) * (BARK - CLEAR - 2), SEES.stem[side ? 0 : 1]);
				if (k) for (const a of [0, 1]) index.push(first - 3 + a, first - 2 + a, first + a, first - 2 + a, first + 1 + a, first + a);
			}
		}
		sprays.forEach(([cx, cy, cz, turned, half, lean, tile], which) => {
			r.copy(along).multiplyScalar(Math.cos(turned)).addScaledVector(up.set(0, 1, 0), -Math.sin(turned));
			up.copy(along).multiplyScalar(Math.sin(turned));
			up.y += Math.cos(turned);
			// Those that lean out most stand clear of the rest.
			const sees = (tile === Spray.deep ? SEES.deep : SEES.full).map((o) => o * (0.8 + lean));
			const first = position.length / 3;
			const [look, turn] = [which % LOOKS, which % 4 < 2 ? 1 : -1];
			const fold = half * (tile === Spray.deep ? 0.08 : 0.24);
			for (const b of [-1, 1])
				for (const a of [-1, 0, 1]) {
					// Held to the wall at its top, its foot stands out over what hangs below, and its sides fall back.
					p.set(cx, cy, cz).addScaledVector(r, a * half).addScaledVector(up, b * half).addScaledVector(out, (1 - b) * half * Math.sin(lean) + (a ? 0 : fold));
					n.copy(out).addScaledVector(r, a * 0.5);
					n.y += 0.3 + b * 0.3;
					corner(p, n.normalize(), (look * 2 + (tile % 2)) * SPRAY + 1 + ((a * turn + 1) / 2) * (SPRAY - 2), (tile >> 1) * SPRAY + 1 + ((1 - b) / 2) * (SPRAY - 2), sees[b > 0 ? 1 : 0]);
				}
			for (const a of [0, 1]) index.push(first + a, first + a + 1, first + a + 4, first + a, first + a + 4, first + a + 3);
		});
	}
	const g = new BufferGeometry();
	g.setAttribute('position', new BufferAttribute(new Float32Array(position), 3));
	g.setAttribute('normal', new BufferAttribute(new Float32Array(normal), 3));
	g.setAttribute('uv', new BufferAttribute(new Float32Array(uv), 2));
	g.setAttribute('aOpen', new BufferAttribute(new Float32Array(open), 1));
	g.setIndex(index);
	return g;
}

/** From the dark within to a leaf in full light: old leaves a deep cold green, young ones yellower. */
const GREENS: Record<Age, number[][]> = {
	old: [[14, 26, 24], [20, 38, 30], [27, 52, 35], [36, 67, 41], [47, 82, 47], [60, 98, 53], [78, 117, 63], [100, 136, 78]],
	young: [[20, 36, 24], [31, 55, 28], [45, 75, 32], [60, 95, 37], [77, 114, 43], [96, 134, 50], [118, 154, 62], [144, 172, 82]],
};
const VEINS: Record<Age, number[]> = { old: [122, 150, 96], young: [172, 192, 112] };
const WOOD = [[34, 26, 20], [50, 39, 29], [68, 54, 40], [88, 72, 54], [108, 92, 70]];
/** Half of a leaf's edge, from its point round to its stalk: three lobes and a round foot on old growth, five narrow ones on young. */
const EDGES = {
	old: [[0, 1], [0.16, 0.66], [0.36, 0.28], [0.84, 0.3], [0.8, -0.12], [0.6, -0.46], [0.28, -0.56], [0, -0.36]],
	young: [[0, 1.05], [0.15, 0.55], [0.3, 0.14], [0.86, 0.06], [0.5, -0.26], [0.5, -0.6], [0.18, -0.58], [0, -0.3]],
};
type Age = keyof typeof EDGES;
const whole = (edge: number[][]) => [...edge, ...edge.slice(1, -1).reverse().map(([x, y]) => [-x, y])];
const OUTLINES = { old: whole(EDGES.old), young: whole(EDGES.young) };
const inLeaf = (age: Age, x: number, y: number) => {
	const edge = OUTLINES[age];
	let odd = false;
	for (let i = 0, j = edge.length - 1; i < edge.length; j = i++) {
		const [[ax, ay], [bx, by]] = [edge[i], edge[j]];
		if (ay > y !== by > y && x < ((bx - ax) * (y - ay)) / (by - ay) + ax) odd = !odd;
	}
	return odd;
};

/** Where a leaf's stalk meets it, and the ends of the veins that run from there out to its lobes on one side. */
const HILT = -0.34;
const RIBS: Record<Age, number[][]> = { old: [[0.76, 0.24], [0.62, -0.3]], young: [[0.76, 0.04], [0.42, -0.52]] };
/** The least a place lies from the line from (0, HILT) to `to`, and how far along it that is. */
const off = (u: number, v: number, [x, y]: number[]) => {
	const [dx, dy] = [x, y - HILT];
	const t = Math.min(1, Math.max(0, (u * dx + (v - HILT) * dy) / (dx * dx + dy * dy)));
	return { far: Math.hypot(u - dx * t, v - HILT - dy * t), along: t };
};

/** The picture's texels, four bytes each, from its top row. */
export function painted(): { data: Uint8Array; width: number; height: number } {
	const { wide: width, high: height } = PAGE;
	const data = new Uint8Array(width * height * 4);
	// Clear texels are green too, or a pale edge would show from afar.
	for (let i = 0; i < width * height; i++) data.set([...GREENS.old[2], 0], i * 4);
	const roll = random(29);
	let look = 0;
	const dot = (tile: number, x: number, y: number, c: number[]) => {
		const [i, j] = [Math.floor(x), Math.floor(y)];
		if (i < 2 || j < 2 || i >= SPRAY - 2 || j >= SPRAY - 2) return;
		data.set([...c, 255], (((tile >> 1) * SPRAY + j) * width + (look * 2 + (tile % 2)) * SPRAY + i) * 4);
	};
	/** Darkens what is painted there. */
	const dim = (tile: number, i: number, j: number, by: number) => {
		if (i < 0 || j < 0 || i >= SPRAY || j >= SPRAY) return;
		const k = (((tile >> 1) * SPRAY + j) * width + (look * 2 + (tile % 2)) * SPRAY + i) * 4;
		for (let c = 0; c < 3 && data[k + 3]; c++) data[k + c] *= by;
	};
	/** A leaf by its middle, half its length, the way its point hangs from straight down, and how light it is, of `GREENS`. */
	const leaf = (tile: number, x: number, y: number, long: number, turned: number, tone: number, age: Age) => {
		const [c, s] = [Math.cos(turned), Math.sin(turned)];
		const [wide, skew, wave] = [0.88 + roll() * 0.24, (roll() - 0.5) * 0.2, roll() * 6];
		const inside = (i: number, j: number) => {
			const [u, v] = [(i * c + j * s) / long, (-i * s + j * c) / long];
			return { u: (u - skew * v * v) / wide, v };
		};
		const far = Math.ceil(long * 1.3);
		const each = (put: (i: number, j: number, u: number, v: number) => void) => {
			for (let j = -far; j <= far; j++)
				for (let i = -far; i <= far; i++) {
					const { u, v } = inside(i, j);
					if (inLeaf(age, u, v)) put(Math.round(x) + i, Math.round(y) + j, u, v);
				}
		};
		// Its shadow on those beneath parts it from them.
		each((i, j) => dim(tile, i + 1, j + 3, 0.86));
		each((i, j) => dim(tile, i, j + 1, 0.8));
		const greens = GREENS[age];
		each((i, j, u, v) => {
			const ribs = [[0, 0.9], ...RIBS[age]].map((to) => off(Math.abs(u), v, to));
			const near = Math.min(...ribs.map((o) => o.far));
			const main = ribs[0];
			const vein = main.far * long < 0.6 * (1.3 - main.along) || ribs.slice(1).some((o) => o.far * long < 0.45 && o.along < 0.85);
			// Between its veins the blade swells, and small ones branch off the middle one.
			const branch = Math.abs(((v - Math.abs(u) * 0.8 + 2) * 4.2) % 1) < 0.16 && main.far > 0.06 && main.far < 0.42 && v > -0.1;
			const edge = !inLeaf(age, u * 1.13, v < HILT ? v : v * 1.1);
			const swell = Math.min(1, near * 4.5);
			const light = tone + (u > 0 ? -0.75 : 0.45) + swell * 0.9 - 0.5 - v * 0.55 + Math.sin(u * 5 + v * 4 + wave) * 0.35 + (branch ? 0.7 : 0) - (edge ? 0.9 : 0) + ((i + j) % 2 ? 0.22 : -0.22);
			const base = greens[Math.min(greens.length - 1, Math.max(0, Math.round(light)))];
			const pale = VEINS[age];
			dot(tile, i, j, vein ? base.map((b, k) => Math.round(b + (pale[k] - b) * (0.3 + 0.09 * tone))) : base);
		});
	};
	const stalk = (tile: number, [ax, ay]: number[], [bx, by]: number[], thick = 1) => {
		const many = Math.ceil(Math.hypot(bx - ax, by - ay) * 2);
		const bow = (roll() - 0.5) * 8;
		for (let k = 0; k <= many; k++) {
			const t = k / many;
			const x = ax + (bx - ax) * t + Math.sin(t * Math.PI) * bow;
			for (let w = 0; w <= thick; w++) dot(tile, x + w, ay + (by - ay) * t, WOOD[w === 0 ? 3 : w === thick ? 0 : 1]);
		}
	};
	/** `many` leaves about the middle, the upper laid over the lower as slates are. */
	const bunch = (tile: number, many: number, wide: number, long: [number, number], tones: [number, number], young: number) => {
		const all: { x: number; y: number; long: number }[] = [];
		const shape = roll() * 6;
		for (let tries = 0; all.length < many && tries < 4000; tries++) {
			const a = roll() * Math.PI * 2;
			// Ragged all round, or it would show as a ball.
			const r = Math.sqrt(roll()) * wide * (0.8 + 0.2 * Math.sin(a * 3 + shape) + 0.12 * Math.sin(a * 5 + shape * 2));
			const one = { x: 64 + Math.cos(a) * r, y: 61 + Math.sin(a) * r, long: long[0] + roll() * (long[1] - long[0]) };
			if (all.every((o) => Math.hypot(o.x - one.x, o.y - one.y) > one.long * (tries < 2000 ? 0.95 : 0.6))) all.push(one);
		}
		for (const o of all) stalk(tile, [64, 56], [o.x, o.y]);
		for (const o of all.sort((a, b) => b.y - a.y)) leaf(tile, o.x, o.y, o.long, (64 - o.x) * 0.011 + (roll() - 0.5) * 0.6, tones[0] + roll() * (tones[1] - tones[0]), roll() < young ? 'young' : 'old');
	};
	for (look = 0; look < LOOKS; look++) {
		bunch(Spray.deep, 28, 45, [12, 18], [2.2, 3.4], 0);
		bunch(Spray.full, 19, 43, [12, 20], [3.8, 5.4], 0.2);
		bunch(Spray.thin, 10, 41, [10, 17], [4, 5.6], 0.5);
		// A runner, its leaves to either side in turn and less toward its end.
		stalk(Spray.tip, [63, 125], [65, 26], 2);
		for (let k = 0; k < 10; k++) {
			const side = (k + look) % 2 ? 1 : -1;
			const long = 17 - k * 1.1 + roll() * 2;
			const y = 108 - k * 9.4;
			stalk(Spray.tip, [64, y + 8], [64 + side * long, y]);
			leaf(Spray.tip, 64 + side * long, y, long, side * -(0.5 + roll() * 0.4), 4 + roll() * 1.4, k < 4 ? 'old' : 'young');
		}
		leaf(Spray.tip, 65, 17, 8, Math.PI, 5.5, 'young');
	}
	for (let j = CLEAR; j < BARK; j++)
		for (let i = 0; i < width; i++) {
			const grain = Math.sin(j * 1.3 + Math.sin(i * 0.11) * 1.6 + Math.sin(i * 0.037) * 2) + roll() * 0.8 - (Math.sin(i * 0.33 + j * 0.2) > 0.93 ? 1.2 : 0);
			data.set([...WOOD[Math.min(4, Math.max(0, Math.round(1.6 + grain * 1.3)))], 255], ((SPRAY * 2 + j) * width + i) * 4);
		}
	return { data, width, height };
}

let page: DataTexture | undefined;
/** The one picture all ivy is drawn from. */
export function ivyPage(): DataTexture {
	if (!page) {
		const { data, width, height } = painted();
		page = new DataTexture(data, width, height);
	}
	return page;
}
