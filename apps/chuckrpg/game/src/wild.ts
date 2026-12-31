import { BufferAttribute, BufferGeometry, DataTexture, RGBAFormat, Vector3, type ShaderMaterial } from 'three';
import { dice } from './dungeon';
import type { Pick, Wild } from './foraging';
import { surface } from './psx';

/** What plants and earth are coloured with: each from its foot to its tip, and how unevenly. */
const DYES = {
	stem: [[70, 88, 38], [112, 134, 58], 0.12],
	leaf: [[46, 68, 30], [104, 130, 54], 0.2],
	dusty: [[82, 98, 74], [142, 156, 122], 0.14],
	gold: [[202, 138, 18], [250, 214, 58], 0.08],
	blue: [[44, 52, 150], [92, 122, 226], 0.1],
	pink: [[236, 206, 204], [198, 84, 118], 0.14],
	red: [[112, 14, 22], [206, 40, 42], 0.1],
	mauve: [[86, 52, 122], [172, 122, 206], 0.16],
	sky: [[112, 122, 196], [170, 184, 238], 0.1],
	ice: [[214, 220, 238], [84, 116, 206], 0.1],
	seed: [[34, 22, 14], [92, 58, 26], 0.35],
	cream: [[176, 150, 108], [232, 214, 172], 0.12],
	netted: [[92, 66, 44], [150, 118, 82], 0.5],
	brown: [[92, 52, 24], [150, 92, 46], 0.16],
	dun: [[98, 78, 58], [138, 116, 88], 0.18],
	flesh: [[196, 140, 128], [214, 164, 150], 0.12],
	gills: [[206, 176, 120], [238, 214, 160], 0.2],
	yolk: [[222, 146, 34], [246, 190, 72], 0.08],
	rust: [[214, 96, 20], [150, 58, 14], 0.14],
	white: [[206, 200, 184], [240, 236, 222], 0.08],
	olive: [[150, 158, 104], [196, 200, 150], 0.1],
	berry: [[30, 18, 48], [74, 48, 104], 0.2],
	unripe: [[150, 40, 34], [206, 92, 60], 0.12],
	cactus: [[52, 78, 44], [104, 136, 76], 0.12],
	flank: [[150, 172, 104], [186, 204, 130], 0.14],
	spine: [[210, 190, 140], [28, 22, 20], 0.05],
	pod: [[112, 78, 44], [162, 122, 72], 0.3],
	pear: [[132, 24, 66], [214, 56, 112], 0.12],
	green: [[92, 124, 58], [150, 172, 82], 0.12],
	pitaya: [[196, 34, 92], [238, 96, 138], 0.1],
	clay: [[132, 70, 42], [182, 106, 66], 0.14],
	wood: [[74, 50, 30], [122, 88, 54], 0.3],
	soil: [[104, 76, 50], [48, 33, 23], 0.36],
	tilth: [[86, 61, 41], [74, 52, 35], 0.62],
	straw: [[150, 122, 54], [228, 192, 96], 0.16],
	carrot: [[196, 78, 18], [238, 126, 40], 0.1],
	iron: [[86, 90, 98], [148, 152, 160], 0.14],
	water: [[62, 84, 98], [150, 180, 194], 0.1],
} as const;
export type Dye = keyof typeof DYES;
const NAMES = Object.keys(DYES) as Dye[];
const [WIDE, HIGH] = [16, 32];

/** One small sheet of all of them, side by side. */
export function dyes(): DataTexture {
	const wide = WIDE * NAMES.length;
	const data = new Uint8Array(wide * HIGH * 4);
	const roll = dice(41);
	NAMES.forEach((name, n) => {
		const [foot, tip, rough] = DYES[name];
		for (let y = 0; y < HIGH; y++)
			for (let x = 0; x < WIDE; x++) {
				const k = 1 + (roll(100) / 100 - 0.5) * rough;
				const t = y / (HIGH - 1);
				data.set([...foot.map((v, c) => Math.min(255, (v + (tip[c] - v) * t) * k)), 255], (y * wide + n * WIDE + x) * 4);
			}
	});
	return new DataTexture(data, wide, HIGH, RGBAFormat);
}
/** Where on the sheet a point of a dye is, 0 to 1 across it and from its foot to its tip. */
export const dyed = (dye: Dye, u: number, v: number): [number, number] => [(NAMES.indexOf(dye) + 0.12 + 0.76 * Math.min(1, Math.max(0, u))) / NAMES.length, 0.04 + 0.92 * Math.min(1, Math.max(0, v))];

/** How many there are side by side, and which one is. */
export const DYED = NAMES.length;
export const dyeAt = (dye: Dye): number => NAMES.indexOf(dye);
let stuff: ShaderMaterial | null = null;
/** What all of it is drawn with. */
export const verdure = (): ShaderMaterial => (stuff ??= surface({ map: dyes(), smooth: true }));

const v3 = (x: number, y: number, z: number) => new Vector3(x, y, z);
const UP = v3(0, 1, 0);
/** How much more than its own way a thin leaf is lit as the ground under it is, or one would flicker as it turned. */
const LIFTED = 1.4;

/** Puts plants together out of leaves, stems and round things. */
export class Sprout {
	private readonly position: number[] = [];
	private readonly normal: number[] = [];
	private readonly uv: number[] = [];

	private corner(p: Vector3, n: Vector3, [u, v]: [number, number]): void {
		this.position.push(p.x, p.y, p.z);
		this.normal.push(n.x, n.y, n.z);
		this.uv.push(u, v);
	}

	/** A flat piece with three or four corners, coloured `low` to `high` from its first two corners to the rest, seen from both sides if it is `thin`. */
	face(at: Vector3[], dye: Dye, low = 0, high = 1, thin = true): this {
		const n = at[1].clone().sub(at[0]).cross(at[2].clone().sub(at[0])).normalize();
		if (thin) n.multiplyScalar(n.y < 0 ? -1 : 1).addScaledVector(UP, LIFTED).normalize();
		const uv = at.map((_, i) => dyed(dye, i === 1 || i === 2 ? 0.9 : 0.1, i < 2 ? low : high));
		const tris = at.length === 4 ? [0, 1, 2, 0, 2, 3] : [0, 1, 2];
		for (const i of thin ? [...tris, ...tris.slice().reverse()] : tris) this.corner(at[i], n, uv[i]);
		return this;
	}

	/** A round stem through some points, thick at its foot and its tip. */
	stem(points: Vector3[], foot: number, tip: number, dye: Dye = 'stem', sides = 4): this {
		const rings = points.map((p, i) => {
			const along = (points[i + 1] ?? p).clone().sub(points[i - 1] ?? p).normalize();
			const a = along.clone().cross(Math.abs(along.y) > 0.9 ? v3(1, 0, 0) : UP).normalize();
			const b = a.clone().cross(along);
			const r = foot + ((tip - foot) * i) / (points.length - 1);
			return Array.from({ length: sides }, (_, k) => p.clone().addScaledVector(a, Math.cos((k / sides) * Math.PI * 2) * r).addScaledVector(b, Math.sin((k / sides) * Math.PI * 2) * r));
		});
		for (let i = 0; i + 1 < rings.length; i++)
			for (let k = 0; k < sides; k++) {
				const [a, b, c, d] = [rings[i][k], rings[i][(k + 1) % sides], rings[i + 1][(k + 1) % sides], rings[i + 1][k]];
				this.face([a, b, c, d], dye, i / (rings.length - 1), (i + 1) / (rings.length - 1), false);
			}
		return this;
	}

	/** Turned about an upright through `at`: how wide it is at each height, and leaning by so much over its height. */
	turned(at: Vector3, points: readonly (readonly [r: number, y: number])[], dye: Dye, sides = 7, low = 0, high = 1, lean = v3(0, 0, 0), waves = 0): this {
		const span = points[points.length - 1][1] - points[0][1] || 1;
		const ring = ([r, y]: readonly [number, number]) =>
			Array.from({ length: sides }, (_, k) => {
				const a = (k / sides) * Math.PI * 2;
				const wide = r * (1 + waves * (k % 2 ? 1 : -1));
				return v3(at.x + Math.cos(a) * wide + (lean.x * (y - points[0][1])) / span, at.y + y, at.z - Math.sin(a) * wide + (lean.z * (y - points[0][1])) / span);
			});
		for (let i = 0; i + 1 < points.length; i++) {
			const [a, b] = [ring(points[i]), ring(points[i + 1])];
			const [s, t] = [i, i + 1].map((k) => low + ((high - low) * k) / (points.length - 1));
			for (let k = 0; k < sides; k++) {
				const next = (k + 1) % sides;
				if (points[i][0] < 1e-4) this.face([a[k], b[next], b[k]], dye, s, t, false);
				else if (points[i + 1][0] < 1e-4) this.face([a[k], a[next], b[k]], dye, s, t, false);
				else this.face([a[k], a[next], b[next], b[k]], dye, s, t, false);
			}
		}
		return this;
	}

	/** A ball, or an egg. */
	ball(at: Vector3, r: number, dye: Dye, tall = 1, sides = 6, low = 0, high = 1): this {
		return this.turned(at, [[0, -r * tall], [r * 0.8, -r * 0.6 * tall], [r, 0], [r * 0.75, r * 0.62 * tall], [0, r * tall]], dye, sides, low, high);
	}

	/** A leaf or a petal from `at` toward `way`, so long and so wide, that rises `up` at its middle and `falls` at its tip. */
	leaf(at: Vector3, way: number, long: number, wide: number, up: number, falls: number, dye: Dye = 'leaf', low = 0, high = 1): this {
		const [out, aside] = [v3(Math.cos(way), 0, Math.sin(way)), v3(-Math.sin(way), 0, Math.cos(way))];
		const mid = at.clone().addScaledVector(out, long * 0.5).add(v3(0, up, 0));
		const tip = at.clone().addScaledVector(out, long).add(v3(0, up - falls, 0));
		const [a, b] = [-1, 1].map((s) => mid.clone().addScaledVector(aside, (s * wide) / 2));
		const [f, g] = [-1, 1].map((s) => at.clone().addScaledVector(aside, s * wide * 0.12));
		this.face([f, g, b, a], dye, low, (low + high) / 2);
		return this.face([a, b, tip], dye, (low + high) / 2, high);
	}

	/** Petals all round. */
	petals(at: Vector3, many: number, long: number, wide: number, up: number, falls: number, dye: Dye, turn = 0): this {
		for (let k = 0; k < many; k++) this.leaf(at, turn + (k / many) * Math.PI * 2, long, wide, up, falls, dye);
		return this;
	}

	build(): BufferGeometry {
		const g = new BufferGeometry();
		g.setAttribute('position', new BufferAttribute(new Float32Array(this.position), 3));
		g.setAttribute('normal', new BufferAttribute(new Float32Array(this.normal), 3));
		g.setAttribute('uv', new BufferAttribute(new Float32Array(this.uv), 2));
		return g;
	}
}

/** Where one thing can be picked of a plant: as what, or null for what is not to be; where the fingers go, and how near that a look has to come, in metres; and what comes away. */
export interface Hold {
	act: Pick | null;
	at: Vector3;
	r: number;
	piece: BufferGeometry;
}
/** A plant from its foot: what stays when it is picked, and its holds. */
export interface Grown {
	body: BufferGeometry;
	holds: Hold[];
}

/** One with a single stem, that is pinched at the joint so far up, which shows paler. */
function stemmed(act: Pick, high: number, joint: number, thick: number, lean: number, leaves: (b: Sprout) => void, head: (b: Sprout, at: Vector3) => void, r = 0.035): Grown {
	const [body, piece] = [new Sprout(), new Sprout()];
	const at = (t: number) => v3(lean * t * t, high * t, lean * 0.4 * t * t);
	const cut = joint / high;
	body.stem([at(0), at(cut * 0.5), at(cut)], thick, thick * 0.9);
	leaves(body);
	const top = at(1);
	piece.stem([at(cut), at((1 + cut) / 2), top], thick * 0.9, thick * 0.7).ball(at(cut), thick * 1.8, 'flank', 1.1, 5);
	head(piece, top);
	return { body: body.build(), holds: [{ act, at: at(cut), r, piece: piece.build() }] };
}
const many = (grown: Grown[], at: [number, number, number][]): Grown => {
	const body = grown.map((g, i) => ({ g, at: at[i] }));
	const moved = (g: BufferGeometry, [x, z, turn]: [number, number, number]) => g.clone().rotateY(turn).translate(x, 0, z);
	return {
		body: merged(body.map(({ g, at }) => moved(g.body, at))),
		holds: body.flatMap(({ g, at }) => g.holds.map((h) => ({ ...h, at: h.at.clone().applyAxisAngle(UP, at[2]).add(v3(at[0], 0, at[1])), piece: moved(h.piece, at) }))),
	};
};
export function merged(all: BufferGeometry[]): BufferGeometry {
	const g = new BufferGeometry();
	for (const [name, size] of [['position', 3], ['normal', 3], ['uv', 2]] as const) g.setAttribute(name, new BufferAttribute(Float32Array.from(all.flatMap((o) => Array.from(o.getAttribute(name).array))), size));
	return g;
}

const buttercup = () => stemmed('gather-buttercup', 0.5, 0.2, 0.006, 0.06, (b) => {
	for (let k = 0; k < 5; k++) b.leaf(v3(0, 0.02, 0), k * 1.3, 0.17, 0.09, 0.07, 0.05);
	b.stem([v3(0, 0.12, 0), v3(-0.06, 0.26, 0.05)], 0.004, 0.003).petals(v3(-0.06, 0.26, 0.05), 5, 0.05, 0.05, 0.03, -0.012, 'gold');
}, (b, at) => {
	b.petals(at, 6, 0.062, 0.062, 0.034, -0.016, 'gold').ball(at.clone().add(v3(0, 0.02, 0)), 0.014, 'yolk');
	b.stem([at.clone().add(v3(-0.02, -0.14, 0)), at.clone().add(v3(0.08, -0.06, 0.05))], 0.004, 0.003).petals(at.clone().add(v3(0.08, -0.06, 0.05)), 5, 0.045, 0.048, 0.026, -0.012, 'gold', 0.5);
});
const cornflower = () => stemmed('gather-cornflower', 0.62, 0.26, 0.006, 0.08, (b) => {
	for (let k = 0; k < 6; k++) b.leaf(v3(0, 0.04 + k * 0.03, 0), k * 2.4, 0.2, 0.025, 0.1, 0.04, 'dusty');
}, (b, at) => {
	b.ball(at.clone().add(v3(0, -0.012, 0)), 0.02, 'dusty', 1.3).petals(at, 9, 0.075, 0.036, 0.03, 0, 'blue').petals(at.clone().add(v3(0, 0.012, 0)), 6, 0.036, 0.018, 0.026, -0.008, 'mauve', 0.3);
});
const clover = () => stemmed('gather-clover', 0.38, 0.16, 0.006, 0.05, (b) => {
	for (let k = 0; k < 4; k++) {
		const foot = v3(Math.cos(k * 1.7) * 0.08, 0.1 + (k % 2) * 0.04, Math.sin(k * 1.7) * 0.08);
		b.stem([v3(0, 0, 0), foot], 0.004, 0.003, 'stem', 3).petals(foot, 3, 0.065, 0.052, 0.012, 0.016, 'leaf', k);
	}
}, (b, at) => b.petals(at.clone().add(v3(0, -0.02, 0)), 3, 0.06, 0.04, 0.004, 0.02, 'leaf', 0.4).ball(at.clone().add(v3(0, 0.022, 0)), 0.036, 'pink', 1, 7).petals(at.clone().add(v3(0, 0.014, 0)), 8, 0.05, 0.016, 0.012, -0.01, 'pink'));
const tulip = () => stemmed('gather-tulip', 0.46, 0.15, 0.009, 0.02, (b) => {
	for (let k = 0; k < 3; k++) b.leaf(v3(0, 0, 0), k * 2.1 + 0.4, 0.17, 0.085, 0.24, -0.05, 'dusty');
}, (b, at) => {
	for (const [wide, turn] of [[0.034, 0], [0.028, 0.52]] as const)
		for (let k = 0; k < 6; k += 2) {
			const a = turn * 2 + (k / 6) * Math.PI * 2;
			const [out, aside] = [v3(Math.cos(a), 0, Math.sin(a)), v3(-Math.sin(a), 0, Math.cos(a))];
			const p = (o: number, s: number, y: number) => at.clone().addScaledVector(out, o).addScaledVector(aside, s).add(v3(0, y, 0));
			b.face([p(0.006, -0.012, -0.01), p(0.006, 0.012, -0.01), p(wide, 0.034, 0.035), p(wide, -0.034, 0.035)], 'red', 0.1, 0.6).face([p(wide, -0.034, 0.035), p(wide, 0.034, 0.035), p(wide * 0.8, 0, 0.1)], 'red', 0.6, 1);
		}
});
const rose = () => {
	const one = (high: number, lean: number) => stemmed('gather-rose', high, high * 0.62, 0.009, lean, (b) => {
		for (let k = 0; k < 7; k++) b.leaf(v3(lean * 0.2, high * (0.1 + k * 0.07), 0), k * 2.4, 0.15, 0.085, 0.04, 0.05);
		for (let k = 0; k < 4; k++) b.face([v3(0.006, high * (0.2 + k * 0.1), -0.005), v3(0.006, high * (0.2 + k * 0.1), 0.005), v3(0.026, high * (0.2 + k * 0.1) + 0.012, 0)], 'red', 0.3, 0.6);
	}, (b, at) => {
		b.petals(at.clone().add(v3(0, -0.02, 0)), 5, 0.045, 0.014, 0.004, 0.016, 'leaf').petals(at, 6, 0.066, 0.07, 0.036, 0.01, 'red').petals(at.clone().add(v3(0, 0.012, 0)), 5, 0.044, 0.056, 0.042, -0.008, 'red', 0.5).ball(at.clone().add(v3(0, 0.036, 0)), 0.021, 'red', 1.1, 5, 0, 0.6);
	}, 0.03);
	return many([one(0.72, 0.1), one(0.6, 0.12), one(0.66, 0.1)], [[0.04, 0, 0.3], [-0.05, 0.06, 2.5], [-0.02, -0.08, 4.4]]);
};
const sunflower = () => stemmed('gather-sunflower', 1.5, 1.08, 0.016, 0.1, (b) => {
	for (let k = 0; k < 6; k++) b.leaf(v3(0.02 * k * k * 0.1, 0.25 + k * 0.14, 0), k * 2.4, 0.3, 0.2, 0.06, 0.12);
}, (b, at) => {
	// The head hangs over a little to one side, its face out.
	const [out, side, up] = [v3(0.9, 0.35, 0.25).normalize(), v3(-0.27, 0, 0.96).normalize(), v3(0, 0, 0)];
	up.copy(side).cross(out).normalize();
	const p = (r: number, a: number, o: number) => at.clone().addScaledVector(side, Math.cos(a) * r).addScaledVector(up, Math.sin(a) * r).addScaledVector(out, o);
	for (let k = 0; k < 14; k++) {
		const a = (k / 14) * Math.PI * 2;
		b.face([p(0.07, a - 0.18, 0.02), p(0.07, a + 0.18, 0.02), p(0.125, a + 0.17, 0.03), p(0.125, a - 0.17, 0.03)], 'gold', 0, 0.6).face([p(0.125, a - 0.17, 0.03), p(0.125, a + 0.17, 0.03), p(0.175, a, 0.012)], 'gold', 0.6, 1);
	}
	for (let k = 0; k < 10; k++) {
		const [a, c] = [(k / 10) * Math.PI * 2, ((k + 1) / 10) * Math.PI * 2];
		b.face([p(0.08, a, 0.03), p(0.08, c, 0.03), p(0, 0, 0.05)], 'seed', 0.9, 0).face([p(0.09, a, 0.0), p(0.09, c, 0.0), p(0, 0, -0.03)], 'stem', 1, 0.2);
	}
}, 0.055);
const lavender = () => {
	const [body, piece] = [new Sprout(), new Sprout()];
	for (let k = 0; k < 16; k++) body.leaf(v3(0, 0, 0), k * 2.4, 0.12 + (k % 4) * 0.03, 0.018, 0.13, -0.03, 'dusty');
	for (let k = 0; k < 15; k++) {
		const [a, far] = [k * 2.4, 0.05 + (k % 5) * 0.03];
		const [x, z, high] = [Math.cos(a) * far, Math.sin(a) * far, 0.46 + (k % 3) * 0.05 - far * 0.4];
		piece.stem([v3(x * 0.25, 0.17, z * 0.25), v3(x, high - 0.09, z)], 0.003, 0.003, 'dusty', 3).turned(v3(x, high - 0.09, z), [[0.005, 0], [0.013, 0.02], [0.011, 0.06], [0, 0.1]], 'mauve', 4, 0, 1, v3(x * 0.1, 0, z * 0.1));
	}
	piece.turned(v3(0, 0.16, 0), [[0.03, 0], [0.034, 0.02]], 'flank', 6);
	return { body: body.build(), holds: [{ act: 'gather-lavender' as const, at: v3(0, 0.18, 0), r: 0.05, piece: piece.build() }] };
};
const allium = () => stemmed('gather-allium', 0.74, 0.3, 0.008, 0.03, (b) => {
	for (let k = 0; k < 5; k++) b.leaf(v3(0, 0, 0), k * 1.35, 0.26, 0.032, 0.2, 0.12, 'leaf');
}, (b, at) => {
	b.ball(at.clone().add(v3(0, 0.05, 0)), 0.052, 'mauve', 1, 7, 0, 0.5);
	for (let k = 0; k < 26; k++) {
		const [y, a] = [1 - (2 * (k + 0.5)) / 26, k * 2.4];
		const r = Math.sqrt(1 - y * y);
		const out = v3(Math.cos(a) * r, y, Math.sin(a) * r);
		const aside = out.clone().cross(Math.abs(y) > 0.8 ? v3(1, 0, 0) : UP).normalize().multiplyScalar(0.013);
		const [c, tip] = [at.clone().add(v3(0, 0.05, 0)).addScaledVector(out, 0.046), at.clone().add(v3(0, 0.05, 0)).addScaledVector(out, 0.076)];
		b.face([c.clone().sub(aside), c.clone().add(aside), tip], 'mauve', 0.4, 1);
	}
});
const bellflower = () => stemmed('gather-bellflower', 0.56, 0.2, 0.006, 0.12, (b) => {
	for (let k = 0; k < 6; k++) b.leaf(v3(0, 0.01, 0), k * 1.1, 0.16, 0.06, 0.05, 0.04);
}, (b, at) => {
	for (let k = 0; k < 6; k++) {
		const t = 0.45 + k * 0.11;
		const from = v3(0.12 * t * t, 0.56 * t, 0.048 * t * t);
		const to = from.clone().add(v3(Math.cos(k * 2.4 + 0.5) * 0.055, 0.012, Math.sin(k * 2.4 + 0.5) * 0.055));
		b.stem([from, to], 0.003, 0.003, 'stem', 3).turned(to.clone().add(v3(0, -0.055, 0)), [[0.034, 0], [0.022, 0.016], [0.021, 0.04], [0.004, 0.056]], 'sky', 5, 1, 0);
	}
	b.leaf(at, 0, 0.03, 0.02, 0.01, 0);
});
const orchid = () => stemmed('gather-blue-orchid', 0.44, 0.14, 0.006, 0.18, (b) => {
	for (let k = 0; k < 4; k++) b.leaf(v3(0, 0, 0), k * 1.6 + 0.3, 0.2, 0.07, 0.06, 0.05);
}, (b) => {
	for (let k = 0; k < 4; k++) {
		const t = 0.55 + k * 0.15;
		const at = v3(0.18 * t * t, 0.44 * t, 0.072 * t * t);
		const [out, side] = [v3(0.55, 0.3, k % 2 ? 0.8 : -0.8).normalize(), new Vector3()];
		side.copy(out).cross(UP).normalize();
		const up = side.clone().cross(out);
		const c = at.clone().addScaledVector(out, 0.03);
		b.stem([at, c], 0.003, 0.002, 'stem', 3);
		for (let i = 0; i < 5; i++) {
			const a = Math.PI / 2 + (i / 5) * Math.PI * 2;
			const [d, e] = [side.clone().multiplyScalar(Math.cos(a)).addScaledVector(up, Math.sin(a)), side.clone().multiplyScalar(-Math.sin(a)).addScaledVector(up, Math.cos(a))];
			const [m, wide] = [c.clone().addScaledVector(d, 0.03).addScaledVector(out, 0.008), i % 5 && i % 2 ? 0.018 : 0.014];
			b.face([c, c.clone().addScaledVector(e, 0.002), m.clone().addScaledVector(e, wide), m.clone().addScaledVector(e, -wide)], 'ice', 0, 0.6).face([m.clone().addScaledVector(e, -wide), m.clone().addScaledVector(e, wide), c.clone().addScaledVector(d, 0.056)], 'ice', 0.6, 1);
		}
		b.ball(c.clone().addScaledVector(out, 0.01), 0.009, 'gold', 1, 4);
	}
});
const herb = () => {
	const [body, piece] = [new Sprout(), new Sprout()];
	for (let k = 0; k < 7; k++) body.leaf(v3(0, 0, 0), k * 0.92, 0.17, 0.08, 0.06, 0.05);
	for (let k = 0; k < 7; k++) {
		const [a, high] = [k * 2.4, 0.3 + (k % 3) * 0.05];
		const top = v3(Math.cos(a) * 0.09, high, Math.sin(a) * 0.09);
		piece.stem([v3(top.x * 0.2, 0.1, top.z * 0.2), top], 0.004, 0.003, 'stem', 3);
		for (let i = 0; i < 6; i++) piece.leaf(v3(top.x * (0.35 + i * 0.13), 0.13 + (high - 0.13) * (i / 5), top.z * (0.35 + i * 0.13)), a + i * 2.1, 0.07 - i * 0.004, 0.036, 0.016, 0.014, i % 2 ? 'leaf' : 'dusty', 0.3, 1);
	}
	piece.turned(v3(0, 0.1, 0), [[0.022, 0], [0.026, 0.018]], 'flank', 6);
	return { body: body.build(), holds: [{ act: 'gather-herb' as const, at: v3(0, 0.12, 0), r: 0.05, piece: piece.build() }] };
};
/** Low thorny growth hung with berries, of which the dark are ripe. */
const bush = () => {
	const body = new Sprout();
	const at = (a: number, y: number, r: number) => v3(Math.cos(a) * r, y, Math.sin(a) * r);
	const wide = (y: number) => 0.52 * Math.sqrt(Math.max(0, 1 - ((y - 0.42) / 0.56) ** 2));
	for (let k = 0; k < 7; k++) body.stem([v3(0, 0, 0), at(k * 0.9, 0.45, 0.25), at(k * 0.9 + 0.2, 0.66, 0.44)], 0.014, 0.005, 'wood', 3);
	for (let k = 0; k < 270; k++) {
		const [a, y] = [k * 2.4, 0.06 + (((k * 7) % 41) / 41) * 0.86];
		const r = wide(y) * (k % 5 ? 0.72 + ((k * 13) % 10) / 34 : 0.35);
		body.leaf(at(a, y, r), a + ((k * 5) % 7) * 0.3 - 0.9, 0.13, 0.085, 0.03, 0.05, 'leaf', 0.1 + y * 0.45, 0.45 + y * 0.55);
	}
	const holds = Array.from({ length: 9 }, (_, k): Hold => {
		const [a, y, ripe] = [k * 2.4 + 0.3, 0.4 + ((k * 4) % 9) * 0.05, k % 3 !== 1];
		const c = at(a, y, wide(y) * 1.15);
		const b = new Sprout().stem([c.clone().add(v3(0, 0.05, 0)), c], 0.004, 0.003, 'stem', 3);
		for (let i = 0; i < 7; i++) b.ball(c.clone().add(v3(Math.cos(i * 2.2) * 0.02, -0.006 - (i % 3) * 0.018, Math.sin(i * 2.2) * 0.02)), 0.019, ripe ? 'berry' : 'unripe', 1, 5);
		return { act: ripe ? 'gather-berry' : null, at: c, r: 0.045, piece: b.build() };
	});
	return { body: body.build(), holds };
};

type Rings = readonly (readonly [number, number])[];
/** A mushroom: its stalk and its cap, each turned, what is under the cap, and what else is on it. It is pinched low on the stalk. */
function capped(act: Pick | null, stalk: Rings, foot: Dye, cap: Rings, top: Dye, under: Dye, more?: (b: Sprout) => void, waves = 0): Grown {
	const b = new Sprout().turned(v3(0, 0, 0), stalk, foot, 7).turned(v3(0, 0, 0), [[0.004, cap[0][1] - 0.004], cap[0]].reverse() as Rings, under, 9, 1, 0);
	b.turned(v3(0, 0, 0), cap, top, 9, 0, 1, v3(0, 0, 0), waves);
	more?.(b);
	const body = new Sprout();
	for (let k = 0; k < 5; k++) body.leaf(v3(Math.cos(k * 1.3) * 0.05, 0.004, Math.sin(k * 1.3) * 0.05), k * 1.3 + 0.7, 0.06, 0.04, 0.012, 0.008, 'pod');
	return { body: body.build(), holds: [{ act, at: v3(0, Math.min(0.05, stalk[1][1] + 0.02), 0), r: 0.045, piece: b.build() }] };
}
const porcini = () => capped('gather-porcini', [[0.03, -0.01], [0.044, 0.035], [0.034, 0.085], [0.024, 0.125]], 'cream', [[0.082, 0.118], [0.094, 0.138], [0.078, 0.176], [0.04, 0.198], [0, 0.204]], 'brown', 'white');
const bolete = () => capped(null, [[0.022, -0.01], [0.032, 0.035], [0.025, 0.09], [0.02, 0.13]], 'netted', [[0.078, 0.124], [0.088, 0.142], [0.07, 0.174], [0.036, 0.19], [0, 0.194]], 'dun', 'flesh', (b) => {
	for (let k = 0; k < 6; k++) b.face([v3(Math.cos(k) * 0.031, 0.02 + (k % 3) * 0.02, Math.sin(k) * 0.031), v3(Math.cos(k + 0.35) * 0.031, 0.02 + (k % 3) * 0.02, Math.sin(k + 0.35) * 0.031), v3(Math.cos(k + 0.17) * 0.029, 0.07 + (k % 3) * 0.02, Math.sin(k + 0.17) * 0.029)], 'seed', 0, 0.4);
});
const agaric = () => capped('gather-fly-agaric', [[0.026, -0.01], [0.028, 0.02], [0.017, 0.07], [0.015, 0.15]], 'white', [[0.088, 0.142], [0.092, 0.156], [0.07, 0.188], [0.036, 0.206], [0, 0.212]], 'red', 'white', (b) => {
	b.turned(v3(0, 0, 0), [[0.034, 0.112], [0.017, 0.122]], 'white', 7);
	for (let k = 0; k < 13; k++) {
		const [a, r] = [k * 2.4, 0.02 + (k / 13) * 0.066];
		const y = 0.214 - (r / 0.09) ** 2 * 0.05;
		b.ball(v3(Math.cos(a) * r, y, Math.sin(a) * r), 0.0085 + (k % 3) * 0.002, 'white', 0.6, 5, 0.6, 1);
	}
});
const chanterelle = () => capped('gather-chanterelle', [[0.012, -0.01], [0.014, 0.02], [0.022, 0.06], [0.05, 0.1]], 'gills', [[0.062, 0.1], [0.07, 0.122], [0.052, 0.114], [0, 0.082]], 'yolk', 'gills', (b) => {
	for (let k = 0; k < 9; k++) {
		const [c, s] = [Math.cos(k * 0.7), Math.sin(k * 0.7)];
		b.face([v3(c * 0.015, 0.025, s * 0.015), v3(c * 0.021, 0.03, s * 0.021), v3(c * 0.062, 0.1, s * 0.062), v3(c * 0.05, 0.1, s * 0.05)], 'yolk', 0, 0.3);
	}
}, 0.13);
const jack = () => capped(null, [[0.009, -0.01], [0.01, 0.04], [0.011, 0.08], [0.012, 0.106]], 'rust', [[0.056, 0.094], [0.06, 0.108], [0.044, 0.118], [0.012, 0.108], [0, 0.104]], 'rust', 'yolk');
const mushroom = () => capped('gather-mushroom', [[0.016, -0.01], [0.017, 0.03], [0.015, 0.06], [0.015, 0.09]], 'cream', [[0.05, 0.078], [0.06, 0.092], [0.05, 0.118], [0.026, 0.132], [0, 0.136]], 'white', 'flesh');
const deathcap = () => capped(null, [[0.032, -0.01], [0.034, 0.014], [0.013, 0.03], [0.012, 0.13]], 'white', [[0.056, 0.122], [0.062, 0.134], [0.048, 0.156], [0.024, 0.166], [0, 0.168]], 'olive', 'white', (b) => b.turned(v3(0, 0, 0), [[0.03, 0.086], [0.013, 0.104]], 'white', 7));

/** A ribbed cactus: black needles at its crown, dry pods on its shoulder and a slab of its flank that can be cut clean. */
const barrel = () => {
	const [body, tall] = [new Sprout(), 0.44];
	const wide = (y: number) => 0.2 * Math.sqrt(Math.max(0.02, 1 - ((y - 0.2) / 0.25) ** 2));
	const RIBS = 11;
	for (let i = 0; i < 6; i++)
		for (let k = 0; k < RIBS * 2; k++) {
			const p = (j: number, t: number) => {
				const [y, a] = [(t / 6) * tall, (j / (RIBS * 2)) * Math.PI * 2];
				const r = wide(y) * (j % 2 ? 0.84 : 1);
				return v3(Math.cos(a) * r, y, -Math.sin(a) * r);
			};
			body.face([p(k, i), p(k + 1, i), p(k + 1, i + 1), p(k, i + 1)], 'cactus', k % 2 ? 0.05 : 0.5, k % 2 ? 0.55 : 0.95, false);
		}
	body.turned(v3(0, 0, 0), [[wide(tall), tall], [0, tall + 0.006]], 'flank', 11);
	for (let k = 0; k < RIBS; k++)
		for (let i = 1; i < 6; i++) {
			const [a, y] = [(k / RIBS) * Math.PI * 2, (i / 6) * tall];
			const [out, r] = [v3(Math.cos(a), 0, -Math.sin(a)), wide(y)];
			const at = v3(out.x * r, y, out.z * r);
			for (const s of [-1, 0, 1]) body.face([at.clone().add(v3(0, 0.003, 0)), at.clone().add(v3(0, -0.003, 0)), at.clone().addScaledVector(out, 0.03).add(v3(out.z * s * 0.024, 0.012 * (s ? -1 : 1), -out.x * s * 0.024))], 'spine', 0, 0.35);
		}
	const spray = new Sprout();
	for (let k = 0; k < 7; k++) {
		const [a, foot] = [k * 0.9, v3(0, tall - 0.01, 0)];
		spray.stem([foot.clone().add(v3(Math.cos(a) * 0.012, 0, Math.sin(a) * 0.012)), v3(Math.cos(a) * 0.045, tall + 0.1 + (k % 2) * 0.03, Math.sin(a) * 0.045)], 0.004, 0.0006, 'spine', 3);
	}
	const pods = new Sprout();
	const [pa, py] = [0.9, 0.34];
	const shoulder = v3(Math.cos(pa) * wide(py), py, Math.sin(pa) * wide(py));
	for (let k = 0; k < 4; k++) pods.ball(shoulder.clone().add(v3(Math.cos(k * 1.6) * 0.03, 0.012 + (k % 2) * 0.012, Math.sin(k * 1.6) * 0.03)), 0.021, 'pod', 1.4, 5);
	const slab = new Sprout();
	const [sa, sy] = [2.6, 0.2];
	const flank = v3(Math.cos(sa) * 0.206, sy, Math.sin(sa) * 0.206);
	const [out, aside] = [v3(Math.cos(sa), 0, Math.sin(sa)), v3(-Math.sin(sa), 0, Math.cos(sa))];
	const p = (s: number, y: number, o: number) => flank.clone().addScaledVector(aside, s).addScaledVector(out, o).add(v3(0, y, 0));
	slab.face([p(-0.05, -0.08, -0.012), p(0.05, -0.08, -0.012), p(0.05, 0.08, -0.012), p(-0.05, 0.08, -0.012)], 'flank').face([p(-0.05, -0.08, -0.012), p(0.05, -0.08, -0.012), p(0.036, -0.06, 0.012), p(-0.036, -0.06, 0.012)], 'cactus').face([p(-0.036, -0.06, 0.012), p(0.036, -0.06, 0.012), p(0.036, 0.06, 0.012), p(-0.036, 0.06, 0.012)], 'flank', 0.3, 1).face([p(-0.036, 0.06, 0.012), p(0.036, 0.06, 0.012), p(0.05, 0.08, -0.012), p(-0.05, 0.08, -0.012)], 'cactus');
	return {
		body: body.build(),
		holds: [
			{ act: 'gather-cacti-needle' as const, at: v3(0, tall + 0.06, 0), r: 0.05, piece: spray.build() },
			{ act: 'gather-cacti-seeds' as const, at: shoulder.clone().add(v3(0, 0.02, 0)), r: 0.045, piece: pods.build() },
			{ act: 'gather-raw-cacti' as const, at: flank, r: 0.06, piece: slab.build() },
		],
	};
};
/** Flat pads one on another, with fruit along their edges: what is still green is left. */
const pear = () => {
	const body = new Sprout();
	const holds: Hold[] = [];
	const pad = (at: Vector3, turn: number, lean: number, r: number) => {
		const [side, up] = [v3(Math.cos(turn), 0, Math.sin(turn)), v3(-Math.sin(turn) * lean, 1, Math.cos(turn) * lean).normalize()];
		const out = side.clone().cross(up).normalize();
		const c = at.clone().addScaledVector(up, r * 1.15);
		const rim = Array.from({ length: 10 }, (_, k) => {
			const a = (k / 10) * Math.PI * 2 - Math.PI / 2;
			return c.clone().addScaledVector(side, Math.cos(a) * r * (Math.sin(a) < 0 ? 0.82 : 1)).addScaledVector(up, Math.sin(a) * r * 1.2);
		});
		for (const s of [-1, 1])
			rim.forEach((p, k) => {
				const next = rim[(k + 1) % 10];
				const mid = c.clone().addScaledVector(out, s * 0.022);
				body.face(s > 0 ? [p, next, mid] : [next, p, mid], 'cactus', 0.35, 0.8, false);
			});
		for (let k = 0; k < 7; k++) {
			const q = c.clone().addScaledVector(side, Math.cos(k * 2.4) * r * 0.6).addScaledVector(up, Math.sin(k * 2.4) * r * 0.7);
			for (const s of [-1, 1]) body.face([q.clone().addScaledVector(side, 0.004), q.clone().addScaledVector(side, -0.004), q.clone().addScaledVector(out, s * 0.05).addScaledVector(up, 0.01)], 'spine', 0, 0.3);
		}
		return (a: number) => ({ at: c.clone().addScaledVector(side, Math.cos(a) * r).addScaledVector(up, Math.sin(a) * r * 1.2), out: side.clone().multiplyScalar(Math.cos(a)).addScaledVector(up, Math.sin(a)) });
	};
	const fruit = ({ at, out }: { at: Vector3; out: Vector3 }, ripe: boolean) => {
		const c = at.clone().addScaledVector(out, 0.03);
		holds.push({ act: ripe ? 'gather-prickly-pear' : null, at: c, r: 0.04, piece: new Sprout().stem([at, at.clone().addScaledVector(out, 0.012), at.clone().addScaledVector(out, 0.05), at.clone().addScaledVector(out, 0.062)], 0.016, 0.022, ripe ? 'pear' : 'green', 6).ball(c, 0.025, ripe ? 'pear' : 'green', 1.1, 6).build() });
	};
	const low = pad(v3(0, -0.03, 0), 0.2, 0.1, 0.14);
	const [left, right] = [pad(low(2.2).at, 0.5, 0.25, 0.115), pad(low(0.8).at, -0.2, -0.2, 0.12)];
	const top = pad(right(1.7).at, 0.6, 0.15, 0.09);
	[[left, 1.2, true], [left, 2.1, false], [top, 1.1, true], [top, 2, true], [right, 0.5, false]].forEach(([of, a, ripe]) => fruit((of as typeof low)(a as number), ripe as boolean));
	return { body: body.build(), holds };
};
/** A dragonfruit in a clay pot, its long stems up over a stake and down again. */
const pitaya = () => {
	const body = new Sprout();
	body.turned(v3(0, 0, 0), [[0.13, 0], [0.18, 0.26], [0.2, 0.26], [0.2, 0.31], [0.17, 0.31]], 'clay', 9).turned(v3(0, 0, 0), [[0.17, 0.28], [0, 0.29]], 'soil', 9, 0.5, 0.7).stem([v3(0, 0.28, 0), v3(0, 1.15, 0)], 0.022, 0.018, 'wood', 5);
	const holds: Hold[] = [];
	for (let k = 0; k < 8; k++) {
		const a = k * 0.785 + 0.2;
		const [out, long] = [v3(Math.cos(a), 0, Math.sin(a)), 0.45 + (k % 3) * 0.12];
		const arch = [out.clone().multiplyScalar(0.05).setY(0.3), out.clone().multiplyScalar(0.03).setY(0.75), out.clone().multiplyScalar(0.06).setY(1.14), out.clone().multiplyScalar(0.2).setY(1.2), out.clone().multiplyScalar(0.3).setY(1.08), out.clone().multiplyScalar(0.33).setY(1.12 - long)];
		body.stem(arch, 0.024, 0.016, 'cactus', 3);
		if (k % 2) continue;
		const [tip, ripe] = [arch[5], k !== 4];
		const b = new Sprout().ball(tip.clone().add(v3(0, -0.05, 0)), 0.042, ripe ? 'pitaya' : 'green', 1.25, 7);
		for (let i = 0; i < 9; i++) {
			const [t, y] = [i * 2.4, -0.09 + i * 0.009];
			b.leaf(tip.clone().add(v3(Math.cos(t) * 0.034, y, Math.sin(t) * 0.034)), t, 0.036, 0.024, -0.008, 0.012, ripe ? (i % 2 ? 'pitaya' : 'green') : 'green', 0.4, 1);
		}
		holds.push({ act: ripe ? 'gather-dragonfruit' : null, at: tip.clone().add(v3(0, -0.02, 0)), r: 0.055, piece: b.build() });
	}
	return { body: body.build(), holds };
};

/** Every plant's shape. */
export const WILDS: Record<Wild, () => Grown> = { buttercup, cornflower, clover, tulip, rose, sunflower, lavender, allium, bellflower, orchid, herb, bush, porcini, bolete, agaric, chanterelle, jack, mushroom, deathcap, barrel, pear, pitaya };
