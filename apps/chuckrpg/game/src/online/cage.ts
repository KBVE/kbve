import { SPAN } from '../dungeon';
import { aboard, type Ride, type Shaft } from '../lift';
import { APART } from '../stairs';
import { ZoneMarkKind } from '../rows';
import type { Zone } from './zone';

/** What the cage of the lift does, in the order `sim/src/cage.rs` tells of it by. */
export const STEPS = ['shut', 'comes', 'open', 'shuts', 'held', 'goes'] as const;
export interface Told {
	step: (typeof STEPS)[number];
	/** Where it is, or was before it set out, and where it is to go. */
	floor: number;
	to: number;
}

/** What the zone calls it */
export const CAGE = 'cage';

export const read = (value: number): Told => ({ step: STEPS[(value - 1) & 7], floor: ((value - 1) >> 3) & 7, to: ((value - 1) >> 6) & 7 });

/** Has a page's own cage do as the one all share. `level` is the player's, and `inside` whether they are in it there. Returns false where it is not to be drawn on: its doors go to, and it is elsewhere. */
export function heed(ride: Ride, { step, floor, to }: Told, level: number, inside: boolean): boolean {
	// On the way it is each page's own, and so are its doors where it stops.
	if (ride.goes) return true;
	const here = floor === level;
	if (here && (step === 'shuts' || step === 'held')) ride.sent(level, to);
	else if (here && step === 'goes') {
		if (inside) ride.sent(level, to);
		else return ride.step === 'shuts';
	} else if (here && step === 'open') ride.opens();
	else if (to === level && step === 'comes') ride.call();
	// Whoever came with it is there before the zone says so.
	else if (to === level && step === 'goes') return true;
	// Nobody is ever shut in.
	else if (inside) ride.opens();
	else return false;
	return true;
}

/** One who rides along as they are seen from `level`: each page is moved to the other floor at a moment of its own. */
export function beside<S extends { x: number; z: number }>(seen: S, shaft: Shaft, level: number, stops: readonly number[]): S {
	const other = stops.find((stop) => stop !== level && aboard(shaft, stop, seen));
	return other === undefined ? seen : { ...seen, x: seen.x + (level - other) * APART * SPAN };
}

/** The cage of the lift, which the zone has go for all who are in the dungeon. */
export class Cage {
	/** What it does, or null until that is told. */
	now: Told | null = null;

	constructor(
		private readonly zone: Pick<Zone, 'mark'>,
		private readonly send: (frame: Uint8Array) => void,
	) {}

	hear(value: number): void {
		this.now = read(value);
	}

	/** Pulls one of its levers. */
	pull(id: string): void {
		this.send(this.zone.mark(id, ZoneMarkKind.worked, 1, new Float32Array()));
	}
}
