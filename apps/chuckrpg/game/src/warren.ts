import { Rock, wild } from './cavern';
import { BLOCK, CELL, type Cells, keepIn, outlook, type Slope, SPAN, type Spot, struck, type Torch } from './dungeon';
import { beyond, GUARDS, within } from './furnish';
import { gives } from './floors';
import { AROUND, halled, landing } from './modules';
import { PIER } from './joinery';
import { block } from './layout';
import { bed, inside, LID, SHELF } from './hollow';
import { half, sags, vaulted } from './masonry';
import { scaled } from './painting';
import { bars, blocks, type Fixture, type Slab, stands, surround } from './fixture';
import { jut, type Lode } from './lode';
import { type Block, DEEP, type Flame, girth, type Hall, type Heap, JAMB, LEAF, LINTEL, type Prop, type PropKind, PROPS, THICK } from './props';
import { type Face, GRAND, HIGH, type Seat } from './room';
import { ahead } from './shadow';
import { shaft } from './shaft';
import { floorOf, bends, crossing, lean, levelOf, ready, rise, stairAt, stairs, tread, type Stair, within as inLevel } from './stairs';
import { APART as BLOCKS } from './stairs';
import { lifted, type Shaft, sink } from './lift';
import type { Footing } from './walker';
import { dip, STANDS } from './water';
import { Vector3 } from 'three';

/** Past the fog even in a corner of the picture. */
export const SIGHT = 26;
/** How far off blocks are laid out before anything asks for them, which is past all that does, and kept. It is further, or some would be laid out over and over. */
const AHEAD = SIGHT + SPAN * 1.5;
const KEPT = AHEAD + SPAN / 2;

export const key = (bx: number, bz: number) => `${bx},${bz}`;

/** How far a torch's flame is from its wall, how far it is kept from a corner, how low a wall may be looked at to put one up, and how far it is kept from others and from tall things, in metres. */
export const OUT = 0.15;
const EDGES = 0.3;
const LOW = 0.7;
const APART = 0.75;

/** How high a step up is no hindrance, in metres. */
export const CLIMBS = 0.35;

/** How much of its height a vein keeps as rubble. */
const FALLEN = 0.6;
/** How many cells from stairs to a cave walls begin to fail. */
const FAILS = 6;

export interface Box {
	lo: Vector3;
	hi: Vector3;
}

/** A box on a prop, `along` its width and up from `y`; a turned door's width runs along z. */
export function boxed(p: Prop, along: number, y: number, w: number, h: number, d: number): Box {
	const [x, z, dx, dz] = p.turned ? [p.x, p.z + along, d / 2, w / 2] : [p.x + along, p.z, w / 2, d / 2];
	return { lo: new Vector3(x - dx, y, z - dz), hi: new Vector3(x + dx, y + h, z + dz) };
}

/** What goes when a prop is broken or a door opened. */
function body(p: Prop): Box {
	const { w, h, long = w } = PROPS[p.kind];
	const k = p.kind === 'painting' ? scaled(p.which!) : 1;
	return p.kind === 'door' ? boxed(p, 0, 0, LEAF * 2, LINTEL, THICK) : boxed(p, 0, p.y ?? 0, long * k, h * k, w);
}

/** A doorway's jambs and lintel, which outlast its door. */
function frame(p: Prop): Box[] {
	const side = (CELL - JAMB) / 2;
	return [boxed(p, -side, 0, JAMB, LINTEL, DEEP), boxed(p, side, 0, JAMB, LINTEL, DEEP), boxed(p, 0, LINTEL, CELL, HIGH - LINTEL, DEEP)];
}

/** Where a way from `from` enters a box, as a share of it and the axis it enters along, or null. */
function enters({ lo, hi }: Box, from: Vector3, way: Vector3): [number, number] | null {
	let [enter, leave, axis] = [-Infinity, Infinity, 0];
	for (let k = 0; k < 3; k++) {
		const go = way.getComponent(k) || 1e-9;
		const [a, b] = [(lo.getComponent(k) - from.getComponent(k)) / go, (hi.getComponent(k) - from.getComponent(k)) / go];
		if (Math.min(a, b) > enter) [enter, axis] = [Math.min(a, b), k];
		leave = Math.min(leave, Math.max(a, b));
	}
	return enter >= 0 && enter < leave && enter <= 1 ? [enter, axis] : null;
}

/** The face of a box that is met so. */
function faced(box: Box, from: Vector3, way: Vector3, [share, axis]: [number, number]): Face {
	const on = -Math.sign(way.getComponent(axis));
	const plane = (on > 0 ? box.hi : box.lo).getComponent(axis);
	const at = from.clone().addScaledVector(way, share).setComponent(axis, plane);
	return { at, normal: new Vector3().setComponent(axis, on), lo: box.lo.clone().setComponent(axis, plane), hi: box.hi.clone().setComponent(axis, plane) };
}

/** Moves someone as wide as `r` out of a box, the shorter way. */
function aside(at: Spot, r: number, lo: Vector3, hi: Vector3): void {
	const [x, z] = [(lo.x + hi.x) / 2, (lo.z + hi.z) / 2];
	const [dx, dz] = [at.x - x, at.z - z];
	const [px, pz] = [(hi.x - lo.x) / 2 + r - Math.abs(dx), (hi.z - lo.z) / 2 + r - Math.abs(dz)];
	if (px <= 0 || pz <= 0) return;
	if (px < pz) at.x += Math.sign(dx || 1) * px;
	else at.z += Math.sign(dz || 1) * pz;
}

/** What has been done to a warren, as a save has it. */
export interface WarrenKept {
	blows: [string, number][];
	ajar: [string, number][];
	risen: string[];
	pulled: string[];
	cold: string[];
	hung: Flame[];
	put: number;
	/** The fixtures that have been worked. */
	worked?: string[];
	/** And those that were stopped on their way, or were on it. */
	moving?: [string, number][];
}

export type MarkKind = 'blows' | 'door' | 'taken' | 'worked' | 'hung';
/** How a thing is other than it was laid out: 0 for not at all. */
export interface Mark {
	kind: MarkKind;
	id: string;
	value: number;
	/** Where it is, for a torch that was put up. */
	at?: { x: number; y: number; z: number };
}

/** A world without edges, as much of it as anyone is near. */
export class Warren {
	private readonly blocks = new Map<string, Block>();
	/** The heaps that have got up, by their ids. */
	readonly risen = new Set<string>();
	/** Blows taken, by prop, kept when its block is let go: what was broken stays broken. */
	private readonly blows = new Map<string, number>();
	/** Which way each open door was pushed. */
	private readonly ajar = new Map<string, number>();
	/** Doors last moved by a kick. */
	private readonly kicked = new Set<string>();
	private last: { bx: number; bz: number; b: Block } | null = null;
	/** Open doors in someone's hand, and how far open each is held, 0 to 1. */
	private readonly gripped = new Map<string, number>();
	/** Torches that have been taken off their walls, by their ids, and those that were put up. */
	private readonly pulled = new Set<string>();
	readonly hung: Flame[] = [];
	private put = 0;
	/** Altars already prayed at. */
	private readonly cold = new Set<string>();
	/** The fixtures that are no longer as they were made, by their ids, and how far those that are on their way have got, 0 to 1. */
	readonly worked = new Set<string>();
	readonly moving = new Map<string, number>();
	/** Gates that have been let down, which a winch would else hold. */
	readonly falls = new Set<string>();
	/** Told of what is there no longer, so that whatever lay on it can go too. */
	gone: (box: Box) => void = () => {};
	/** Told of each prop as it breaks. */
	broke: (p: Prop) => void = () => {};
	/** The same of one that others broke. */
	wrecked: (p: Prop) => void = () => {};
	/** Told of the block of one that stands again. */
	mended: (block: string) => void = () => {};
	/** Where each level's flames lean to, if they do. */
	private readonly drawn = new Map<number, Spot | null>();
	/** Where the player begins, and comes back to after a death. */
	start: Spot;

	/** Where the lift goes. Set before anything is built. */
	shaft: Shaft | null = null;
	/** Where the player will soon be, if that is not by the stairs they are near. */
	next: Spot | null = null;

	/** `seat` finds where a torch sits well on the stones; without it they hang where they are put. */
	constructor(
		readonly seed: number,
		private readonly seat: Seat | null = null,
		/** Whether to start at the door of a guarded hall. */
		readonly lair = false,
	) {
		this.shaft = shaft(seed);
		this.start = (lair && this.threshold()) || landing(this.seed, 0, 0)!;
	}

	keep(): WarrenKept {
		const { blows, ajar, risen, pulled, cold, hung, put, worked, moving } = this;
		return { blows: [...blows], ajar: [...ajar], risen: [...risen], pulled: [...pulled], cold: [...cold], hung: [...hung], put, worked: [...worked], moving: [...moving] };
	}

	/** Has all that was done done again, and starts at `at`. Before anything is built. */
	restore(kept: WarrenKept, at: Spot): void {
		for (const [id, n] of kept.blows) this.blows.set(id, n);
		for (const [id, way] of kept.ajar) this.ajar.set(id, way);
		for (const id of kept.risen) this.risen.add(id);
		for (const id of kept.pulled) this.pulled.add(id);
		for (const id of kept.cold) this.cold.add(id);
		this.hung.push(...kept.hung);
		this.put = kept.put;
		for (const id of kept.worked ?? []) this.worked.add(id);
		for (const [id, far] of kept.moving ?? []) this.moving.set(id, far);
		this.start = { ...at };
	}

	/** Outside a door of the nearest guarded hall, the one with the fewest about. */
	private threshold(): Spot | null {
		for (let far = 2; far < 20; far++)
			for (let bx = -far; bx <= far; bx++)
				for (const bz of new Set([Math.abs(bx) - far, far - Math.abs(bx)])) {
					if (!halled(this.seed, bx, bz)) continue;
					const { foes, hall, heaps, props } = this.block(bx, bz);
					if (heaps.filter((h) => h.guard).length < GUARDS) continue;
					const out = props
						.filter((p) => p.kind === 'door')
						.flatMap((p) => [-CELL, CELL].map((d) => ({ p, at: p.turned ? { x: p.x + d, z: p.z } : { x: p.x, z: p.z + d } })))
						.filter(({ p, at }) => !within(hall!, at) && within(hall!, beyond(p, at)) && this.open(Math.floor(at.x / CELL), Math.floor(at.z / CELL)))
						.map(({ at }) => ({ at, near: Math.min(Infinity, ...foes.map((f) => Math.hypot(f.x - at.x, f.z - at.z))) }))
						.sort((a, b) => b.near - a.near)[0];
					if (out) return out.at;
				}
		return null;
	}

	/** Which way to look at the start: into the hall, or the longest way. */
	get outlook(): number {
		const door = this.lair && this.props(this.start, CELL + 0.5).find((p) => p.kind === 'door' && this.halls(this.start, SPAN).some((h) => within(h, beyond(p, this.start))));
		const { head } = this.block(0, 0);
		if (!door && head && Math.hypot(head.x - this.start.x, head.z - this.start.z) < CELL) return head.yaw;
		return door ? Math.atan2(this.start.x - door.x, this.start.z - door.z) : outlook(this.open, this.start);
	}

	/** The place that every flame in a level of works leans toward: the great hall by its first block. */
	draught(x: number): Spot | null {
		const bx = Math.floor(x / SPAN);
		const level = levelOf(bx);
		if (!floorOf(bx).works) return null;
		if (!this.drawn.has(level)) {
			const [own, bz] = AROUND.map(([dx, dz]) => [level * BLOCKS + dx, dz]).find(([bx, bz]) => halled(this.seed, bx, bz))!;
			this.drawn.set(level, { x: (own + 0.5) * SPAN, z: (bz + 0.5) * SPAN });
		}
		return this.drawn.get(level)!;
	}

	block(bx: number, bz: number): Block {
		// Asked for cell by cell, so most often it is the one before.
		if (this.last?.bx === bx && this.last.bz === bz) return this.last.b;
		let b = this.blocks.get(key(bx, bz));
		if (!b) {
			this.blocks.set(key(bx, bz), (b = block(this.seed, bx, bz)));
			const { shaft } = this;
			if (shaft && bz === shaft.bz && inLevel(bx) === shaft.own) sink(shaft, levelOf(bx), b);
			b.torches.forEach((t, i) => Object.assign(t, { id: t.id ?? `${bx},${bz},t${i}` }, t.altar || t.wax ? {} : t.hangs ? (b!.ledges ? { y: t.y + this.rock.ceiling(t.x, t.z) } : {}) : this.settle(t)));
		}
		this.last = { bx, bz, b };
		return b;
	}

	readonly open: Cells = (x, z) => {
		const [bx, bz] = [Math.floor(x / BLOCK), Math.floor(z / BLOCK)];
		return this.block(bx, bz).open[(z - bz * BLOCK) * BLOCK + x - bx * BLOCK] === 1;
	};

	/** The slope of a cell's floor, if it is of stairs or of a cavern's shelves. */
	readonly slope = (x: number, z: number): Slope | null => {
		const s = this.stair(x, z);
		if (s) return { y: (px, pz) => rise(s, px, pz), lean: lean(s, x, z) };
		const [bx, bz] = [Math.floor(x / BLOCK), Math.floor(z / BLOCK)];
		if (!floorOf(bx).cave) return null;
		const { ledges } = this.block(bx, bz);
		const i = (z - bz * BLOCK) * BLOCK + x - bx * BLOCK;
		if (!ledges || (!ledges.lift[i] && !ledges.lean[i])) return null;
		return { y: (_, pz) => bed(ledges, i, Math.min(1, Math.max(0, pz / CELL - z))), lean: (ledges.lean[i] * SHELF) / CELL };
	};

	/** How high a cell's floor is at `at` along z, where it is no stairs. */
	readonly bed = (x: number, z: number, at: number): number => (this.stair(x, z) ? 0 : (this.slope(x, z)?.y(0, at) ?? 0));

	/** Whether somewhere is in a cavern. */
	hollow({ x, z }: Spot): boolean {
		return this.lid(Math.floor(x / CELL), Math.floor(z / CELL)) === LID;
	}

	/** The stairs a cell is of, or null. */
	readonly stair = (x: number, z: number): Stair | null => stairAt(this.seed, x, z);
	readonly lift = (x: number, z: number) => lifted(this.shaft, levelOf(Math.floor(x / BLOCK)), x, z);
	readonly ready = (at: Spot) => this.next ?? ready(this.seed, at);
	readonly crossing = (at: Spot) => crossing(this.seed, at);
	readonly bends: Cells = (x, z) => bends(this.seed)(x, z);
	/** How far gone a cell's walls are, 0 to 1: all the more the nearer it is to stairs that go down to a cave. */
	readonly fails = (x: number, z: number): number => {
		const [bx, bz] = [Math.floor(x / BLOCK), Math.floor(z / BLOCK)];
		// What hangs on a wall or stands against it needs it whole.
		if (!gives(levelOf(bx)) || this.taken(x, z) || this.lift(x, z) || this.block(bx, bz).torches.some((t) => Math.floor(t.x / CELL) === x && Math.floor(t.z / CELL) === z)) return 0;
		const s = stairs(this.seed, bx, bz).find((s) => s.down);
		const far = s ? Math.abs(x - s.x) + Math.abs(z - s.z + 1) : Infinity;
		return far > FAILS ? 0 : far < 2 ? 1 : 1 - far / (FAILS + 1);
	};
	/** The rock of those levels that are caves. */
	readonly rock = new Rock(this.open, (x, z) => !!this.stair(x, z) || !!this.lift(x, z), (bx, bz) => stairs(this.seed, bx, bz).length > 0 || (!!this.shaft && bz === this.shaft.bz && inLevel(bx) === this.shaft.own), (x, z, at) => this.bed(x, z, at), (x, z) => this.lid(x, z), (x, z) => this.dip(x, z));

	/** How high the ceiling is drawn over a place. Built ones sag, and `footing.roof` does not know of it. */
	ceiling(at: Spot): number {
		const [x, z] = [Math.floor(at.x / CELL), Math.floor(at.z / CELL)];
		const over = vaulted(this, this.high(x, z), wild(x, z));
		return this.footing.roof!(at) - (over(x, z) ? sags(over, at.x, at.z) : 0);
	}

	/** How far the floor of a cave is worn down by water, in metres. */
	private dip(x: number, z: number): number {
		const [cx, cz] = [Math.floor(x / CELL), Math.floor(z / CELL)];
		const [bx, bz] = [Math.floor(cx / BLOCK), Math.floor(cz / BLOCK)];
		const { pools } = floorOf(bx).cave ? this.block(bx, bz) : {};
		return pools ? dip(pools, x / CELL - bx * BLOCK, z / CELL - bz * BLOCK) : 0;
	}

	/** How deep the water is somewhere, in metres. */
	wade({ x, z }: Spot): number {
		const [cx, cz] = [Math.floor(x / CELL), Math.floor(z / CELL)];
		return this.open(cx, cz) && !this.bed(cx, cz, z) ? Math.max(0, this.dip(x, z) - STANDS) : 0;
	}

	/** How high a cell's ceiling is over its floor, in metres. */
	readonly high = (x: number, z: number): number => this.lid(x, z) - this.bed(x, z, (z + 0.5) * CELL);

	/** The same, over where a floor is that is no shelf. */
	readonly lid = (x: number, z: number): number => {
		const [bx, bz] = [Math.floor(x / BLOCK), Math.floor(z / BLOCK)];
		const { hall, tall, ledges } = this.block(bx, bz);
		if (ledges && inside(x - bx * BLOCK, z - bz * BLOCK)) return LID;
		if (tall[(z - bz * BLOCK) * BLOCK + x - bx * BLOCK]) return GRAND;
		if (!hall) return HIGH;
		const [mx, mz] = [(x + 0.5) * CELL, (z + 0.5) * CELL];
		return mx > hall.lo.x && mx < hall.hi.x && mz > hall.lo.z && mz < hall.hi.z ? GRAND : HIGH;
	};

	/** Whether a cracked wall fills a cell, or did until it was broken. */
	readonly filled: Cells = (x, z) => this.block(Math.floor(x / BLOCK), Math.floor(z / BLOCK)).props.some((p) => p.kind === 'wall' && Math.floor(p.x / CELL) === x && Math.floor(p.z / CELL) === z);

	/** Whether something stands in a cell. */
	readonly taken: Cells = (x, z) => {
		const { props, veins } = this.block(Math.floor(x / BLOCK), Math.floor(z / BLOCK));
		const is = (px: number, pz: number) => Math.floor(px / CELL) === x && Math.floor(pz / CELL) === z;
		return props.some((p) => p.kind !== 'painting' && is(p.x, p.z)) || !!veins?.some((v) => is(v.x + Math.sin(v.yaw) * v.d, v.z + Math.cos(v.yaw) * v.d));
	};

	/** The blocks within `range` metres, nearest first. */
	near(at: Spot, range = SIGHT): { bx: number; bz: number; far: number }[] {
		const out = [];
		for (let bz = Math.floor((at.z - range) / SPAN); bz <= Math.floor((at.z + range) / SPAN); bz++)
			for (let bx = Math.floor((at.x - range) / SPAN); bx <= Math.floor((at.x + range) / SPAN); bx++) {
				const gap = (p: number, b: number) => Math.max(0, b * SPAN - p, p - (b + 1) * SPAN);
				const far = Math.hypot(gap(at.x, bx), gap(at.z, bz));
				if (far <= range) out.push({ bx, bz, far });
			}
		return out.sort((a, b) => a.far - b.far);
	}

	/** The heaps within `range` metres that still lie there. */
	heaps(at: Spot, range: number): Heap[] {
		return this.near(at, range).flatMap(({ bx, bz }) => this.block(bx, bz).heaps.filter((h) => !this.risen.has(h.id) && Math.hypot(h.x - at.x, h.z - at.z) < range));
	}

	standing(p: Prop): boolean {
		return !PROPS[p.kind].blows || (this.blows.get(p.id) ?? 0) < PROPS[p.kind].blows;
	}

	props(at: Spot, range: number): Prop[] {
		return this.near(at, range).flatMap(({ bx, bz }) => this.block(bx, bz).props.filter((p) => Math.abs(p.x - at.x) < range && Math.abs(p.z - at.z) < range && this.standing(p)));
	}

	fixtures(at: Spot, range: number): Fixture[] {
		return this.near(at, range).flatMap(({ bx, bz }) => (this.block(bx, bz).fixtures ?? []).filter((f) => Math.abs(f.x - at.x) < range && Math.abs(f.z - at.z) < range));
	}

	/** The veins of ore within `range` metres. */
	veins(at: Spot, range: number): Lode[] {
		return this.near(at, range).flatMap(({ bx, bz }) => (this.block(bx, bz).veins ?? []).filter((v) => Math.abs(v.x - at.x) < range && Math.abs(v.z - at.z) < range));
	}

	/** What of a vein stands out of its wall, lower once it is rubble. */
	juts(v: Lode): Box {
		const { x0, x1, y0, y1, z0, z1 } = jut(v);
		return { lo: new Vector3(x0, y0, z0), hi: new Vector3(x1, this.worked.has(v.id) ? y0 + (y1 - y0) * FALLEN : y1, z1) };
	}

	/** How far a fixture is from how it was made, 0 to 1. */
	moved(f: Fixture): number {
		return this.moving.get(f.id) ?? +this.worked.has(f.id);
	}

	/** What of a fixture is in the way of those who walk. */
	barriers(f: Fixture): Box[] {
		if (f.kind === 'gate') return [...this.surround(f).filter((b) => b.lo.y < 1.9), ...(blocks(f, this.moved(f)) ? [bars(f, 0)] : [])];
		const own = stands(f);
		return own ? [own] : [];
	}

	/** The stone about a gate. */
	surround(f: Fixture): Box[] {
		return surround(f, this.high(Math.floor(f.x / CELL), Math.floor(f.z / CELL)));
	}

	/** The halls within `range` metres, nearest first. */
	halls(at: Spot, range: number): Hall[] {
		return this.near(at, range).flatMap(({ bx, bz }) => (halled(this.seed, bx, bz) ? (this.block(bx, bz).hall ?? []) : []));
	}

	/** Where a torch near a wall of its cell hangs on that wall. */
	private settle(t: Torch): Torch {
		const d = ahead(t).negate();
		const u = new Vector3(-d.z, 0, d.x);
		const from = new Vector3((Math.floor(t.x / CELL) + 0.5) * CELL, 0, (Math.floor(t.z / CELL) + 0.5) * CELL).addScaledVector(d, CELL / 2).addScaledVector(u, -CELL / 2);
		const left = half(from, u, d) * CELL;
		const along = Math.min(CELL - EDGES, Math.max(EDGES, new Vector3(t.x, 0, t.z).sub(from).dot(u)));
		const foot = this.slope(Math.floor(t.x / CELL), Math.floor(t.z / CELL))?.y(t.x, t.z) ?? 0;
		const cave = wild(Math.floor(t.x / CELL), Math.floor(t.z / CELL)) && !this.rock.built(Math.floor(t.x / CELL), Math.floor(t.z / CELL));
		const to = (cave ? null : this.seat)?.(left + along, t.y - foot, left + EDGES, left + CELL - EDGES) ?? { along: left + along, y: t.y - foot };
		from.addScaledVector(u, to.along - left).addScaledVector(d, -OUT);
		if (cave) from.addScaledVector(d, this.rock.shift(from.x + d.x * OUT, to.y, from.z + d.z * OUT).dot(d));
		return { x: from.x, z: from.z, y: to.y + foot };
	}

	/** Where a torch would hang if it were put up on the wall that is looked at from `from` toward `to`, or null. */
	bare(from: Vector3, to: Vector3): Torch | null {
		const face = this.footing.struck(from, to);
		if (!face || face.of || face.iron || face.normal.y) return null;
		// From the flat of the wall, or where rock goes back it would be in the next cell.
		const at = face.at.clone();
		at.setComponent(face.normal.x ? 0 : 2, (face.normal.x ? face.lo.x : face.lo.z) + (face.normal.x || face.normal.z) * OUT);
		const [cx, cz] = [Math.floor(at.x / CELL), Math.floor(at.z / CELL)];
		if (this.filled(cx, cz) || this.stair(cx, cz)) return null;
		const foot = this.bed(cx, cz, at.z);
		const up = face.at.y - foot;
		// The side of a shelf is too low to hang one on.
		if (up < LOW || up > HIGH - 0.5 || face.hi.y - foot < HIGH - 0.5) return null;
		// Clear of the corner, or it would be taken for the other wall's.
		const keep = (v: number, c: number) => Math.min((c + 1) * CELL - EDGES, Math.max(c * CELL + EDGES, v));
		const t = this.settle({ ...(face.normal.x ? { x: at.x, z: keep(at.z, cz) } : { x: keep(at.x, cx), z: at.z }), y: foot + Math.min(2.1, Math.max(1.6, up + 0.2)) });
		const far = (p: Spot) => Math.hypot(p.x - t.x, p.z - t.z);
		if (this.torches(t).some((o) => far(o) < APART) || this.props(t, 1).some((p) => (p.kind === 'painting' || (!p.on && PROPS[p.kind].h > 1.2)) && far(p) < APART)) return null;
		if (this.veins(t, 2.5).some((v) => far(v) < 2)) return null;
		if (this.fixtures(t, 1.2).some((f) => f.kind !== 'gate' && far(f) < 0.8)) return null;
		const { hall } = this.block(Math.floor(cx / BLOCK), Math.floor(cz / BLOCK));
		if (hall && this.high(cx, cz) > HIGH) {
			const along = face.normal.x ? (t.z - hall.lo.z) / CELL : (t.x - hall.lo.x) / CELL;
			if (Math.floor(along) % 2 && Math.abs((along % 1) - 0.5) * CELL < PIER.w / 2 + 0.25) return null;
		}
		return t;
	}

	/** Takes a torch off its wall. */
	pull({ id }: Flame): void {
		const i = this.hung.findIndex((t) => t.id === id);
		if (i < 0) this.pulled.add(id);
		else this.hung.splice(i, 1);
	}

	/** Puts a torch up where `bare` says. */
	hang(at: Torch): void {
		// Others put them up as well, so a number alone would not do.
		this.hung.push({ ...at, id: `put ${this.put++} ${Math.random().toString(36).slice(2, 8)}` });
	}

	/** All that is not as it was laid out, but what is only for the one who did it. A lift is each player's own, and the valley sees to its doors. */
	marks(): Mark[] {
		const of = (kind: MarkKind, all: Iterable<[string, number]>) => Array.from(all, ([id, value]): Mark => ({ kind, id, value }));
		const once = (ids: Iterable<string>) => Array.from(ids, (id): [string, number] => [id, 1]);
		return [
			...of('blows', this.blows),
			...of('door', this.ajar).filter(({ id }) => !id.startsWith('gate ')),
			...of('taken', once(this.pulled)),
			...of('worked', once(this.worked)).filter(({ id }) => !id.includes(',lift ')),
			...this.hung.map(({ id, x, y, z }): Mark => ({ kind: 'hung', id, value: 1, at: { x, y, z } })),
		];
	}

	/** Has something as others have made it. */
	mark({ kind, id, value, at }: Mark): void {
		const block = this.blocks.get(id.split(',', 2).join());
		if (kind === 'blows') {
			const p = block?.props.find((p) => p.id === id);
			const stood = p && this.standing(p);
			if (value) this.blows.set(id, value);
			else this.blows.delete(id);
			if (p && !stood && this.standing(p)) this.mended(id.split(',', 2).join());
			if (!stood || this.standing(p)) return;
			if (!this.swung(p)) this.gone(body(p));
			this.wrecked(p);
		} else if (kind === 'door') {
			const p = block?.props.find((p) => p.id === id);
			if (p && value && !this.swung(p)) this.gone(body(p));
			this.swing({ id }, value);
		} else if (kind === 'taken') {
			if (value) this.pulled.add(id);
			else this.pulled.delete(id);
		} else if (kind === 'hung') {
			const i = this.hung.findIndex((t) => t.id === id);
			if (i >= 0 && !value) this.hung.splice(i, 1);
			else if (i < 0 && value && at) this.hung.push({ ...at, id });
		} else {
			if (this.worked.has(id) === !!value) return;
			const f = block?.fixtures?.find((f) => f.id === id);
			if (f?.kind === 'gate') this.moving.set(id, this.moved(f));
			if (value) this.worked.add(id);
			else this.worked.delete(id);
			if (value) this.falls.delete(id);
			else this.falls.add(id);
		}
	}

	torches(at: Spot): Flame[] {
		return [...this.near(at).flatMap(({ bx, bz }) => (this.block(bx, bz).torches as Flame[]).filter((t) => this.burns(t))), ...this.hung.filter((t) => Math.hypot(t.x - at.x, t.z - at.z) < SIGHT)];
	}

	/** An altar's fire goes out with its gift, and a torch is gone once it is taken. */
	burns(of: { altar?: string; id?: string }): boolean {
		return of.altar ? !this.cold.has(of.altar) : !this.pulled.has(of.id!);
	}

	spend(p: Prop): void {
		this.cold.add(p.id);
	}

	/** What still stands on a prop. */
	upon(p: Prop): Prop[] {
		return this.props(p, 1).filter((q) => q.on === p.id);
	}

	/** Whether force keeps blows off a prop, and what comes of one at `on`, going `way`. */
	warded: (p: Prop) => boolean = () => false;
	rebuffs: (p: Prop, on: Vector3, way: Vector3) => void = () => {};

	/** One blow on a prop; true when it is the one that breaks it. */
	smash(p: Prop): boolean {
		if (!PROPS[p.kind].blows || !this.standing(p)) return false;
		this.blows.set(p.id, (this.blows.get(p.id) ?? 0) + 1);
		if (this.standing(p)) return false;
		if (!this.swung(p)) this.gone(body(p));
		this.broke(p);
		return true;
	}

	/** Takes a prop away whole. */
	strip(p: Prop): void {
		this.blows.set(p.id, PROPS[p.kind].blows);
	}

	/** 0 for a shut door, or which way it was pushed. */
	swung(p: Prop): number {
		return this.ajar.get(p.id) ?? 0;
	}

	/** Holds an open door part of the way shut. It is still open to walk through, until it is pushed. */
	hold(p: Prop, wide: number): void {
		this.gripped.set(p.id, wide);
	}

	letGo(p: Pick<Prop, 'id'>): void {
		this.gripped.delete(p.id);
	}

	/** How far round a door's leaves are, or are on their way to: 1 or -1 wide open, 0 shut. */
	turned(p: Prop): number {
		return this.swung(p) * (this.gripped.get(p.id) ?? 1);
	}

	slammed(p: Prop): boolean {
		return this.kicked.has(p.id);
	}

	/** Whether a door would move for someone at `from`, who may be standing in its way. */
	moves(p: Prop, from: Spot): boolean {
		return !this.ajar.has(p.id) || Math.abs(p.turned ? from.x - p.x : from.z - p.z) > 0.5;
	}

	/** Opens a door away from whoever is at `from`, or shuts it if nobody there is in its way. */
	push(p: Prop, from: Spot, kick = false): void {
		if (!this.moves(p, from)) return;
		this.letGo(p);
		if (kick) this.kicked.add(p.id);
		else this.kicked.delete(p.id);
		if (this.ajar.delete(p.id)) return;
		this.ajar.set(p.id, (p.turned ? from.x - p.x : from.z - p.z) > 0 ? -1 : 1);
		if (!p.gate) this.gone(body(p));
	}

	/** Has a door stand as it does for others: 0 shut, or which way it was pushed. */
	swing(p: Pick<Prop, 'id'>, way: number): void {
		this.letGo(p);
		this.kicked.delete(p.id);
		if (way) this.ajar.set(p.id, way);
		else this.ajar.delete(p.id);
	}

	/** The place on a prop nearest someone: a door is as wide as its way. */
	facing(p: Prop, at: Spot): Spot {
		const most = p.kind === 'table' || p.kind === 'shelf' || p.kind === 'bench' || p.kind === 'settle' || p.kind === 'desk' || p.kind === 'rack' ? 0.6 : p.kind === 'bunk' ? 0.85 : p.kind === 'painting' ? 0.2 : p.kind === 'coffin' ? 0.3 : 0.8;
		const along = (from: number, to: number) => from + Math.min(most, Math.max(-most, to - from));
		if (p.kind === 'wall') {
			const near = (from: number, to: number) => from + Math.sign(to - from) * (CELL / 2 - 0.1);
			return p.turned ? { x: near(p.x, at.x), z: along(p.z, at.z) } : { x: along(p.x, at.x), z: near(p.z, at.z) };
		}
		if (p.kind !== 'door' && !PROPS[p.kind].long) return p;
		return p.turned ? { x: p.x, z: along(p.z, at.z) } : { x: along(p.x, at.x), z: p.z };
	}

	/** The nearest breakable thing in front of someone, or of one kind, or null. */
	ahead(at: Spot, yaw: number, reach = 1.9, kind?: PropKind, among: readonly Prop[] = this.props(at, reach + 1)): Prop | null {
		let [best, most]: [Prop | null, number] = [null, reach];
		for (const p of among) {
			if (kind ? p.kind !== kind : this.swung(p) || p.on) continue;
			const on = this.facing(p, at);
			const [dx, dz] = [on.x - at.x, on.z - at.z];
			const far = Math.hypot(dx, dz);
			if ((!kind && !PROPS[p.kind].blows) || far >= most || -dx * Math.sin(yaw) - dz * Math.cos(yaw) < far * 0.75) continue;
			[best, most] = [p, far];
		}
		return best;
	}

	/** Lets go of blocks that are near none of `by`. They come back the same. */
	/** Lays out the nearest block round `by` that is not yet, for one takes a good part of a frame. Returns whether there was one. */
	scout(...by: Spot[]): boolean {
		for (const at of by)
			for (const { bx, bz } of this.near(at, AHEAD))
				if (!this.blocks.has(key(bx, bz))) return !!this.block(bx, bz);
		return false;
	}

	forget(...by: Spot[]): void {
		this.last = null;
		const keep = new Set(by.flatMap((at) => this.near(at, KEPT)).map((b) => key(b.bx, b.bz)));
		for (const k of this.blocks.keys()) if (!keep.has(k)) this.blocks.delete(k);
	}

	/** Whether a block is laid out, so that asking for its cells costs nothing. */
	laid(bx: number, bz: number): boolean {
		return this.blocks.has(key(bx, bz));
	}

	get held(): number {
		return this.blocks.size;
	}

	/** Where what would have met the flat of a wall, a floor or a ceiling meets the rock there instead, or null if that is too far back. */
	private uneven(face: Face, from: Vector3, way: Vector3): Face | null {
		const on = face.at.clone().addScaledVector(face.normal, 1e-3);
		if (this.stair(Math.floor(on.x / CELL), Math.floor(on.z / CELL))) return face;
		const toward = -way.dot(face.normal);
		const back = -this.rock.shift(face.at.x, face.at.y, face.at.z).dot(face.normal);
		// Along a wall it would go on for ever.
		const more = back / Math.max(toward, way.length() * 0.3);
		const share = Math.max(0, face.at.distanceTo(from) / way.length() + more);
		if (share > 1) return null;
		return { ...face, at: from.clone().addScaledVector(way, share) };
	}

	/** The jambs of the ways out, which are built in once it is known where those are. */
	frames: Slab[] = [];

	readonly footing: Footing = {
		collide: (at, r, y = 0) => {
			for (const p of this.props(at, 2)) {
				if (this.swung(p) || p.on) continue;
				const h = (p.y ?? 0) + PROPS[p.kind].h;
				const [w, d] = girth(p);
				const [dx, dz] = [at.x - p.x, at.z - p.z];
				const [px, pz] = [w / 2 + r - Math.abs(dx), d / 2 + r - Math.abs(dz)];
				if (y >= h || px <= 0 || pz <= 0) continue;
				if (px < pz) at.x += Math.sign(dx || 1) * px;
				else at.z += Math.sign(dz || 1) * pz;
			}
			for (const f of this.fixtures(at, 2)) {
				for (const { lo, hi } of this.barriers(f)) if (y < hi.y) aside(at, r, lo, hi);
			}
			for (const { lo, hi } of this.frames) if (y < hi.y) aside(at, r, lo, hi);
			for (const v of this.veins(at, 3)) {
				const { lo, hi } = this.juts(v);
				if (y < hi.y && y > lo.y - 1) aside(at, r, lo, hi);
			}
			// A shelf is a wall to whoever is below it.
			keepIn((x, z) => this.open(x, z) && this.bed(x, z, at.z) <= Math.max(0, y) + CLIMBS, at, r);
		},
		ground: (at, r, y) => {
			const stair = this.stair(Math.floor(at.x / CELL), Math.floor(at.z / CELL));
			// A body goes up and down smoothly, and what is thrown down lies on a step.
			if (stair) return (r ? rise : tread)(stair, at.x, at.z);
			const bed = this.bed(Math.floor(at.x / CELL), Math.floor(at.z / CELL), at.z);
			return this.props(at, 1.5).reduce((top, p) => {
				const h = (p.y ?? 0) + PROPS[p.kind].h;
				const [w, d] = girth(p);
				return !p.on && h <= y && Math.abs(at.x - p.x) < w / 2 + r && Math.abs(at.z - p.z) < d / 2 + r ? Math.max(top, h) : top;
			}, bed || 0 - this.dip(at.x, at.z));
		},
		wade: (at) => this.wade(at),
		roof: (at) => this.lid(Math.floor(at.x / CELL), Math.floor(at.z / CELL)) + (wild(Math.floor(at.x / CELL), 0) ? Math.min(0, this.rock.ceiling(at.x, at.z)) : 0) + (this.stair(Math.floor(at.x / CELL), Math.floor(at.z / CELL)) ? this.slope(Math.floor(at.x / CELL), Math.floor(at.z / CELL))!.y(at.x, at.z) : 0),
		struck: (from, to, sight = false) => {
			const way = to.clone().sub(from);
			let face = struck(this.open, from, to, this.high, this.slope);
			if (face && wild(Math.floor(from.x / CELL), 0)) face = this.uneven(face, from, way);
			let first = face ? face.at.distanceTo(from) / way.length() : Infinity;
			const middle = { x: (from.x + to.x) / 2, z: (from.z + to.z) / 2 };
			const range = Math.hypot(way.x, way.z) / 2 + CELL;
			for (const box of this.frames) {
				const met = enters(box, from, way);
				if (!met || met[0] >= first) continue;
				first = met[0];
				face = faced(box, from, way, met);
			}
			for (const { bx, bz } of this.near(middle, range)) {
				const { fixtures = [], props, veins = [] } = this.block(bx, bz);
				for (const v of veins) {
					if (Math.abs(v.x - middle.x) > range + 1 || Math.abs(v.z - middle.z) > range + 1) continue;
					const box = this.juts(v);
					const met = enters(box, from, way);
					if (!met || met[0] >= first) continue;
					first = met[0];
					face = faced(box, from, way, met);
				}
				for (const f of fixtures) {
					if (Math.abs(f.x - middle.x) > range || Math.abs(f.z - middle.z) > range) continue;
					const own = stands(f);
					const iron = (sight && !f.solid) || f.kind !== 'gate' ? null : bars(f, this.moved(f));
					for (const box of [...(f.kind === 'gate' ? this.surround(f) : own ? [own] : []), ...(iron ? [iron] : [])]) {
						const met = enters(box, from, way);
						if (!met || met[0] >= first) continue;
						first = met[0];
						face = { ...faced(box, from, way, met), iron: box === iron };
					}
				}
				for (const p of props) {
					if (Math.abs(p.x - middle.x) > range || Math.abs(p.z - middle.z) > range) continue;
					const boxes = p.kind === 'door' ? frame(p) : [];
					if (this.standing(p) && !this.swung(p)) boxes.push(body(p));
					for (const box of boxes) {
						const met = enters(box, from, way);
						if (!met || met[0] >= first) continue;
						first = met[0];
						face = { ...faced(box, from, way, met), of: p };
					}
				}
			}
			return face;
		},
	};
}
