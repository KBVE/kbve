import { known, signed, type Contract } from './contract';
import { CELL, SPAN, dice, type Spot } from './dungeon';
import { FLOORS } from './floors';
import { keeps } from './haunts';
import { STRANGERS, lookOf, stranger, type Look } from './looks';
import { mix } from './modules';
import type { Ref } from './pack';
import { type Action, action } from './skill';
import { APART, MOUTHED, levelOf } from './stairs';
import type { Warren } from './warren';
import { words, type Word } from './words';

export type Want = 'dead' | 'alive' | 'either';
/** How far a hunt has got: followed, seen, struck down, proven by the ring, given up, bound, or lost to someone else. */
export type State = 'tracked' | 'seen' | 'dead' | 'proven' | 'yields' | 'bound' | 'lost';

/** One named on the board: who lives there in the dungeon, by their id, and where their post is. */
export interface Bounty {
	id: string;
	seed: number;
	day: number;
	slot: number;
	at: Spot;
	name: string;
	want: Want;
	/** The level of the profession it is meant for. */
	asks: number;
	coin: number;
}
export interface Hunt extends Bounty {
	state: State;
}
export interface HuntsKept {
	taken: Hunt[];
	/** Those paid for, by dungeon, day and place on the board, and hunting contracts by their row and day. */
	done: string[];
	/** The hunting contract that is carried. */
	job?: Contract;
}

export const TOKEN = 'outlaws-ring' satisfies Ref;
export const TRACK: Action = action('shadowcraft', 'track-bounty');
const DEAD: Action = action('shadowcraft', 'bring-in-dead');
export const ALIVE: Action = action('shadowcraft', 'bring-in-alive');
export const brings = (state: State): Action => (state === 'bound' ? ALIVE : DEAD);

/** What hangs on the board, by its place there: on which floors, for which levels, and wanted how. The last two are the harder ones. */
export const SLOTS: readonly { floors: readonly number[]; asks: readonly number[]; wants: readonly Want[] }[] = [
	{ floors: [0], asks: [0, 2, 4], wants: ['dead', 'either'] },
	{ floors: [0, 1], asks: [5, 8, 12], wants: ['dead', 'either', 'alive'] },
	{ floors: [1, 2], asks: [20, 26, 32], wants: ['either', 'alive', 'dead'] },
	{ floors: [2, 3], asks: [38, 46, 55], wants: ['alive', 'either', 'dead'] },
];
const NAMES = ['Hob Sexton', 'Merrin Ash', 'Tam Adder', 'Wat Nettle', 'Jory Flint', 'Sib Crake', 'Pell Rooker', 'Kit Bramble', 'Odd Mabley', 'Gil Magpie', 'Wren Harrow', 'Dun Quill', 'Ansel Thorne', 'Robin Sallow', 'Lark Tully', 'Corin Vetch'];
/** What the least of them pays, for each level it asks, and for one brought in alive beside dead. */
const PAYS = { least: 20, level: 2.5, alive: 1.6 };
const coinOf = (level: number): number => Math.round(PAYS.least + PAYS.level * level);
/** How far from where one comes down they may be, in blocks, and how many are asked before there is nobody. */
const ABOUT = 3;
const TRIES = 24;

/** Whom a place on the board names on a day: a bandit of the dungeon as it is laid out. One step looks at one block. */
export function* posts(warren: Pick<Warren, 'block' | 'seed'>, day: number, slot: number, but: (id: string) => boolean = () => false): Generator<void, Bounty | null> {
	const { floors, asks, wants } = SLOTS[slot];
	const roll = dice(mix(warren.seed, day, slot, 71));
	const floor = floors[roll(floors.length)];
	const [bx0, bz0] = floor ? [0, 0] : MOUTHED[roll(MOUTHED.length)];
	for (let n = 0; n < TRIES; n++) {
		const [dx, dz] = [roll(ABOUT * 2 + 1) - ABOUT, roll(ABOUT * 2 + 1) - ABOUT];
		if (!dx && !dz) continue;
		const [bx, bz] = [floor * APART + bx0 + dx, bz0 + dz];
		const { foes } = warren.block(bx, bz);
		if (foes.length && keeps(foes[0]) === 'bandit') {
			const i = roll(foes.length);
			const id = `${bx},${bz},${i}`;
			if (!but(id)) {
				const level = asks[roll(asks.length)];
				return { id, seed: warren.seed, day, slot, at: { ...foes[i] }, name: NAMES[(day * SLOTS.length + slot * 5 + roll(3)) % NAMES.length], want: wants[roll(wants.length)], asks: level, coin: coinOf(level) };
			}
		}
		yield;
	}
	return null;
}

/** One place on the board on one day, which hangs empty once it is paid for. */
export const named = (b: Pick<Bounty, 'seed' | 'day' | 'slot'>): string => `${b.seed}:${b.day}:${b.slot}`;
/** What one brings, as they are brought in. */
export const pay = ({ coin }: Pick<Bounty, 'coin'>, state: State): number => (state === 'bound' ? Math.round(coin * PAYS.alive) : coin);
/** The most each place on the board pays, by its place. */
export const pays = (): { coin: number; xp: number }[] =>
	SLOTS.map(({ asks, wants }) => ({ coin: Math.max(...asks.flatMap((level) => wants.map((want) => pay({ coin: coinOf(level) }, want === 'dead' ? 'proven' : 'bound')))), xp: Math.max(...wants.map((want) => (want === 'alive' ? ALIVE : want === 'dead' ? DEAD : ALIVE.xp_reward > DEAD.xp_reward ? ALIVE : DEAD).xp_reward)) }));
/** The least level of whoever may take one on. */
export const least = ({ asks, want }: Bounty): number => Math.max(asks, want === 'alive' ? ALIVE.required_level : 0);
/** How many can be followed at once, by the unlocks of the profession. */
export const many = (level: number, unlocks: readonly { level: number; reward_ref?: string }[]): number => 1 + unlocks.filter((u) => u.reward_ref === 'tracked-bounty' && level >= u.level).length;
export const fulfilled = ({ state }: Hunt): boolean => state === 'proven' || state === 'bound';

/** How badly hurt one gives up, 0 to 1, to someone who can take them alive. */
const YIELDS = 0.6;
export const yields = (b: Bounty, hurt: number, level: number): boolean => b.want !== 'dead' && level >= ALIVE.required_level && hurt >= YIELDS;

/** How wide the mark on the compass is to either side for whoever knows nothing, in radians, and at how many levels it is half that. */
const VAGUE = 0.7;
const HALVES = 14;
export const vague = (level: number): number => VAGUE / (1 + level / HALVES);
/** Where the middle of that mark lies off the true way: within it, and the same for one bounty. */
export const astray = (b: Bounty, level: number): number => vague(level) * 0.7 * Math.sin(b.at.x * 1.7 + b.at.z * 2.3);

const HAIR = { chestnut: 'bounty.hair.chestnut', black: 'bounty.hair.black', brown: 'bounty.hair.brown', fair: 'bounty.hair.fair', red: 'bounty.hair.red', grey: 'bounty.hair.grey' } as const satisfies Record<Look['hair'], Word>;
const CUT = { bun: 'bounty.cut.tied', updo: 'bounty.cut.tied', braids: 'bounty.cut.braids', tail: 'bounty.cut.tail', bob: 'bounty.cut.short', long: 'bounty.cut.long', shaggy: 'bounty.cut.shaggy', swept: 'bounty.cut.swept', cropped: 'bounty.cut.short' } as const satisfies Record<Look['cut'], Word>;
export const WANT = { dead: 'bounty.want.dead', alive: 'bounty.want.alive', either: 'bounty.want.either' } as const satisfies Record<Want, Word>;
/** What the bill says of them: how they look, and on which floor they were seen. */
export const bill = (b: Bounty): string => {
	const look = stranger(lookOf(b.id, STRANGERS));
	return words('bounty.bill', { name: b.name, hair: words(HAIR[look.hair]), cut: words(CUT[look.cut]), floor: words(FLOORS[levelOf(Math.floor(b.at.x / SPAN))].name) });
};

type Cell = readonly [x: number, z: number];
export const cellAt = ({ x, z }: Spot): Cell => [Math.floor(x / CELL), Math.floor(z / CELL)];
/** How many cells past the two ends of a trail it may wind. */
const WINDS = 9;
const FOUR: readonly Cell[] = [[1, 0], [-1, 0], [0, 1], [0, -1]];

/** The shortest way over the floor from one cell to another, both with it, or null. `leads` says whether one can walk between two cells side by side, either way. */
export function trail(open: (x: number, z: number) => boolean, from: Cell, to: Cell, leads: (x: number, z: number, dx: number, dz: number) => boolean = () => true): Cell[] | null {
	const [x0, z0] = [Math.min(from[0], to[0]) - WINDS, Math.min(from[1], to[1]) - WINDS];
	const wide = Math.abs(from[0] - to[0]) + WINDS * 2 + 1;
	const deep = Math.abs(from[1] - to[1]) + WINDS * 2 + 1;
	const at = ([x, z]: Cell) => (z - z0) * wide + x - x0;
	const back = new Int32Array(wide * deep).fill(-1);
	const queue = [at(to)];
	back[queue[0]] = queue[0];
	for (let k = 0; k < queue.length && back[at(from)] < 0; k++) {
		const [x, z] = [queue[k] % wide, Math.floor(queue[k] / wide)];
		for (const [dx, dz] of FOUR) {
			const [nx, nz] = [x + dx, z + dz];
			if (nx < 0 || nz < 0 || nx >= wide || nz >= deep || back[nz * wide + nx] >= 0 || !open(nx + x0, nz + z0) || !leads(x + x0, z + z0, dx, dz)) continue;
			back[nz * wide + nx] = queue[k];
			queue.push(nz * wide + nx);
		}
	}
	if (back[at(from)] < 0) return null;
	const out: Cell[] = [];
	for (let i = at(from); ; i = back[i]) {
		out.push([(i % wide) + x0, Math.floor(i / wide) + z0]);
		if (i === back[i]) return out;
	}
}

/** The bounties a player has taken on, and those they were paid for. */
export class Hunts {
	readonly taken: Hunt[];
	readonly done: Set<string>;
	job: Contract | null;

	constructor(kept?: HuntsKept) {
		this.taken = kept?.taken.map((h) => ({ ...h })) ?? [];
		this.done = new Set(kept?.done);
		this.job = kept?.job && known(kept.job.ref) ? { ...kept.job } : null;
	}

	kept(): HuntsKept {
		// One who has given up is not left standing there by a save.
		return { taken: this.taken.map((h) => ({ ...h, state: h.state === 'yields' ? 'bound' : h.state })), done: [...this.done], ...(this.job && { job: { ...this.job } }) };
	}

	of(seed: number, id: string): Hunt | undefined {
		return this.taken.find((h) => h.seed === seed && h.id === id);
	}

	take(b: Bounty): Hunt {
		const hunt: Hunt = { ...b, state: 'tracked' };
		this.taken.push(hunt);
		return hunt;
	}

	/** Has the contract that is carried be paid for, which is once a day. */
	settle(): void {
		if (this.job) this.done.add(signed(this.job.ref, this.job.day));
		this.job = null;
	}

	drop(h: Hunt, done: boolean): void {
		this.taken.splice(this.taken.indexOf(h), 1);
		if (done) this.done.add(named(h));
	}
}
