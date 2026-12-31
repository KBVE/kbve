import { Vector3 } from 'three';
import { BLOCK, CELL, dice, type Spot } from './dungeon';
import type { Beside } from './furnish';
import { haven, mix } from './modules';
import { PROPS, type Block, type PropKind } from './props';
import { Builder, Tile } from './room';

/** A line hung with the name tags of the dead, from a wall to the next one or to a stake short of it. */
export interface Wire {
	id: string;
	a: Spot;
	b: Spot;
	/** Whether it ends at a stake. */
	stake: boolean;
}

/** How high a line hangs at its ends and how far it sags for each metre of it, how far apart its tags are and how long each is, in metres. */
export const LINE = { y: 1.32, sags: 0.022, each: 0.21, tag: 0.15 };
/** How far off the middle of a wall's cell each of its two coffins stands. */
const PAIR = 0.6;
/** What a room here is for. One is as likely as it is often here. */
const PURPOSES = ['vault', 'vault', 'vault', 'names', 'names', 'laying out'] as const;
/** Of how many slots one is empty, how many lines a room has at most, how long one may be in cells, and how near anything else it may pass, in metres. */
const EMPTY = 7;
const LINES = 3;
const LONG = 5;
const PAST = 0.62;

const off = (p: Spot, { a, b }: Pick<Wire, 'a' | 'b'>) => {
	const [x, z] = [b.x - a.x, b.z - a.z];
	const k = Math.min(1, Math.max(0, ((p.x - a.x) * x + (p.z - a.z) * z) / (x * x + z * z)));
	return Math.hypot(p.x - a.x - x * k, p.z - a.z - z * k);
};

/** Puts the dead into a crypt's rooms, upright along the walls, and strings their names across. */
export function inter(seed: number, bx: number, bz: number, against: Beside[], made: Block): void {
	const roll = dice(mix(seed, bx, bz, 22));
	const put = (kind: PropKind, at: Spot, turned?: boolean) => made.props.push({ id: `${bx},${bz},${made.props.length}`, kind, ...at, ...(turned === undefined ? {} : { turned }) });
	const wires: Wire[] = (made.wires = []);
	const start = haven(seed, bx, bz, made);
	const same = (a: Spot, b: Spot | null) => a.x === b?.x && a.z === b.z;
	const altar = made.props.find((p) => p.kind === 'altar');
	const open = (p: Spot) => {
		const [x, z] = [Math.floor(p.x / CELL) - bx * BLOCK, Math.floor(p.z / CELL) - bz * BLOCK];
		return x >= 0 && z >= 0 && x < BLOCK && z < BLOCK && made.open[z * BLOCK + x] === 1;
	};
	for (const room of new Set(against.map((a) => a.room))) {
		const all = against.filter((a) => a.room === room && a.clear && !same(a.middle, start));
		if (altar && all.some((a) => Math.hypot(a.middle.x - altar.x, a.middle.z - altar.z) < CELL / 2)) continue;
		const purpose = PURPOSES[roll(PURPOSES.length)];
		for (const wall of all) {
			const turned = wall.at(1).x !== wall.middle.x;
			const free = (at: Spot, far: number) => ![...made.props.filter((p) => p.kind !== 'coffin'), ...made.torches].some((p) => Math.hypot(p.x - at.x, p.z - at.z) < far);
			if (purpose === 'laying out' && roll(2)) {
				const at = wall.at(CELL / 2 - PROPS.table.w / 2 - 0.1);
				if (free(at, 1.6) && !made.props.some((p) => p.kind === 'coffin' && Math.hypot(p.x - at.x, p.z - at.z) < 1.5)) put('table', at, turned);
				continue;
			}
			for (const along of [-PAIR, PAIR]) {
				const at = wall.at(CELL / 2 - PROPS.coffin.w / 2 - 0.06, along);
				// In a corner the two walls' would stand in one another.
				if (roll(EMPTY) && free(at, 1.05) && !made.props.some((p) => p.kind === 'coffin' && Math.hypot(p.x - at.x, p.z - at.z) < 1.1)) put('coffin', at, turned);
			}
		}
		const most = wires.length + (purpose === 'names' ? 1 + roll(LINES) : roll(2));
		for (let tries = 8; tries > 0 && wires.length < most && all.length; tries--) {
			const wall = all[roll(all.length)];
			const [a, next] = [wall.at(CELL / 2 - 0.02), wall.at(CELL / 2 - 1.02)];
			const way = { x: next.x - a.x, z: next.z - a.z };
			let cells = 0;
			while (cells <= LONG && open({ x: a.x + way.x * (cells + 0.5) * CELL, z: a.z + way.z * (cells + 0.5) * CELL })) cells++;
			// There is always a way round, so none is strung where there is no room for one.
			if (cells < 2 || cells > LONG) continue;
			const far = (cells - 1) * CELL + 0.5;
			const wire = { id: `${bx},${bz},w${wires.length}`, a, b: { x: a.x + way.x * far, z: a.z + way.z * far }, stake: true };
			const apart = (w: Wire) => [w.a, w.b].every((p) => off(p, wire) > 0.9) && [wire.a, wire.b].every((p) => off(p, w) > 0.9);
			if (made.props.every((p) => p.kind === 'coffin' ? off(p, wire) > 0.35 : off(p, wire) > PAST + (PROPS[p.kind].long ?? PROPS[p.kind].w) / 2) && made.heaps.every((h) => off(h, wire) > 1) && made.torches.every((t) => off(t, wire) > 0.5) && wires.every(apart)) wires.push(wire);
		}
	}
}

/** One block of a crypt in how many has a necromancer, and how far from the dead who stand there their coffin is, in metres. */
const TOMBS = 3;
const ALONE = 2.5;

/** Has a necromancer lie in one of a block's coffins. */
export function entomb(seed: number, bx: number, bz: number, made: Block): void {
	const roll = dice(mix(seed, bx, bz, 71));
	if (roll(TOMBS)) return;
	const all = made.props.filter((p) => p.kind === 'coffin' && made.foes.every((f) => Math.hypot(f.x - p.x, f.z - p.z) > ALONE));
	if (all.length) made.tomb = all[roll(all.length)].id;
}

const v = (x: number, y: number, z: number) => new Vector3(x, y, z);
/** Half a coffin's width at each height, in metres, from its foot. */
const SHAPE = [[0, 0.235], [1.5, 0.385], [2.0, 0.23]];
const PLANK = 4.8;

/** A coffin on its end, its lid toward +z: planks upright, two iron bands, and a plate for the name. */
export function coffin(): Builder {
	const b = new Builder();
	const deep = PROPS.coffin.w / 2;
	const rim = [...SHAPE.map(([y, x]) => [x, y]), ...[...SHAPE].reverse().map(([y, x]) => [-x, y])];
	const lie = [v(-1.2, 0, 0), v(PLANK / 2, 0, 0), v(0, PLANK, 0)] as const;
	b.face(rim.map(([x, y]) => v(x, y, deep - 0.05)), v(0, 0, 1), ...lie, Tile.wood);
	// The lid lies on it, and is a little less.
	const lid = rim.map(([x, y]) => [x * 0.9, 0.05 + y * 0.95]);
	b.face(lid.map(([x, y]) => v(x, y, deep)), v(0, 0, 1), v(-0.9, 0, 0), v(PLANK / 2, 0, 0), v(0, PLANK, 0), Tile.wood);
	for (const [of, from, to] of [[rim, -deep, deep - 0.05], [lid, deep - 0.05, deep]] as const)
		of.forEach(([x, y], i) => {
			const [p, q] = of[(i + 1) % of.length];
			const along = v(p - x, q - y, 0);
			b.face([v(x, y, from), v(p, q, from), v(p, q, to), v(x, y, to)], v(y - q, p - x, 0).negate(), v(x, y, from), v(0, 0, PLANK / 2), along.setLength(PLANK), Tile.wood);
		});
	const wide = (y: number) => (y < SHAPE[1][0] ? SHAPE[0][1] + ((SHAPE[1][1] - SHAPE[0][1]) * y) / SHAPE[1][0] : SHAPE[1][1]);
	for (const y of [0.42, 1.28]) b.box(0, y, 0.004, wide(y) * 2 + 0.02, 0.05, deep * 2 + 0.014, Tile.steel);
	return b.box(0, 1.5, deep + 0.005, 0.2, 0.13, 0.016, Tile.steel);
}

/** What is left standing of a coffin once its lid is off, toward +z: it fits in one that is whole. */
export function husk(): Builder {
	const b = new Builder();
	const [back, front] = [-PROPS.coffin.w / 2 + 0.02, PROPS.coffin.w / 2 - 0.06];
	const lie = [v(-1.2, 0, 0), v(PLANK / 2, 0, 0), v(0, PLANK, 0)] as const;
	const at = (thick: number) => [...SHAPE.map(([y, x]) => [x - thick, thick + (y * (2 - 2 * thick)) / 2]), ...[...SHAPE].reverse().map(([y, x]) => [thick - x, thick + (y * (2 - 2 * thick)) / 2])];
	const [out, own] = [at(0.012), at(0.05)];
	b.face(own.map(([x, y]) => v(x, y, back)), v(0, 0, 1), ...lie, Tile.wood);
	own.forEach(([x, y], i) => {
		const j = (i + 1) % own.length;
		const [p, q] = own[j];
		const along = v(p - x, q - y, 0);
		b.face([v(x, y, front), v(p, q, front), v(p, q, back), v(x, y, back)], v(y - q, p - x, 0), v(x, y, back), v(0, 0, PLANK / 2), along.clone().setLength(PLANK), Tile.wood);
		b.face([v(out[i][0], out[i][1], front), v(out[j][0], out[j][1], front), v(p, q, front), v(x, y, front)], v(0, 0, 1), ...lie, Tile.wood);
	});
	return b;
}

/** The stone slot a coffin at the origin stands in: two jambs and what lies over them. */
export function slot(b: Builder, at: Spot, turned: boolean): void {
	const [deep, high] = [PROPS.coffin.w + 0.12, PROPS.coffin.h + 0.12];
	const box = (along: number, y: number, w: number, h: number, d: number) => b.box(at.x + (turned ? 0 : along), y, at.z + (turned ? along : 0), turned ? d : w, h, turned ? w : d, Tile.stone, 0.5);
	for (const side of [-1, 1]) box(side * 0.52, 0, 0.16, high, deep);
	box(0, high, 1.2, 0.22, deep + 0.08);
}

/** How long a rattle takes to run a metre along a line, how long it lasts, both in seconds, and how far a tag swings, in radians. */
const RUNS = 0.11;
const LASTS = 2.6;
const SWINGS = 1.15;
/** How fast tags swing. */
const BEAT = 11;

/** The way a tag hangs `t` seconds after the rattle came to it. */
export const sway = (t: number, own: number): number => (t <= 0 || t > LASTS ? 0 : SWINGS * Math.sin(t * (BEAT + own * 3)) * (1 - t / LASTS) ** 2);

/** One line as it is drawn. Its tags are moved in place, and only while they swing. */
export class Tags {
	readonly geometry;
	private readonly rest: Float32Array;
	private readonly hung: { from: number; to: number; along: number; pivot: Vector3; own: number }[] = [];
	private readonly axis: Vector3;
	readonly long: number;
	/** Where it was last struck, and how long ago. */
	private struck = { at: 0, t: Infinity, way: 1 };

	/** `pulls` is how far its tags hang over to one side while they are still, in radians. */
	constructor(readonly wire: Wire, private readonly pulls = 0) {
		const { a, b, stake, id } = wire;
		this.long = Math.hypot(b.x - a.x, b.z - a.z);
		this.axis = v(b.x - a.x, 0, b.z - a.z).normalize();
		const at = (s: number) => v(a.x, 0, a.z).addScaledVector(this.axis, s).setY(LINE.y - LINE.sags * this.long * 4 * (s / this.long) * (1 - s / this.long));
		const built = new Builder();
		const along = Math.abs(this.axis.x) > 0.5;
		const size = (w: number, d: number): [number, number] => (along ? [w, d] : [d, w]);
		const box = (p: Vector3, w: number, h: number, d: number, tile: typeof Tile.steel | typeof Tile.timber | typeof Tile.bone = Tile.steel) => built.box(p.x, p.y, p.z, size(w, d)[0], h, size(w, d)[1], tile);
		if (stake) box(at(this.long).setY(0), 0.07, LINE.y + 0.1, 0.07, Tile.timber);
		const spans = Math.ceil(this.long / 0.6);
		for (let i = 0; i < spans; i++) {
			const [p, q] = [at((i / spans) * this.long), at(((i + 1) / spans) * this.long)];
			const [over, side] = [v(0, 0.009, 0), v(-this.axis.z, 0, this.axis.x).multiplyScalar(0.009)];
			for (const w of [over, side]) for (const s of [1, -1]) built.face([p.clone().sub(w), q.clone().sub(w), q.clone().add(w), p.clone().add(w)], new Vector3().crossVectors(this.axis, w).multiplyScalar(s), p, this.axis.clone().multiplyScalar(4.8), v(0, 4.8, 0), Tile.steel);
		}
		let seed = 0;
		for (const c of id) seed = Math.imul(seed ^ c.charCodeAt(0), 0x01000193);
		const roll = dice(seed);
		for (let s = LINE.each; s < this.long - LINE.each / 2; s += LINE.each) {
			if (roll(9) === 0) continue;
			const pivot = at(s);
			const from = built.corners;
			const long = LINE.tag * (0.75 + roll(50) / 100);
			box(pivot.clone().setY(pivot.y - 0.05 - long), 0.085, long, 0.012, Tile.bone);
			box(pivot.clone().setY(pivot.y - 0.055), 0.012, 0.055, 0.012);
			this.hung.push({ from, to: built.corners, along: s, pivot, own: roll(100) / 100 });
		}
		this.geometry = built.build();
		this.rest = this.geometry.getAttribute('position').array.slice() as Float32Array;
		this.lay();
		this.geometry.computeBoundingSphere();
	}

	get still(): boolean {
		return this.struck.t === Infinity;
	}

	/** Where along it someone who went from `from` to `to` met it, or null. */
	met(from: Spot, to: Spot): number | null {
		const { a } = this.wire;
		const side = (p: Spot) => (p.x - a.x) * -this.axis.z + (p.z - a.z) * this.axis.x;
		const [was, is] = [side(from), side(to)];
		if (was > 0 === is > 0) return null;
		const k = was / (was - is);
		const s = (from.x + (to.x - from.x) * k - a.x) * this.axis.x + (from.z + (to.z - from.z) * k - a.z) * this.axis.z;
		return s > 0 && s < this.long ? s : null;
	}

	strike(at: number, way = 1): void {
		this.struck = { at, t: 0, way };
	}

	update(dt: number): void {
		if (this.still) return;
		this.struck.t += dt;
		if (this.struck.t > LASTS + this.long * RUNS) this.struck.t = Infinity;
		this.lay();
	}

	private lay(): void {
		const position = this.geometry.getAttribute('position');
		const [to, p] = [position.array as Float32Array, new Vector3()];
		for (const { from, to: end, along, pivot, own } of this.hung) {
			const t = this.struck.t === Infinity ? Infinity : this.struck.t - Math.abs(along - this.struck.at) * RUNS;
			const turn = this.pulls * (0.8 + own * 0.4) + this.struck.way * sway(t, own);
			for (let i = from * 3; i < end * 3; i += 3) {
				p.set(this.rest[i], this.rest[i + 1], this.rest[i + 2]).sub(pivot).applyAxisAngle(this.axis, turn).add(pivot);
				[to[i], to[i + 1], to[i + 2]] = [p.x, p.y, p.z];
			}
		}
		position.needsUpdate = true;
	}
}
