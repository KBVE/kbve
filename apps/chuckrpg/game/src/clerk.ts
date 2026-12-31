import { type BufferGeometry, Quaternion, Vector3 } from 'three';
import { pad } from './cloth';
import type { Talk } from './keeper';
import { lathe } from './lathe';
import { PARTS, cost } from './machinery';
import { nameFor } from './pack';
import { Builder, Tile } from './room';
import { words } from './words';

/** Whom the zone knows them by as the keeper of a shop. */
export const CLERK = 'clerk';
/** What may be called from a floor once it is paid there, in coins. */
export const FARE = 5;
/** What is kept of having paid on a floor, and of its doors having been opened from that side. */
export const paidOn = (level: number) => `fare ${level}`;
export const knownOn = (level: number) => `lift ${level}`;
/** Whether the cage may be called to a floor. Whoever has had it there already owes nothing. */
export const settled = (worked: ReadonlySet<string>, level: number): boolean => worked.has(paidOn(level)) || worked.has(knownOn(level));

const say = (line: string, ...choices: Talk['choices']): Talk => ({ name: words('names.clerk'), line, choices: [...choices, ['E', words('talk.leave')]] });

/** What the clerk sells and pays besides, by the key it goes by. */
export const SELLS: Readonly<Record<number, (typeof PARTS)[number]>> = Object.fromEntries(PARTS.map((ref, i) => [i + 2, ref]));
export const WAGES = PARTS.length + 2;
const besides = (owed: number): Talk['choices'] => [
	...Object.entries(SELLS).map(([k, ref]): [string, string] => [k, words('talk.clerk.sells', { item: nameFor(ref), count: cost(ref) })]),
	...(owed ? [[String(WAGES), words('talk.clerk.wages', { count: owed })] as [string, string]] : []),
];

/** What the clerk says to someone with `purse` coins, who is `owed` some for work on the lifts; `line` is what they say instead of asking for the fare. */
export function ask(paid: boolean, purse: number, owed = 0, line?: string): Talk {
	if (paid) return say(line ?? words('talk.clerk.known'), ...besides(owed));
	if (purse < FARE) return say(line ?? words('talk.clerk.poor', { count: FARE, purse }), ...besides(owed));
	return say(line ?? words('talk.clerk.offer', { count: FARE }), ['1', words('talk.clerk.pay', { count: FARE })], ...besides(owed));
}

/** A cap with a peak toward +z and a badge, its band's foot at the origin. */
export function cap(): BufferGeometry {
	// The crown is as wide as the band, or from below it would look like a cup.
	const b = lathe(new Builder(), { outline: [[0.116, -0.02], [0.122, 0.05], [0.126, 0.055], [0.12, 0.095], [0.09, 0.118], [0, 0.124]], round: 10, tile: Tile.cloth });
	lathe(b, { outline: [[0.124, -0.02], [0.129, 0.022]], round: 10, tile: Tile.timber });
	pad(b, [0, -0.02, 0.135], [0.17, 0.014, 0.085], 'hemp', 0.004);
	return b.box(0, 0.026, 0.12, 0.034, 0.04, 0.012, Tile.steel, 1e3).build();
}

/** A coat's shoulders and collar, its collar's top at the origin. */
export function coat(): BufferGeometry {
	const b = lathe(new Builder(), { outline: [[0.22, -0.62], [0.245, -0.3], [0.235, -0.15], [0.11, -0.07], [0.078, -0.07], [0.086, 0], [0.074, 0], [0.066, -0.08]], round: 10, tile: Tile.cloth });
	for (let i = 0; i < 4; i++) b.box(0, -0.56 + i * 0.1, 0.236, 0.018, 0.018, 0.012, Tile.steel, 1e3);
	return b.build();
}

const UP = new Vector3(0, 1, 0);
/** How far round the head goes after someone, in radians. */
const TURNS = 0.9;
/** The way from a place to another as a turn of the head for someone who faces -z. */
export const toward = (from: { x: number; z: number }, to: { x: number; z: number }): number => Math.max(-TURNS, Math.min(TURNS, Math.atan2(from.x - to.x, from.z - to.z)));
export const about = (angle: number, to = new Quaternion()): Quaternion => to.setFromAxisAngle(UP, angle);
