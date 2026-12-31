import { BufferAttribute, BufferGeometry, DataTexture, RGBAFormat, Vector3 } from 'three';
import { dice } from './dungeon';
import PLANS from './houses.json';
import { random, type Climber } from './ivy';
import { BOWL } from './bird';
import { named } from './felling';
import { KINDS, forked } from './tree';
import { HAMLET, floor, ground, road, woods, type House, type Tree } from './valley';

/** Where a robin's nest is: the middle of its foot, the way out of what it is built against, and a number of its own. */
export interface Nest {
	id: string;
	x: number;
	y: number;
	z: number;
	out: { x: number; z: number };
	own: number;
	/** The tree it is in and the bough it lies on, as what is cut of them goes by. */
	on?: [tree: string, bough: string];
}

/** How high over the ground one is built in ivy, best and at the least and most, and the same in the fork of a tree, in metres: a player on foot looks down into most. */
const HIGH = { best: 1.28, least: 1, most: 1.5 };
const FORKS = { least: 0.9, most: 3.4 };
/** How far off its wall its middle is, how far about it leaves are looked for, and what is cleared of them: so far to each side of it, under it and over it, in metres. */
const OFF = BOWL.wide + 0.02;
const ABOUT = 0.5;
const CLEARS = { aside: 0.15, under: 0.02, over: 0.24 };
/** How far from the road trees have any, what share of those that could, and how near each other two are, in metres. */
const TREES = { from: 26, share: 0.6, apart: 14 };

/** Where in a house's ivy the nest is, as the house has it: where most leaves are about it, at a height to be looked into; null if there is none so high. `foot` is how high the ground is there. */
export function hollow(plants: readonly Climber[], foot = 0): { at: Vector3; out: Vector3 } | null {
	let [best, most]: [{ at: Vector3; out: Vector3 } | null, number] = [null, 0];
	for (const { out: [ox, oz], stems, sprays } of plants)
		for (const s of stems)
			for (let k = 0; k < s.length; k += 4) {
				const [x, y, z] = [s[k], s[k + 1], s[k + 2]];
				const high = y - foot;
				if (high < HIGH.least || high > HIGH.most) continue;
				// Leaves to both sides of it, or it would be seen to hang from an edge.
				let [left, right] = [0, 0];
				for (const [a, b, c] of sprays) {
					const side = (a - x) * oz - (c - z) * ox;
					if (Math.hypot(side, b - y) < ABOUT) side < 0 ? left++ : right++;
				}
				const many = Math.min(left, right) + 0.2 * (left + right) - Math.abs(high - HIGH.best) * 6;
				if (many > most) [best, most] = [{ at: new Vector3(x + ox * OFF, y, z + oz * OFF), out: new Vector3(ox, 0, oz) }, many];
			}
	return best;
}

/** A house's ivy without the leaves that would hang in its nest. */
export function parted(plants: readonly Climber[], foot = 0): Climber[] {
	const nest = hollow(plants, foot);
	if (!nest) return [...plants];
	const { at, out } = nest;
	return plants.map((p) => ({
		...p,
		sprays: p.sprays.filter(([x, y, z, , half]) => {
			const [dx, dz] = [x - at.x, z - at.z];
			return Math.abs(dx * out.x + dz * out.z) > 0.5 || Math.abs(dx * out.z - dz * out.x) > CLEARS.aside + half * 0.4 || y + half * 0.8 < at.y - CLEARS.under || y - half * 0.6 > at.y + CLEARS.over;
		}),
	}));
}

/** The nest of a house of the village, given its ivy. */
export function housed(i: number, plants: readonly Climber[]): Nest | null {
	const { house, x, z, yaw } = HAMLET[i];
	const nest = hollow(plants, PLANS[house as House].ground);
	if (!nest) return null;
	const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
	const turn = ({ x: u, z: v }: Vector3) => ({ x: u * c + v * n, z: -u * n + v * c });
	const at = turn(nest.at);
	return { id: `house ${i}`, x: x + at.x, y: floor(i) + nest.at.y, z: z + at.z, out: turn(nest.out), own: ((i * 7 + 3) % 16) / 16 };
}

/** Where a kind of tree has its lowest fork, once that is worked out. */
const forks = new Map<number, ReturnType<typeof forked>>();
const fork = (kind: number) => {
	if (!forks.has(kind)) forks.set(kind, forked(KINDS[kind], BOWL.wide));
	return forks.get(kind)!;
};
function treed(t: Tree): Nest | null {
	const at = fork(t.kind);
	if (!at || t.own > TREES.share) return null;
	const [c, n] = [Math.cos(t.yaw) * t.size, Math.sin(t.yaw) * t.size];
	const turn = ({ x, z }: { x: number; z: number }) => ({ x: x * c + z * n, z: -x * n + z * c });
	const [by, out] = [turn(at.at), turn(at.out)];
	const long = Math.hypot(out.x, out.z);
	const [x, y, z] = [t.x + by.x, t.y + at.at.y * t.size, t.z + by.z];
	const high = y - ground({ x, z });
	return high < FORKS.least || high > FORKS.most ? null : { id: `tree ${t.x.toFixed(1)},${t.z.toFixed(1)}`, x, y, z, out: { x: out.x / long, z: out.z / long }, own: (t.own * 97) % 1, on: [named(t), `${named(t)}#${at.bough}`] };
}

let [of, those]: [Tree[] | null, Nest[]] = [null, []];
/** The nests in the trees by the road, the same for everyone. */
export function forest(): Nest[] {
	const trees = woods();
	if (trees === of) return those;
	of = trees;
	those = [];
	for (const t of trees) {
		if (Math.abs(t.x - road(t.z)) > TREES.from) continue;
		const nest = treed(t);
		if (nest && those.every((o) => Math.hypot(o.x - nest.x, o.z - nest.z) > TREES.apart)) those.push(nest);
	}
	return those;
}

/** How many eggs are in one: as many as a robin lays. */
export const eggs = ({ own }: Nest): number => 4 + Math.floor(own * 2.99);

/** An egg, from end to end and across, in metres: a robin's own, as much larger than life as the robins are. */
const EGG = { long: 0.0385, wide: 0.03 };
/** The picture: straw to the left, moss and dead leaves in the middle, and an egg's shell to the right, each a square. */
const SIDE = 64;
const Part = { straw: 0, moss: 1, shell: 2 } as const;
const PARTS = 3;

export function painted(): Uint8Array {
	const data = new Uint8Array(SIDE * PARTS * SIDE * 4);
	const roll = dice(389);
	const some = () => roll(4096) / 4095;
	const put = (part: number, x: number, y: number, color: readonly number[], k = 1) => data.set([...color.map((c) => Math.min(255, c * k)), 255], (((y + SIDE) % SIDE) * SIDE * PARTS + part * SIDE + ((x + SIDE) % SIDE)) * 4);
	const [STRAWS, MOSSES] = [[[150, 122, 74], [118, 92, 54], [176, 150, 98], [92, 70, 42]], [[74, 82, 38], [58, 62, 30], [98, 78, 48], [70, 52, 32], [90, 100, 48]]];
	for (let y = 0; y < SIDE; y++)
		for (let x = 0; x < SIDE; x++) {
			put(Part.straw, x, y, [70, 53, 33]);
			put(Part.moss, x, y, [52, 46, 27]);
			// Cream, a little warmer to one end.
			put(Part.shell, x, y, [236 - y * 0.12, 224 - y * 0.22, 203 - y * 0.4], 0.96 + some() * 0.06);
		}
	for (let n = 0; n < 190; n++) {
		const [part, colors] = n < 120 ? [Part.straw, STRAWS] : [Part.moss, MOSSES];
		const [color, bright, long, rise] = [colors[roll(colors.length)], 0.7 + some() * 0.5, 10 + roll(26), (some() - 0.5) * 0.7];
		const [x, y] = [roll(SIDE), roll(SIDE)];
		for (let k = 0; k < long; k++) put(part, x + k, Math.round(y + k * rise), color, bright * (0.85 + some() * 0.3));
	}
	// Rust speckles, thickest about the blunt end.
	for (let n = 0; n < 210; n++) {
		const [x, y, big] = [roll(SIDE), Math.floor(SIDE * some() ** 1.8), some() < 0.3];
		const color = some() < 0.7 ? [168, 92, 62] : [196, 136, 104];
		for (const [dx, dy] of big ? [[0, 0], [1, 0], [0, 1]] : [[0, 0]]) if (y + dy < SIDE) put(Part.shell, x + dx, y + dy, color, 0.9 + some() * 0.2);
	}
	return data;
}

let page: DataTexture | null = null;
export const nestPage = (): DataTexture => (page ??= new DataTexture(painted(), SIDE * PARTS, SIDE, RGBAFormat));

/** From the foot of its outside, over the rim and down into the cup: how far from the middle and how high, as shares of its width and height, and which picture is there. */
const OUTLINE = [
	[0.45, 0, Part.moss], [0.82, 0.14, Part.moss], [1, 0.48, Part.moss], [0.99, 0.8, Part.straw], [0.86, 1, Part.straw], [0.68, 0.92, Part.straw], [0.56, 0.6, Part.straw], [0.36, 0.38, Part.straw], [0, 0.33, Part.straw],
] as const;
const ROUND = 14;
/** How many loose stalks are woven round it. */
const STALKS = 62;

/** A nest with so many eggs, standing on the origin, in metres, open to the sky as `sees` says. */
export function woven(count: number, seed: number, sees = 0.3): BufferGeometry {
	const roll = random(seed);
	const [position, normal, uv, open, index]: number[][] = [[], [], [], [], []];
	const corner = (p: Vector3, n: Vector3, part: number, u: number, v: number, dark = 1) => {
		position.push(p.x, p.y, p.z);
		normal.push(n.x, n.y, n.z);
		const inset = 0.6 / SIDE;
		uv.push((part + inset + (1 - 2 * inset) * u) / PARTS, inset + (1 - 2 * inset) * v);
		open.push(sees * dark);
	};
	const [p, n] = [new Vector3(), new Vector3()];
	const { wide, high } = BOWL;
	const lumps = Array.from({ length: ROUND }, () => 0.93 + roll() * 0.14);
	OUTLINE.slice(1).forEach(([r1, y1, part], i) => {
		const [r0, y0] = OUTLINE[i];
		const first = position.length / 3;
		for (let k = 0; k <= ROUND; k++) {
			const a = (k / ROUND) * Math.PI * 2;
			for (const [r, y, v] of [[r0, y0, 0], [r1, y1, 1]]) {
				p.set(Math.cos(a) * r * wide * lumps[k % ROUND], y * high * (0.96 + 0.08 * lumps[(k * 5) % ROUND]), Math.sin(a) * r * wide * lumps[k % ROUND]);
				n.set(Math.cos(a) * (y1 - y0) * high, (r0 - r1) * wide, Math.sin(a) * (y1 - y0) * high).normalize();
				// It is dark down in the cup.
				corner(p, n, part, (k % 4) / 4 + (k && k % 4 === 0 ? 1 : 0), (i % 3) / 3 + v / 3, i > 4 ? 0.45 + 0.55 * y : 1);
			}
			if (k) index.push(first + k * 2 - 2, first + k * 2 - 1, first + k * 2, first + k * 2, first + k * 2 - 1, first + k * 2 + 1);
		}
	});
	const [way, side, up] = [new Vector3(), new Vector3(), new Vector3()];
	for (let s = 0; s < STALKS; s++) {
		// Each lies along the wall of it, or nearly, so that its ends stand out.
		const [a, t] = [roll() * Math.PI * 2, 0.25 + roll() * 0.8];
		const r = (t > 0.95 ? 0.86 : 0.93 + 0.08 * Math.sin(t * Math.PI)) * wide;
		const [long, thick] = [(0.06 + roll() * 0.09) * (s % 9 ? 1 : 1.4), 0.0022 + roll() * 0.0022];
		p.set(Math.cos(a) * r, t * high, Math.sin(a) * r);
		way.set(-Math.sin(a), (roll() - 0.5) * 0.5, Math.cos(a)).addScaledVector(up.set(Math.cos(a), 0, Math.sin(a)), (roll() - 0.45) * 0.45).normalize();
		up.set(Math.cos(a), 0.9, Math.sin(a)).normalize();
		side.crossVectors(way, up).normalize();
		up.crossVectors(side, way);
		const first = position.length / 3;
		const v = roll() * 0.9;
		const middle = p.clone();
		for (const e of [-0.5, 0.5]) for (const [q, h] of [[-1, 0], [0, 1.3], [1, 0]]) corner(p.copy(middle).addScaledVector(way, e * long).addScaledVector(side, q * thick).addScaledVector(up, h * thick), n.copy(up).addScaledVector(side, q * 0.8).normalize(), Part.straw, e + 0.5, v + (q + 1) * 0.04);
		for (const k of [0, 1]) index.push(first + k, first + k + 1, first + k + 3, first + k + 3, first + k + 1, first + k + 4);
	}
	const floor = OUTLINE[OUTLINE.length - 1][1] * high;
	const ring = count < 5 ? count : count - 1;
	const turned = roll() * 6;
	for (let e = 0; e < count; e++) {
		const a = turned + (e / ring) * Math.PI * 2;
		// One in the middle once there is room about it.
		const far = e < ring ? (count < 5 ? 0.0235 : 0.0355) : 0;
		const lie = a + 1.2 + roll() * 1.4;
		const middle = new Vector3(Math.cos(a) * far, floor + EGG.wide * (far > 0.03 ? 0.6 : 0.46), Math.sin(a) * far);
		way.set(Math.cos(lie), 0.12 - roll() * 0.2, Math.sin(lie)).normalize();
		side.set(-way.z, 0, way.x).normalize();
		up.crossVectors(side, way);
		const first = position.length / 3;
		const [rings, about] = [6, 8];
		for (let i = 0; i <= rings; i++)
			for (let k = 0; k <= about; k++) {
				const [t, b] = [(i / rings) * Math.PI, (k / about) * Math.PI * 2];
				// Blunt at one end.
				const [along, r] = [Math.cos(t), Math.sin(t) * (1 - 0.13 * -Math.cos(t))];
				n.copy(way).multiplyScalar(along).addScaledVector(side, Math.cos(b) * Math.sin(t)).addScaledVector(up, Math.sin(b) * Math.sin(t)).normalize();
				p.copy(middle).addScaledVector(way, (along * EGG.long) / 2).addScaledVector(side, (Math.cos(b) * r * EGG.wide) / 2).addScaledVector(up, (Math.sin(b) * r * EGG.wide) / 2);
				corner(p, n, Part.shell, k / about, i / rings, 0.7 + 0.3 * Math.max(0, n.y));
				if (i && k) {
					const c = first + i * (about + 1) + k;
					index.push(c - about - 2, c - about - 1, c - 1, c - about - 1, c, c - 1);
				}
			}
	}
	return new BufferGeometry()
		.setAttribute('position', new BufferAttribute(new Float32Array(position), 3))
		.setAttribute('normal', new BufferAttribute(new Float32Array(normal), 3))
		.setAttribute('uv', new BufferAttribute(new Float32Array(uv), 2))
		.setAttribute('aOpen', new BufferAttribute(new Float32Array(open), 1))
		.setIndex(index);
}
