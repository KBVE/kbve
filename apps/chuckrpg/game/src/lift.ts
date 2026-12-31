import { type BufferGeometry, Vector3 } from 'three';
import { BLOCK, CELL, type Spot } from './dungeon';
import type { Fixture } from './fixture';
import { FLOORS } from './floors';
import { links } from './ironwork';
import { type Block, LINTEL } from './props';
import { Builder, HIGH, Tile } from './room';
import { APART } from './stairs';
import { SIDE, staff, type Station } from './station';
import { words } from './words';

/** Where the shaft is in every level it stops at: its block's place from the middle of the level, and the low module of the two by two that are kept as rock for it. */
export interface Shaft {
	own: number;
	bz: number;
	i: number;
	j: number;
}

/** Half the shaft's width and half the cage's, and how wide the opening at a landing is, in metres. */
const HALF = CELL;
const CAGE = HALF - 0.1;
const OPENS = 2;
/** The middle of that opening along the shaft's side, from the shaft's middle. */
const DOOR = -CELL / 2;
/** How high the cage is inside. */
const ROOM = 2.75;

/** How far apart the levers in the cage are. */
const APIECE = 0.72;

/** The low cell of the shaft in a level. The landing's doorway is the cell to the north of it. */
export const cellOf = (s: Shaft, level: number) => ({ x: (level * APART + s.own) * BLOCK + s.i * 2 + 1, z: s.bz * BLOCK + s.j * 2 + 1 });
/** The middle of the shaft in a level, in metres. */
export function middle(s: Shaft, level: number): Spot {
	const { x, z } = cellOf(s, level);
	return { x: (x + 1) * CELL, z: (z + 1) * CELL };
}
/** The room before its doors in a level. */
export function stationOf(s: Shaft, level: number): Station {
	const { x, z } = cellOf(s, level);
	return { x, z: z - 1 - SIDE };
}
/** What of a lift a cell is in a level, if anything. A window is in the south wall of a cell of the room. */
export type Lifted = 'shaft' | 'doorway' | 'station' | 'window' | null;
export function lifted(s: Shaft | null, level: number, x: number, z: number): Lifted {
	if (!s) return null;
	const low = cellOf(s, level);
	if (x === low.x && z === low.z - 1) return 'doorway';
	if (x >= low.x && x < low.x + SIDE && z < low.z - 1 && z >= low.z - 1 - SIDE) return z === low.z - 2 && x > low.x ? 'window' : 'station';
	return x >= low.x && x < low.x + 2 && z >= low.z && z < low.z + 2 ? 'shaft' : null;
}
/** Whether a place is in the cage, and clear of its doors. */
export function aboard(s: Shaft, level: number, at: Spot): boolean {
	const m = middle(s, level);
	return Math.abs(at.x - m.x) < HALF && at.z - m.z < HALF && at.z - m.z > -HALF + 0.35;
}

const idOf = (s: Shaft, level: number, what: string) => `${level * APART + s.own},${s.bz},${what}`;
/** The doors of a landing, the lever that calls the cage to it, and the one in the cage for another stop. */
export const doorsOf = (s: Shaft, level: number) => idOf(s, level, 'lift doors');
export const callOf = (s: Shaft, level: number) => idOf(s, level, 'lift call');
export const leverOf = (s: Shaft, level: number, to: number) => idOf(s, level, `lift to ${to}`);

/** Digs the shaft out of its block in a level, and puts in its doors, its levers and its lamp. */
export function sink(s: Shaft, level: number, made: Block): void {
	const { x, z } = cellOf(s, level);
	const m = middle(s, level);
	for (const [dx, dz] of [[0, -1], [0, 0], [1, 0], [0, 1], [1, 1]]) made.open[(z + dz - s.bz * BLOCK) * BLOCK + x + dx - (level * APART + s.own) * BLOCK] = 1;
	staff(stationOf(s, level), level * APART + s.own, s.bz, made);
	const others = FLOORS.map((_, to) => to).filter((to) => to !== level);
	const fixtures: Fixture[] = [
		{ id: doorsOf(s, level), kind: 'gate', x: m.x + DOOR, z: m.z - HALF - 0.1, faces: 0, w: OPENS, h: LINTEL, solid: true },
		{ id: callOf(s, level), kind: 'lever', x: x * CELL, z: (z - 0.45) * CELL, faces: 1, says: () => words('prompts.call_cage') },
		...others.map((to, n): Fixture => ({ id: leverOf(s, level, to), kind: 'lever', x: m.x - 1.85 + n * APIECE, z: m.z + CAGE - 0.04, faces: 0, says: () => words('prompts.ride_to', { floor: words(FLOORS[to].name) }) })),
	];
	made.fixtures = [...(made.fixtures ?? []), ...fixtures];
	made.torches.push({ id: 'lift lamp', x: m.x + CELL / 2, z: m.z + HALF - 0.15, y: 1.9 });
}

/** How far the shaft goes on before it looks the same again, which is as far as the cage goes before it is moved to the other level. */
export const RUN = CELL * 4;
/** How fast the cage goes at most, in metres a second, and how quickly it gets there. */
const FAST = 2.4;
const GATHERS = 1.6;
/** How long its doors take, and how long it is in coming when it is called, in seconds. */
const SHUTS = 1.3;
const CALLED = 3;
/** For how long at most it stays shut before it sets out, in seconds. */
const WAITS = 5;

/** A cage that stays where it is while the shaft goes past it. */
export class Ride {
	step: 'away' | 'called' | 'opens' | 'still' | 'shuts' | 'leaves' | 'comes' = 'away';
	/** How far its doors are open, 0 to 1. */
	open = 0;
	/** How far toward this floor it has come since it was called, 0 to 1. */
	get comes(): number {
		return this.step === 'called' ? Math.min(1, this.t / CALLED) : +(this.step !== 'away');
	}

	/** How far below where it set out from, or above where it will stop, the cage is, in metres. */
	sunk = 0;
	to = 0;
	private way = 1;
	private speed = 0;
	private t = 0;

	get goes(): boolean {
		return this.step === 'leaves' || this.step === 'comes';
	}

	call(): void {
		if (this.step === 'away') [this.step, this.t] = ['called', 0];
	}

	go(from: number, to: number): void {
		if (this.step !== 'still' || from === to) return;
		[this.step, this.to, this.way, this.speed] = ['shuts', to, Math.sign(to - from), 0];
	}

	/** Sets out whatever its doors are at. */
	sent(from: number, to: number): void {
		if (this.goes || this.step === 'shuts' || from === to) return;
		this.step = 'still';
		this.go(from, to);
	}

	/** Its doors open, without its having been called from here. */
	opens(): void {
		if (this.step === 'away' || this.step === 'called' || this.step === 'shuts') this.step = 'opens';
	}

	/** Its doors go to, and it is gone. */
	parts(dt: number): void {
		this.open = Math.max(0, this.open - dt / SHUTS);
		// Whatever stops it from going to has it open again.
		this.step = 'opens';
		if (!this.open) this.leave();
	}

	/** Its doors are shut again, and it is wherever it is wanted next. */
	leave(): void {
		[this.step, this.open, this.sunk] = ['away', 0, 0];
	}

	/** Moves it on. `clear` says whether nobody stands between its doors, `ready` whether the other level is built, and `waits` whether it stays though its doors are shut. Returns what has just come to pass. */
	update(dt: number, clear: () => boolean, ready: () => boolean, waits = () => false): 'shut' | 'over' | 'there' | null {
		this.t += dt;
		if (this.step === 'called' && this.t > CALLED) this.step = 'opens';
		else if (this.step === 'opens') {
			this.open = Math.min(1, this.open + dt / SHUTS);
			if (this.open === 1) this.step = 'still';
		} else if (this.step === 'shuts') {
			if (!clear()) {
				this.open = Math.min(1, this.open + dt / SHUTS);
				return null;
			}
			this.open = Math.max(0, this.open - dt / SHUTS);
			if (this.open) this.t = 0;
			if (this.open || (waits() && this.t < WAITS)) return null;
			this.step = 'leaves';
			return 'shut';
		} else if (this.step === 'leaves') {
			this.speed = Math.min(FAST, this.speed + GATHERS * dt);
			const was = Math.abs(this.sunk);
			const now = was + this.speed * dt;
			this.sunk = now * this.way;
			if (now < RUN) return null;
			// Only as it passes where the two look alike, and on past the same again until then.
			const over = Math.floor(now / RUN) > Math.floor(was / RUN);
			if (over && ready()) {
				this.sunk = ((now % RUN) - RUN) * this.way;
				this.step = 'comes';
				return 'over';
			}
			if (now >= RUN * 2) this.sunk -= RUN * this.way;
		} else if (this.step === 'comes') {
			const left = Math.abs(this.sunk);
			this.speed = Math.min(this.speed, Math.sqrt(2 * GATHERS * left) + 0.05);
			const now = Math.max(0, left - this.speed * dt);
			this.sunk = -now * this.way;
			if (now) return null;
			this.sunk = 0;
			this.step = 'opens';
			return 'there';
		}
		return null;
	}
}

const v = (x: number, y: number, z: number) => new Vector3(x, y, z);
/** How many metres a tile of brick covers. */
const TILE = CELL * 2;

/** The walls of the shaft about its middle, as far up and down as is ever seen, with the opening of a landing in them. */
export function walls(): BufferGeometry {
	const b = new Builder();
	const tall = RUN * 2 + 4.8;
	const up = v(0, TILE, 0);
	for (const [dx, dz] of [[0, -1], [1, 0], [0, 1], [-1, 0]]) {
		const [d, u] = [v(dx, 0, dz), v(-dz, 0, dx)];
		const at = (along: number, y: number) => d.clone().multiplyScalar(HALF).addScaledVector(u, along).setY(y);
		const face = (from: number, to: number, low: number, high: number) => {
			// No more than a tile at a time, each in step with the rest.
			const base = Math.floor(low / TILE + 1e-6) * TILE;
			b.face([at(from, low), at(to, low), at(to, high), at(from, high)], d.clone().negate(), at(-HALF, base), u.clone().multiplyScalar(TILE), up, Tile.brick);
		};
		const step = CELL / 2;
		for (let y = -tall; y < tall - 1e-6; y += step)
			for (let k = 0; k < 4; k++) {
				const [from, to] = [k * step - HALF, (k + 1) * step - HALF];
				const middle = (from + to) / 2;
				// To the north, along is the same way as x.
				const door = dz < 0 && Math.abs(middle - DOOR) < CELL / 2 && y > -1e-6 && y < LINTEL;
				if (!door) face(from, to, y, y + step);
			}
	}
	const north = -HALF;
	const wide = (CELL - OPENS) / 2;
	for (const side of [-1, 1]) b.box(DOOR + side * (OPENS / 2 + wide / 2), 0, north - 0.02, wide, CELL * 1.5, 0.04, Tile.timber);
	b.box(DOOR, LINTEL, north - 0.02, OPENS, CELL * 1.5 - LINTEL, 0.04, Tile.timber);
	// The rails it runs on, and a beam across at every course.
	for (const side of [-1, 1]) b.box(side * (HALF - 0.03), -tall, 0, 0.06, tall * 2, 0.14, Tile.steel, 2.4);
	for (let y = -tall + CELL; y < tall; y += CELL) b.box(0, y - 0.1, HALF - 0.02, HALF * 2, 0.16, 0.04, Tile.timber);
	return b.build();
}

/** One of the two leaves of a landing's doors, its inner edge at the origin and on toward +x. */
export function leaf(): BufferGeometry {
	const wide = OPENS / 2;
	const b = new Builder().box(wide / 2, 0, 0, wide, LINTEL, 0.06, Tile.timber);
	for (const y of [0.3, 1.25, 2.15]) b.box(wide / 2, y, 0, wide, 0.09, 0.085, Tile.steel);
	return b.box(0.035, 0, 0, 0.07, LINTEL, 0.08, Tile.steel).build();
}
export const LEAF = { z: -HALF - 0.1, x: DOOR, goes: OPENS / 2 };

/** What frames a landing's doors, seen from the landing. */
export function frame(b: Builder, s: Shaft, level: number): void {
	const m = middle(s, level);
	const z = m.z - HALF - 0.3;
	const wide = (CELL - OPENS) / 2;
	for (const side of [-1, 1]) b.box(m.x + DOOR + side * (OPENS / 2 + wide / 2), 0, z, wide, LINTEL, 0.26, Tile.brick);
	b.box(m.x + DOOR, LINTEL, z, CELL, HIGH - LINTEL, 0.26, Tile.brick).box(m.x + DOOR, LINTEL - 0.05, z, OPENS + 0.1, 0.12, 0.32, Tile.timber);
}

/** The cage: a floor, a roof with the chain it hangs by, and bars on every side but where its doors are. */
export function cage(): BufferGeometry {
	const b = new Builder();
	const boards = 9;
	for (let i = 0; i < boards; i++) b.box(((i + 0.5) / boards - 0.5) * CAGE * 2, -0.07, -0.05, (CAGE * 2) / boards - 0.012, 0.07, CAGE * 2 + 0.1, Tile.timber, 2);
	b.box(0, ROOM, 0, CAGE * 2, 0.06, CAGE * 2, Tile.timber, 2).box(0, ROOM - 0.12, 0, 0.14, 0.12, CAGE * 2, Tile.steel, 2).box(0, ROOM - 0.12, 0, CAGE * 2, 0.12, 0.14, Tile.steel, 2);
	for (const x of [-1, 1]) for (const z of [-1, 1]) b.box(x * (CAGE - 0.04), 0, z * (CAGE - 0.04), 0.08, ROOM, 0.08, Tile.steel, 2);
	b.box(0.02, 0, -CAGE + 0.04, 0.08, ROOM, 0.08, Tile.steel, 2);
	const side = (turn: number, from: number, to: number) => {
		const own = new Builder();
		const [wide, mid] = [to - from, (from + to) / 2];
		for (const y of [0.02, 1.02, ROOM - 0.1]) own.box(mid, y, CAGE - 0.03, wide, 0.06, 0.045, Tile.steel, 2);
		const many = Math.round(wide / 0.24);
		for (let i = 1; i < many; i++) own.box(from + (wide * i) / many, 0, CAGE - 0.03, 0.026, ROOM, 0.026, Tile.steel, 2);
		b.paste(own, v(0, 0, 0), turn);
	};
	side(Math.PI / 2, -CAGE, CAGE);
	side(-Math.PI / 2, -CAGE, CAGE);
	side(0, -CAGE, CAGE);
	side(Math.PI, -CAGE, 0);
	// What its levers and its lamp are on.
	b.box(-1.25, 0.72, CAGE - 0.02, 1.9, 0.75, 0.03, Tile.timber, 2).box(CELL / 2, 1.35, CAGE + 0.03, 0.36, 0.8, 0.03, Tile.timber, 2);
	return links(b, v(0, ROOM + 2.4, 0), 2.34).build();
}
