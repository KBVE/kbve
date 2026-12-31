import { fill, type Placed, shelve } from './books';
import { CELL } from './dungeon';
import { lathe } from './lathe';
import { GREAT } from './plan';
import { carcass, chance, half } from './masonry';
import { type Arch, BOWL, CANDLES, DRINKS, type Hall, LEAF, LINTEL, type Prop, PROPS, THICK } from './props';
import { Builder, GRAND, HIGH, PLATE, Tile } from './room';
import { type Box, OUT } from './warren';
import { Mesh, Vector3 } from 'three';

/** The bar on each face of a leaf: how far in from its free edge, how far off the middle of the wood, and how high its middle is. */
export const BAR = { in: 0.12, off: 0.095, y: 1.29, thick: 0.028 };
const TALL = 0.34;
/** The iron straps across a leaf: how high each is, and how far it runs from the hinge. */
export const STRAPS = [0.3, 1.02, 1.98];
export const RUNS = 0.8;

/** A leaf's faces, each with its planks upright, which a box's are not. */
function planks(): Builder {
	const v = (x: number, y: number, z: number) => new Vector3(x, y, z);
	const [up, half] = [v(0, LINTEL, 0), THICK / 2];
	return new Builder()
		.quad(v(0, 0, half), v(LEAF, 0, 0), up, Tile.wood)
		.quad(v(LEAF, 0, -half), v(-LEAF, 0, 0), up, Tile.wood)
		.quad(v(0, 0, -half), v(0, 0, half * 2), up, Tile.wood)
		.quad(v(LEAF, 0, half), v(0, 0, -half * 2), up, Tile.wood);
}

/** The sides of an upright timber, its grain upright too. */
export function post(b: Builder, { lo, hi }: Box): void {
	const v = (x: number, z: number) => new Vector3(x, lo.y, z);
	const up = new Vector3(0, hi.y - lo.y, 0);
	const round = [v(lo.x, hi.z), v(hi.x, hi.z), v(hi.x, lo.z), v(lo.x, lo.z)];
	round.forEach((at, i) => b.quad(at, round[(i + 1) % 4].clone().sub(at), up, Tile.timber));
}

/** A leaf with its ironwork. */
export function leaf(): Mesh['geometry'] {
	const [x, low] = [LEAF - BAR.in, BAR.y - TALL / 2];
	const b = planks().box(x, low - 0.03, 0, 0.07, TALL + 0.06, THICK + 0.01, Tile.steel);
	for (const y of [low + 0.02, low + TALL - 0.045]) b.box(x, y, 0, 0.022, 0.025, BAR.off * 2, Tile.steel);
	for (const side of [-1, 1]) b.box(x, low, side * BAR.off, BAR.thick, TALL, BAR.thick, Tile.steel);
	for (const y of STRAPS) {
		b.box(RUNS / 2, y, 0, RUNS, 0.07, THICK + 0.016, Tile.steel);
		b.box(0.02, y - 0.04, 0, 0.045, 0.15, THICK + 0.05, Tile.steel);
		for (let i = 1; i <= 3; i++) b.box((RUNS * i) / 3 - 0.04, y + 0.018, 0, 0.034, 0.034, THICK + 0.04, Tile.steel);
	}
	return b.build();
}

/** A vase `wide` across its radius, from the foot to the lip and down inside. */
export const vase = (wide: number, high: number) => [[0.55, 0], [1, 0.4], [0.9, 0.7], [0.5, 0.86], [0.68, 1], [0.45, 0.96], [0.3, 0.7]].map(([r, y]) => [r * wide, y * high]);

/** How many staves a barrel has, its radius at a share of its height, and where its hoops are. */
export const STAVES = 12;
export const bulge = (y: number) => (PROPS.barrel.w / 2) * (0.8 + 0.22 * Math.sin(Math.PI * y));
export const HOOPS = [0.06, 0.27, 0.67, 0.88];
export const HOOP = 0.06;

export function barrel(): Mesh['geometry'] {
	const { h } = PROPS.barrel;
	const rim = bulge(1) - 0.025;
	const b = lathe(new Builder(), { outline: [0, 0.25, 0.5, 0.75, 1].map((y) => [bulge(y), y * h]).concat([[rim, h], [rim, h - 0.05]]), round: STAVES, tile: Tile.wood, staves: true });
	// The lid's boards all run one way.
	const on = (k: number) => new Vector3(Math.cos((k / STAVES) * Math.PI * 2) * rim, h - 0.05, Math.sin((k / STAVES) * Math.PI * 2) * rim);
	const lie = [new Vector3(-rim - 0.04, h - 0.05, rim), new Vector3(2.1, 0, 0), new Vector3(0, 0, -CELL * 2), Tile.wood] as const;
	for (let k = 1; k + 1 < STAVES; k++) b.face([on(0), on(k), on(k + 1)], new Vector3(0, 1, 0), ...lie);
	for (const y of HOOPS) {
		const [low, high] = [bulge(y), bulge(y + HOOP)];
		lathe(b, { outline: [[low - 0.01, y * h], [low + 0.012, y * h], [high + 0.012, (y + HOOP) * h], [high - 0.01, (y + HOOP) * h]], round: STAVES, tile: Tile.steel });
	}
	return b.build();
}

/** A torch, from its flame at the origin down. */
export function stick(b: Builder): Builder {
	lathe(b, { outline: [[0.016, -0.48], [0.032, -0.1], [0, -0.1]], round: 6, tile: Tile.timber });
	return lathe(b, { outline: [[0.03, -0.17], [0.062, -0.07], [0.05, -0.07], [0.028, -0.12]], round: 6, tile: Tile.steel });
}
export const torch = () => stick(new Builder()).build();

/** A torch on the iron that holds it to the wall behind, which is away from +z. The plate goes on into the wall, for the stone under it is not quite flat. */
export function sconce(): Mesh['geometry'] {
	const { w, h, low } = PLATE;
	const b = stick(new Builder()).box(0, -low - h / 2, -OUT - 0.02, w, h, 0.06, Tile.steel).box(0, -0.3, -OUT / 2, 0.03, 0.03, OUT, Tile.steel).box(0, -0.38, 0.05 - OUT, 0.026, 0.09, 0.05, Tile.steel);
	for (const y of [0.03, h - 0.055]) b.box(0, y - low - h / 2, 0.014 - OUT, 0.026, 0.026, 0.016, Tile.steel);
	return lathe(b, { outline: [[0.03, -0.31], [0.04, -0.31], [0.04, -0.265], [0.03, -0.265]], round: 6, tile: Tile.steel }).build();
}

/** A bowl of fire on three chains, from the flame at the origin up to a great hall's ceiling. */
export function bowl(): Mesh['geometry'] {
	const { r, y } = BOWL;
	const b = lathe(new Builder(), { outline: [[0.06, -0.34], [r * 0.7, -0.24], [r, -0.04], [r * 1.06, 0.02], [r * 0.94, 0.02], [r * 0.6, -0.14], [0, -0.17]], round: 10, tile: Tile.steel });
	const top = GRAND - y;
	for (let k = 0; k < 3; k++) {
		const turn = (k / 3) * Math.PI * 2;
		const links = 12;
		for (let i = 0; i < links; i++) {
			const t = (i + 0.5) / links;
			const out = r * (1 - t * 0.92);
			b.box(Math.cos(turn) * out, t * (top - 0.02) - 0.04, Math.sin(turn) * out, i % 2 ? 0.05 : 0.018, (top / links) * 1.05, i % 2 ? 0.018 : 0.05, Tile.steel);
		}
	}
	return b.box(0, top - 0.3, 0, 0.2, 0.3, 0.2, Tile.steel).build();
}

/** A few carcasses, no two alike. */
const CARCASSES = Array.from({ length: 4 }, (_, k) => {
	const b = new Builder();
	carcass(b, new Vector3(), (i) => chance(k, i, 61));
	return b;
});

/** How far a great hall's course of stone and its piers stand out from the wall, and how wide a pier is, in metres. */
const COURSE = 0.17;
export const PIER = { out: 0.22, w: 0.62 };

/** What a great hall has that other rooms do not: a course of stone where its walls go on up, piers that bear its roof, and what lies in it. */
export function grand(b: Builder, { lo, hi, nests }: Hall, cave: boolean): void {
	const [mx, mz, long] = [(lo.x + hi.x) / 2, (lo.z + hi.z) / 2, hi.x - lo.x];
	for (const side of cave ? [] : [-1, 1]) {
		const off = long / 2 - COURSE / 2;
		b.box(mx, HIGH - 0.05, mz + side * off, long, 0.26, COURSE, Tile.stone).box(mx + side * off, HIGH - 0.05, mz, COURSE, 0.26, long, Tile.stone);
		// No way in is ever between two modules.
		for (let i = 1; i < GREAT * 2 - 1; i += 2) {
			const along = (i + 0.5) * CELL - long / 2;
			for (const [y, h, more] of [[0, 0.34, 0.07], [0.34, GRAND - 0.7, 0], [GRAND - 0.36, 0.36, 0.09]]) {
				const [w, out] = [PIER.w + more * 2, PIER.out + more];
				const at = side * (long / 2 - out / 2);
				b.box(mx + along, y, mz + at, w, h, out, more ? Tile.stone : Tile.brick, 1.2).box(mx + at, y, mz + along, out, h, w, more ? Tile.stone : Tile.brick, 1.2);
			}
		}
	}
	nests.forEach((n, i) => {
		const inward = new Vector3(mx - n.x, 0, mz - n.z).normalize();
		b.paste(CARCASSES[i % CARCASSES.length], new Vector3(n.x, 0, n.z).addScaledVector(inward, 0.55), chance(n.x, n.z, 62) * Math.PI * 2);
	});
}

/** A road's arch: how wide it is and how thick, how far its piers come in and are thick over it, and how high it springs and rises, in metres. */
const ARCH = { w: CELL * 2, thick: 0.62, pier: 0.3, springs: 2.5, top: 4.35, parts: 10 };

/** How far a part of it is kept from the edge of its tile, as a share. */
const EDGE = 0.1;

/** Two piers and what is built over them, up to the ceiling. */
export function arch(b: Builder, { x, z, turned }: Arch): void {
	const { w, thick, pier, springs, top, parts } = ARCH;
	const v = (along: number, y: number, out: number) => (turned ? new Vector3(x + out, y, z + along) : new Vector3(x + along, y, z + out));
	const box = (along: number, y: number, wide: number, high: number, deep: number, tile: typeof Tile.stone | typeof Tile.brick) => b.box(v(along, 0, 0).x, y, v(along, 0, 0).z, turned ? deep : wide, high, turned ? wide : deep, tile, 1.2);
	const half = w / 2 - pier;
	for (const side of [-1, 1]) {
		const on = side * (w / 2 - pier / 2);
		box(on, 0, pier + 0.1, 0.3, thick + 0.14, Tile.stone);
		box(on, 0.3, pier, springs - 0.3, thick, Tile.brick);
		box(on, springs - 0.16, pier + 0.12, 0.18, thick + 0.12, Tile.stone);
	}
	const bow = (k: number) => {
		const turn = Math.PI * (1 - k / parts);
		return [Math.cos(turn) * half, springs + Math.sin(turn) * (top - springs)];
	};
	const [up, tile] = [new Vector3(0, CELL * 2, 0), CELL * 2];
	/** How far into the tile each part begins, so that none runs over its edge. */
	const shift = (k: number) => EDGE + ((k * 0.23) % 0.6);
	for (const side of [-1, 1]) {
		const face = (points: [number, number][]) => b.face(points.map(([a, y]) => v(a, y, (side * thick) / 2)), v(0, 0, side).sub(v(0, 0, 0)), v(-w / 2, 0, (side * thick) / 2), v(tile, 0, 0).sub(v(0, 0, 0)), up, Tile.brick);
		for (let k = 0; k < parts; k++) {
			const [[a, y], [c, l]] = [bow(k), bow(k + 1)];
			face([[a, y], [c, l], [c, GRAND], [a, GRAND]]);
			// Its stones stand a little proud of what they bear.
			const out = (r: number) => [a, c].map((p, i): [number, number] => [p * (1 + r / half), springs + ([y, l][i] - springs) * (1 + r / (top - springs))]);
			const [inner, outer] = [out(0), out(0.26)];
			const proud = (side * (thick + 0.08)) / 2;
			const across = new Vector3().subVectors(v(inner[1][0], inner[1][1], 0), v(inner[0][0], inner[0][1], 0)).setLength(tile);
			const rise = new Vector3().crossVectors(across, v(0, 0, 1).sub(v(0, 0, 0))).setLength(tile);
			if (rise.y < 0) rise.negate();
			b.face([...inner, ...outer.reverse()].map(([p, q]) => v(p, q, proud)), v(0, 0, side).sub(v(0, 0, 0)), v(inner[0][0], inner[0][1], proud).addScaledVector(across, -shift(k)).addScaledVector(rise, -EDGE), across, rise, Tile.stone);
		}
		for (const end of [-1, 1]) face([[(end * w) / 2, springs], [end * half, springs], [end * half, GRAND], [(end * w) / 2, GRAND]]);
	}
	for (let k = 0; k < parts; k++) {
		const [[a, y], [c, l]] = [bow(k), bow(k + 1)];
		const middle = ((k + 0.5) / parts) * Math.PI;
		const deep = (thick + 0.08) / 2;
		const under = v(Math.cos(middle), -Math.sin(middle), 0).sub(v(0, 0, 0));
		const run = new Vector3().subVectors(v(c, l, 0), v(a, y, 0)).setLength(tile);
		b.face([v(a, y, -deep), v(c, l, -deep), v(c, l, deep), v(a, y, deep)], under, v(a, y, -deep).addScaledVector(run, -shift(k)), run, v(0, 0, tile).sub(v(0, 0, 0)), Tile.stone);
	}
}

/** A table's timbers, its legs last: the middle of each one's foot, then its length, height and depth. */
export const TIMBERS = (() => {
	const { w, h, long = w } = PROPS.table;
	const [x, z] = [long / 2 - 0.12, w / 2 - 0.1];
	return [
		...[-1, 0, 1].map((i) => [0, h - 0.05, (i * w) / 3, long - Math.abs(i) * 0.03, 0.05, w / 3 - 0.012]),
		...[-1, 1].map((i) => [0, h - 0.15, i * z, x * 2, 0.1, 0.035]),
		[0, 0.16, 0, x * 2, 0.06, 0.05],
		...[-1, 1].map((i) => [i * x, 0.15, 0, 0.06, 0.08, z * 2]),
		...[-1, 1].flatMap((i) => [-1, 1].map((k) => [i * x, 0, k * z, 0.085, h - 0.05, 0.085])),
	];
})();

/** A table with a plate on it. */
export function table(): Mesh['geometry'] {
	const { h } = PROPS.table;
	const v = (x: number, y: number, z: number) => new Vector3(x, y, z);
	const b = new Builder();
	TIMBERS.forEach(([x, y, z, w, high, d], i) => (i < TIMBERS.length - 4 ? b.box(x, y, z, w, high, d, Tile.timber, 2) : post(b, { lo: v(x - w / 2, y, z - d / 2), hi: v(x + w / 2, y + high, z + d / 2) })));
	return b.box(0.12, h, 0.1, 0.24, 0.014, 0.24, Tile.steel).build();
}

/** A stool's timbers, as `TIMBERS` has a table's. */
export const STOOL = (() => {
	const { w, h } = PROPS.stool;
	const out = w / 2 - 0.05;
	return [[0, h - 0.045, 0, w, 0.045, w], ...[-1, 1].map((i) => [0, 0.14, i * out, out * 2, 0.035, 0.03]), ...[-1, 1].flatMap((i) => [-1, 1].map((k) => [i * out, 0, k * out, 0.055, h - 0.045, 0.055]))];
})();

export function stool(): Mesh['geometry'] {
	const b = new Builder();
	for (const [x, y, z, w, h, d] of STOOL) b.box(x, y, z, w, h, d, Tile.timber);
	return b.build();
}

/** A shelf's boards, as `TIMBERS` has a table's, without a back. */
export const BOARDS = (() => {
	const { w, h, long = w } = PROPS.shelf;
	return [...[-1, 1].map((i) => [i * (long / 2 - 0.025), 0, 0, 0.05, h, w]), ...[0.08, 0.56, 1.04, 1.52, h - 0.04].map((y) => [0, y, 0, long - 0.1, 0.04, w - 0.02])];
})();
/** The books of each kind of shelf there is, their backs to its +z. */
export const BOOKS = Array.from({ length: 4 }, (_, k) => {
	const { w, long = w } = PROPS.shelf;
	return fill(k + 5, [0.12, 0.6, 1.08, 1.56], [0.055 - long / 2, long / 2 - 0.055], w / 2 - 0.035, [{ ...CANDLES.shelf![0], r: 0.1 }, ...DRINKS.shelf!.map((at) => ({ ...at, r: 0.075 }))]);
});

export function shelf(books: Placed[]): Mesh['geometry'] {
	const b = new Builder();
	for (const [x, y, z, w, h, d] of BOARDS) b.box(x, y, z, w, h, d, Tile.timber, 3);
	return shelve(b, books).build();
}

/** How a well is hollowed: how wide it is within, by half, how high its water stands and its bed lies, and how round it is. */
export const WELL = { inner: PROPS.well.w * 0.33, stands: 0.5, deep: 0.3, round: 14 };

/** A ring of stone, down to the bed of the water in it. */
export function well(): Mesh['geometry'] {
	const { w, h } = PROPS.well;
	const { inner, deep, round } = WELL;
	const r = w / 2;
	const b = lathe(new Builder(), { outline: [[r, 0], [r, 0.12], [r - 0.07, 0.15], [r - 0.07, h - 0.14], [r, h - 0.12], [r, h]], round, tile: Tile.stone });
	lathe(b, { outline: [[inner, h], [inner, deep]], round, tile: Tile.stone });
	const ring = (wide: number, y: number) => Array.from({ length: round }, (_, k) => new Vector3(Math.cos((k / round) * Math.PI * 2) * wide, y, Math.sin((k / round) * Math.PI * 2) * wide));
	const [edge, lip, rim] = [ring(r, h), ring(inner, h), ring(inner, deep)];
	edge.forEach((at, k) => {
		const next = (k + 1) % round;
		b.face([at, edge[next], lip[next], lip[k]], new Vector3(0, 1, 0), new Vector3(-1, h, -1), new Vector3(4.8, 0, 0), new Vector3(0, 0, 4.8), Tile.stone);
	});
	return b.face(rim, new Vector3(0, 1, 0), new Vector3(-1, deep, -1), new Vector3(2.4, 0, 0), new Vector3(0, 0, 2.4), Tile.rock).build();
}

/** A stone table with a steel bowl for the fire. */
export function altar(): Mesh['geometry'] {
	const { w, h } = PROPS.altar;
	return new Builder().box(0, 0, 0, w, 0.14, w, Tile.rock).box(0, 0.14, 0, w * 0.6, h - 0.3, w * 0.6, Tile.rock).box(0, h - 0.16, 0, w, 0.16, w, Tile.rock).box(0, h, 0, 0.3, 0.07, 0.3, Tile.steel).build();
}

/** The two faces of a cracked wall, flush with the walls beside it. `halves` are the halves of the tile that each shows, as `half` has them. */
export function cracked(halves: number[]): Mesh['geometry'] {
	const b = new Builder();
	const up = new Vector3(0, CELL * 2, 0);
	[1, -1].forEach((side, i) => {
		const [from, along] = [new Vector3((-CELL / 2) * side, 0, (CELL / 2) * side), new Vector3(CELL * 2 * side, 0, 0)];
		const at = (x: number, y: number) => from.clone().addScaledVector(along, x).setY(y);
		const origin = at(-halves[i] / 2, 0);
		const face = (low: number, high: number, tile: typeof Tile.brick | typeof Tile.cracked) => b.face([at(0, low), at(0.5, low), at(0.5, high), at(0, high)], new Vector3(0, 0, side), origin, along, up, tile);
		face(0, CELL, Tile.cracked);
		face(CELL, HIGH, Tile.brick);
	});
	return b.build();
}

/** The halves that a cracked wall's faces show where it stands. */
export function shown(p: Prop): number[] {
	return [1, -1].map((side) => {
		const out = p.turned ? new Vector3(side, 0, 0) : new Vector3(0, 0, side);
		const along = p.turned ? new Vector3(0, 0, -side) : new Vector3(side, 0, 0);
		return half(new Vector3(p.x, 0, p.z).addScaledVector(out, CELL / 2).addScaledVector(along, -CELL / 2), along, out.negate());
	});
}
