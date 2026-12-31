import { BLOCK, CELL, type Spot } from './dungeon';
import { blocks } from './fixture';
import { within } from './furnish';
import { middle } from './lift';
import type { Sign } from './signs';
import { levelOf } from './stairs';
import type { Warren } from './warren';

/** What a cell of the dungeon is on the map. `beyond` is open and next to what has been seen. */
export const Cell = { unseen: 0, floor: 1, door: 2, stairs: 3, water: 4, hall: 5, beyond: 6 } as const;
/** How many cells off the player takes in, by the way there. */
const SEES = 7;
/** How many cells of it the map holds each way, about the player. */
export const HELD = BLOCK * 8;

export interface Seen extends Spot {
	sign: Sign;
}
export interface WalkedKept {
	/** A digit for each cell of a block, by the block. */
	blocks: Record<string, string>;
	signs: [id: string, sign: Sign, x: number, z: number][];
}

/** As much of the dungeon as the player has seen. */
export class Walked {
	private readonly blocks = new Map<string, Uint8Array>();
	readonly signs = new Map<string, Seen>();

	constructor(kept?: WalkedKept) {
		for (const [key, cells] of Object.entries(kept?.blocks ?? {})) this.blocks.set(key, Uint8Array.from(cells, Number));
		for (const [id, sign, x, z] of kept?.signs ?? []) this.signs.set(id, { sign, x, z });
	}

	get kept(): WalkedKept {
		return {
			blocks: Object.fromEntries([...this.blocks].map(([key, cells]) => [key, cells.join('')])),
			signs: [...this.signs].map(([id, { sign, x, z }]) => [id, sign, x, z]),
		};
	}

	at(x: number, z: number): number {
		const [bx, bz] = [Math.floor(x / BLOCK), Math.floor(z / BLOCK)];
		return this.blocks.get(`${bx},${bz}`)?.[(z - bz * BLOCK) * BLOCK + x - bx * BLOCK] ?? Cell.unseen;
	}

	private mark(x: number, z: number, as: number): void {
		const [bx, bz] = [Math.floor(x / BLOCK), Math.floor(z / BLOCK)];
		const key = `${bx},${bz}`;
		let cells = this.blocks.get(key);
		if (!cells) this.blocks.set(key, (cells = new Uint8Array(BLOCK * BLOCK)));
		cells[(z - bz * BLOCK) * BLOCK + x - bx * BLOCK] = as;
	}

	/** Takes in what is about someone, as far as walls and shut doors let them. */
	see(warren: Warren, feet: Spot): void {
		const range = (SEES + 1) * CELL;
		const cell = (p: Spot) => `${Math.floor(p.x / CELL)},${Math.floor(p.z / CELL)}`;
		const props = warren.props(feet, range);
		const doors = new Map(props.filter((p) => p.kind === 'door').map((p) => [cell(p), !warren.swung(p)]));
		for (const f of warren.fixtures(feet, range)) if (f.kind === 'gate') doors.set(cell(f), blocks(f, warren.moved(f)));
		// A cracked wall is not to be told from a whole one.
		const walls = new Set(props.filter((p) => p.kind === 'wall').map(cell));
		const open = (x: number, z: number) => warren.open(x, z) && !walls.has(`${x},${z}`);
		const halls = warren.halls(feet, range);
		const middled = (x: number, z: number): Spot => ({ x: (x + 0.5) * CELL, z: (z + 0.5) * CELL });
		const from = [Math.floor(feet.x / CELL), Math.floor(feet.z / CELL)] as const;
		if (!open(...from)) return;
		const reached = new Map([[`${from}`, 0]]);
		const queue: (readonly [number, number])[] = [from];
		for (const [x, z] of queue) {
			const here = `${x},${z}`;
			const [n, on] = [reached.get(here)!, middled(x, z)];
			const stair = warren.stair(x, z);
			const hall = halls.find((h) => within(h, on));
			this.mark(x, z, doors.has(here) ? Cell.door : stair ? Cell.stairs : hall ? Cell.hall : warren.wade(on) > 0 ? Cell.water : Cell.floor);
			if (stair) {
				const out = stair.from < 0;
				this.signs.set(`stairs ${stair.x},${stair.z}`, { sign: out ? 'out' : stair.down ? 'down' : 'up', x: (stair.x + (out ? 2.5 : 1.5)) * CELL, z: (stair.z + 2) * CELL });
			}
			if (hall) this.signs.set(`hall ${hall.id}`, { sign: 'hall', x: (hall.lo.x + hall.hi.x) / 2, z: (hall.lo.z + hall.hi.z) / 2 });
			const level = levelOf(Math.floor(x / BLOCK));
			if (warren.shaft && warren.lift(x, z)) this.signs.set(`lift ${level}`, { sign: 'lift', ...(({ x, z }) => ({ x, z }))(middle(warren.shaft, level)) });
			const stops = n >= SEES || (n > 0 && doors.get(here));
			for (const [dx, dz] of [[0, -1], [1, 0], [0, 1], [-1, 0]]) {
				const to = [x + dx, z + dz] as const;
				if (reached.has(`${to}`) || !open(...to)) continue;
				if (stops) {
					if (this.at(...to) === Cell.unseen) this.mark(...to, Cell.beyond);
					continue;
				}
				reached.set(`${to}`, n + 1);
				queue.push(to);
			}
		}
		for (const p of props) if (p.kind === 'altar' && reached.has(cell(p))) this.signs.set(`altar ${p.id}`, { sign: 'altar', x: p.x, z: p.z });
	}

	/** The cells about a place as the map's shader reads them, and the corner they begin at, in cells. */
	sheet({ x, z }: Spot, into: Float32Array): { x: number; z: number } {
		const from = { x: Math.floor(x / CELL) - HELD / 2, z: Math.floor(z / CELL) - HELD / 2 };
		for (let j = 0, i = 0; j < HELD; j++) for (let k = 0; k < HELD; k++, i += 4) into[i] = this.at(from.x + k, from.z + j);
		return from;
	}
}
