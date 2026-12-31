import { BoxGeometry, CylinderGeometry, TorusGeometry, type BufferGeometry } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { CELL, SPAN, dice } from './dungeon';
import { ease } from './craft';
import { box, part, tube, type Ink } from './gear';
import { haul } from './loot';
import type { Ref, Some } from './pack';
import type { Prop } from './props';
import { action, type Action } from './skill';
import { levelOf } from './stairs';
import type { Tool } from './systems/handwork';

export const LOCKS = ['simple', 'sturdy', 'masterwork'] as const;
export type Lock = (typeof LOCKS)[number];
/** The picks, each with the best lock it turns, how much further from a pin it still feels it, and how often it is strained before it snaps. */
export const PICKS = [
	{ ref: 'crude-lockpick', turns: 0, feels: 0, bears: 3 },
	{ ref: 'iron-lockpick', turns: 1, feels: 0.012, bears: 5 },
	{ ref: 'steel-lockpick', turns: 2, feels: 0.024, bears: 9 },
] as const satisfies readonly { ref: Ref; turns: number; feels: number; bears: number }[];
export type Pick = (typeof PICKS)[number];
/** What opens a lock no better than sturdy at once, and stays in it. */
export const KEY = 'unknown-key' satisfies Ref;

export const work = (lock: Lock): Action => action('thievery', `pick-lock-${lock}`);
/** The picks that turn a lock, the plainest first. */
export const picks = (lock: Lock): readonly Pick[] => PICKS.filter((p) => p.turns >= LOCKS.indexOf(lock));

function seeded(id: string, salt: number): (n: number) => number {
	let seed = 0x811c9dc5 ^ salt;
	for (const c of id) seed = Math.imul(seed ^ c.charCodeAt(0), 0x01000193);
	return dice(seed);
}

/** On each floor, how many chests in ten have each lock; the rest have none. */
const SHARES: readonly (readonly [number, number, number])[] = [[4, 0, 0], [4, 2, 0], [2, 4, 1], [1, 4, 2]];

/** The lock on a chest: the same each time, and on one that holds more, always one, and a better. */
export function lockOf(p: Prop): Lock | null {
	if (p.kind !== 'chest') return null;
	const shares = SHARES[Math.min(SHARES.length - 1, levelOf(Math.floor(p.x / SPAN)))];
	const locked = shares.reduce((n, s) => n + s, 0);
	let n = seeded(p.id, 0x70c4)(p.rich ? locked : 10);
	const at = shares.findIndex((s) => (n -= s) < 0);
	return at < 0 ? null : LOCKS[Math.min(LOCKS.length - 1, at + (p.rich ? 1 : 0))];
}

/** Coin that only a lock's own keeper would have come to, by the lock. */
const PURSES = [6, 18, 45];
/** What is in a chest whose lock was opened: all it holds, and what was put by with it. */
export function within(p: Prop): Some[] {
	const lock = lockOf(p);
	return [...haul(p), ...(lock ? [{ ref: 'coin' as Ref, count: PURSES[LOCKS.indexOf(lock)] }] : [])];
}
/** What is left of that when it is broken open: the coin. */
export const crushed = (p: Prop): Some[] => haul(p).filter((s) => s.ref === 'coin');

/** Which way a chest faces, from the wall behind it into the middle of its cell. */
export function faces(p: Prop): { x: number; z: number } {
	const [dx, dz] = [p.x, p.z].map((v) => (Math.floor(v / CELL) + 0.5) * CELL - v);
	return Math.abs(dx) > Math.abs(dz) ? { x: Math.sign(dx), z: 0 } : { x: 0, z: Math.sign(dz) || 1 };
}

/** How many pins each lock has. */
const PINS = [3, 4, 5];
/** How near a pin the pick has to be to lift it, and to feel it at all, as shares of a turn. */
const LIFTS = { least: 0.035, eased: 0.03 };
const FELT = 0.2;
/** How long it is held there until the pin is up, in seconds. */
const SETS = 0.4;
/** How quickly the lock is loaded while the button is held, and how quickly it is let go, per second. */
const LOADS = 0.75;
const EASES = 0.6;
/** How far apart two pins that follow each other are at least, as a share of a turn. */
const APART = 0.18;

export type Felt = 'nothing' | 'near' | 'lifts' | 'set' | 'drops' | 'strains' | 'open';

/** A pick in a lock: under a light load each pin is felt for by turning it, and lifted by holding still there. */
export class Picking {
	/** How far the pick is turned, 0 to 1. */
	at = 0.5;
	load = 0;
	flaws = 0;
	set = 0;
	readonly band: { low: number; high: number };
	/** Where each pin is. */
	readonly pins: readonly number[];
	private readonly lifts: number;
	private held = 0;
	private slack = false;

	constructor(lock: Lock, a: Action, level: number, pick: Pick, roll: () => number = Math.random) {
		const eased = ease(a, level);
		this.lifts = LIFTS.least + LIFTS.eased * eased + pick.feels;
		this.band = { low: 0.32 - 0.07 * eased, high: 0.68 + 0.1 * eased };
		const pins: number[] = [];
		for (let last = 0.5; pins.length < PINS[LOCKS.indexOf(lock)]; ) {
			const at = 0.06 + 0.88 * roll();
			if (Math.abs(at - last) >= APART) pins.push((last = at));
			else if (pins.length < 9) last = last > 0.5 ? last - 0.07 : last + 0.07;
		}
		this.pins = pins;
	}

	get open(): boolean {
		return this.set >= this.pins.length;
	}
	get spotless(): boolean {
		return this.open && !this.flaws;
	}
	get done(): number {
		return Math.min(1, (this.set + this.held / SETS) / this.pins.length);
	}
	/** How near the pick is to the pin that binds, 0 to 1, as far as it can be felt: only under load. */
	get near(): number {
		if (this.open || this.load < this.band.low) return 0;
		return Math.max(0, 1 - Math.max(0, Math.abs(this.at - this.pins[this.set]) - this.lifts) / FELT);
	}

	/** `turn` is how far the pick is turned since the last time, as a share of a turn. */
	step(dt: number, turn: number, holds: boolean): Felt {
		if (this.open) return 'open';
		this.at = Math.min(1, Math.max(0, this.at + turn));
		this.load = Math.min(1, Math.max(0, this.load + (holds ? LOADS : -EASES) * dt));
		if (this.load > this.band.high) {
			[this.load, this.held] = [this.band.low * 0.9, 0];
			this.flaws++;
			return 'strains';
		}
		if (this.load > this.band.low) this.slack = true;
		// Let go altogether, the last pin falls again.
		if (this.load <= 0 && this.slack && this.set) {
			[this.slack, this.held] = [false, 0];
			this.set--;
			return 'drops';
		}
		const on = this.load >= this.band.low && Math.abs(this.at - this.pins[this.set]) <= this.lifts;
		this.held = on ? this.held + dt : Math.max(0, this.held - dt * 2);
		if (this.held >= SETS) {
			this.held = 0;
			this.set++;
			return this.open ? 'open' : 'set';
		}
		return on ? 'lifts' : this.near > 0 ? 'near' : 'nothing';
	}
}

/** What each lock is made of. */
const METALS: Record<Lock, [body: Ink, trim: Ink]> = { simple: ['rust', 'iron'], sturdy: ['steel', 'iron'], masterwork: ['gold', 'steel'] };
const whole = (parts: BufferGeometry[]): BufferGeometry => mergeGeometries(parts)!;
/** Where the keyhole is over the middle of a padlock's body, and how far out of it, in metres. */
export const HOLE = { y: -0.012, z: 0.031 };

/** A padlock about the middle of its body, its face to +z, its shackle shut or sprung. */
export function padlock(lock: Lock, sprung: boolean): BufferGeometry {
	const [body, trim] = METALS[lock];
	const [w, h] = [0.1 + 0.012 * LOCKS.indexOf(lock), 0.09];
	const up = sprung ? 0.028 : 0;
	return whole([
		part(new BoxGeometry(w, h, 0.05), body),
		...[-1, 1].map((s) => part(box(w + 0.008, 0.012, 0.056), trim, [0, s * (h / 2 - 0.004), 0])),
		part(new TorusGeometry(0.032, 0.0075, 4, 8, Math.PI), trim, [sprung ? 0.012 : 0, h / 2 + 0.018 + up, 0], [0, sprung ? 0.7 : 0, 0]),
		part(tube(0.0075, 0.0075, 0.03, 5), trim, [-0.032, h / 2 + 0.01 + up / 2, 0]),
		...(sprung ? [] : [part(tube(0.0075, 0.0075, 0.03, 5), trim, [0.032, h / 2 + 0.01, 0])]),
		part(new CylinderGeometry(0.017, 0.017, 0.006, 8), trim, [0, HOLE.y, 0.026], [Math.PI / 2, 0, 0]),
		part(box(0.006, 0.018, 0.004), 'dark', [0, HOLE.y, 0.03]),
	]);
}

/** Each pick as it is held to a lock. */
export const HELD: Record<Pick['ref'], Tool> = {
	'crude-lockpick': { shape: whole([part(tube(0.012, 0.012, 0.09, 6), 'linen'), part(box(0.006, 0.18, 0.006), 'rust', [0, 0.13, 0]), part(box(0.02, 0.006, 0.006), 'rust', [0.008, 0.219, 0])]), tip: 0.222, across: 1.3 },
	'iron-lockpick': { shape: whole([part(box(0.02, 0.09, 0.008), 'steel'), part(box(0.006, 0.18, 0.006), 'iron', [0, 0.13, 0]), part(box(0.015, 0.015, 0.006), 'iron', [0.003, 0.212, 0], [0, 0, Math.PI / 4])]), tip: 0.222, across: 1.3 },
	'steel-lockpick': { shape: whole([part(tube(0.01, 0.012, 0.09, 6), 'cloth'), part(tube(0.013, 0.013, 0.01, 6), 'gold', [0, 0.05, 0]), part(box(0.005, 0.17, 0.005), 'mail', [0, 0.135, 0]), part(box(0.016, 0.005, 0.005), 'mail', [0.006, 0.219, 0])]), tip: 0.222, across: 1.3 },
};
