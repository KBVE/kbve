import { along, type Spot, type Threat, type Trip } from './bird';

/** How the birds of the village and the tarn stand, walk, swim and fly from place to place, and how those that stay up go round. */

export type Clip = 'idle' | 'look' | 'eat' | 'walk' | 'rise' | 'fly' | 'glide' | 'land';
/** How long each clip is, in seconds; the same for all of them, which were made together. */
export const LONG: Record<Clip, number> = { idle: 2.03, look: 3.37, eat: 2.03, walk: 1.03, rise: 0.7, fly: 1.03, glide: 2.03, land: 1.03 };

export interface Kind {
	/** How many there are, and how far from who walks and from who runs they are off, in metres. */
	count: number;
	shy: { slow: number; fast: number };
	/** How fast it walks, swims and flies, and how fast its feet go back in its walk; one with none hops. In metres a second. */
	walks: number;
	swims: number;
	flies: number;
	gait: number;
	/** How far down it is in the water when it swims, and in how deep it still stands, in metres. */
	sinks: number;
	wades: number;
	/** How fast it beats its wings, and how sure it is to fly somewhere else each time it has stood, or to feed. */
	beats: number;
	roams: number;
	feeds: number;
	/** How long it stands, in seconds. */
	stands: readonly [number, number];
}
export const KINDS = {
	sparrow: { count: 6, shy: { slow: 2.8, fast: 6 }, walks: 0.75, swims: 0, flies: 6.5, gait: 0, sinks: 0, wades: 0, beats: 2.6, roams: 0.1, feeds: 0.4, stands: [0.6, 3] },
	duck: { count: 6, shy: { slow: 4, fast: 9 }, walks: 0.24, swims: 0.4, flies: 9, gait: 0.19, sinks: 0.12, wades: 0.12, beats: 2.2, roams: 0.04, feeds: 0.4, stands: [1, 6] },
	seagull: { count: 4, shy: { slow: 5, fast: 10 }, walks: 0.23, swims: 0.35, flies: 7.5, gait: 0.18, sinks: 0.11, wades: 0.11, beats: 1.3, roams: 0.3, feeds: 0.15, stands: [2, 8] },
	stork: { count: 2, shy: { slow: 8, fast: 16 }, walks: 0.42, swims: 0, flies: 7, gait: 0.4, sinks: 0, wades: 0.34, beats: 0.9, roams: 0.05, feeds: 0.35, stands: [3, 12] },
} as const satisfies Record<string, Kind>;
export type Name = keyof typeof KINDS;

export interface Fowl extends Spot {
	of: Kind;
	yaw: number;
	pitch: number;
	bank: number;
	mode: 'stand' | 'walk' | 'fly';
	clip: Clip;
	/** How fast its clip is played, and how long it has been in it as that goes. */
	rate: number;
	t: number;
	waits: number;
	to: { x: number; z: number } | null;
	trip: Trip | null;
	/** How far it has hopped, in hops, and how fast it goes, in metres a second. */
	hops: number;
	speed: number;
}
export interface Land {
	ground(x: number, z: number): number;
	/** How deep the water is, in metres. */
	deep(x: number, z: number): number;
	/** Whether one of its kind can be there. */
	fits(x: number, z: number): boolean;
	/** Somewhere for it to fly, away from whoever scares it, or null if there is nowhere. */
	goal(from: Spot, threat: Threat | null): { x: number; z: number } | null;
	/** Whether a flight there goes into nothing. */
	clears(trip: Trip): boolean;
}

const RUNS = 3;
const HOP = { far: 0.14, high: 0.05 };
const TURNS = 3.5;
/** How long it takes to get off the ground, and to come down, in seconds. */
const RISES = 0.35;
const LANDS = 0.75;
/** Over how long at either end it goes between how high it stood there and what it has to keep over, in seconds. */
const CLEARS = 0.5;
const BANKS = 0.6;
const TIPS = 0.5;

const wrap = (a: number) => Math.atan2(Math.sin(a), Math.cos(a));
const smooth = (t: number) => (t <= 0 ? 0 : t >= 1 ? 1 : t * t * (3 - 2 * t));
const clamp = (v: number, most: number) => Math.max(-most, Math.min(most, v));

/** How high its feet are where it stands or swims. */
export function stands(of: Kind, land: Pick<Land, 'ground' | 'deep'>, x: number, z: number): number {
	const deep = land.deep(x, z);
	return land.ground(x, z) + (deep > of.wades && of.swims ? deep - of.sinks : 0);
}

export const fowl = (of: Kind, at: { x: number; z: number }, land: Land, random: () => number): Fowl => ({ of, x: at.x, y: stands(of, land, at.x, at.z), z: at.z, yaw: random() * Math.PI * 2, pitch: 0, bank: 0, mode: 'stand', clip: 'idle', rate: 1, t: 0, waits: random() * of.stands[1], to: null, trip: null, hops: 0, speed: 0 });

function play(b: Fowl, clip: Clip, rate = 1): void {
	if (b.clip !== clip) b.t = 0;
	[b.clip, b.rate] = [clip, rate];
}

function stand(b: Fowl, random: () => number): void {
	b.mode = 'stand';
	b.speed = 0;
	const [least, most] = b.of.stands;
	b.waits = least + (most - least) * random();
	const does: Clip = random() < b.of.feeds ? 'eat' : random() < 0.4 ? 'look' : 'idle';
	b.t = 0;
	play(b, does);
	// It does not break off what it has begun.
	if (does !== 'idle') b.waits = Math.max(b.waits, LONG[does]);
}

function off(b: Fowl, to: { x: number; z: number }, land: Land, random: () => number): void {
	const far = Math.hypot(to.x - b.x, to.z - b.z);
	const trip = { from: { x: b.x, y: b.y, z: b.z }, to: { ...to, y: stands(b.of, land, to.x, to.z) }, high: 0.9 + far * (0.12 + random() * 0.1), wide: far * (random() - 0.5) * 0.4, long: Math.max(1.8, far / b.of.flies), t: 0 };
	// Straight on was found clear with the goal itself.
	b.trip = [trip, { ...trip, wide: -trip.wide }].find((t) => land.clears(t)) ?? { ...trip, wide: 0 };
	b.mode = 'fly';
	play(b, 'rise', 1.6);
}

/** Moves one on by `dt` seconds. */
export function live(b: Fowl, dt: number, land: Land, random: () => number, threat: Threat | null = null): void {
	b.t += dt * b.rate;
	if (b.mode === 'fly') return flight(b, dt, land, random);
	const near = threat ? Math.hypot(b.x - threat.x, b.z - threat.z) : Infinity;
	if (near < (threat && threat.speed > RUNS ? b.of.shy.fast : b.of.shy.slow)) {
		const to = land.goal(b, threat);
		if (to) return off(b, to, land, random);
	}
	if (b.mode === 'walk') walk(b, dt, land, random);
	else {
		b.waits -= dt;
		if (b.clip !== 'idle' && b.t >= LONG[b.clip]) play(b, 'idle');
		if (b.waits <= 0) {
			const to = random() < b.of.roams ? land.goal(b, null) : null;
			if (to) return off(b, to, land, random);
			const [a, far] = [b.yaw + (random() - 0.5) * 3, 0.5 + random() * 3.5];
			b.to = { x: b.x + Math.sin(a) * far, z: b.z + Math.cos(a) * far };
			b.mode = 'walk';
			b.hops = 0;
		}
	}
	const still = 1 - Math.exp(-dt * 8);
	b.pitch -= b.pitch * still;
	b.bank -= b.bank * still;
	// Out of the water and into it no more suddenly than it walks.
	const y = stands(b.of, land, b.x, b.z);
	const hop = b.mode === 'walk' && !b.of.gait ? HOP.high * Math.abs(Math.sin(Math.PI * b.hops)) : 0;
	b.y = hop ? y + hop : b.y + (y - b.y) * (1 - Math.exp(-dt * 12));
}

function walk(b: Fowl, dt: number, land: Land, random: () => number): void {
	const { of } = b;
	const [dx, dz] = [b.to!.x - b.x, b.to!.z - b.z];
	const turn = wrap(Math.atan2(dx, dz) - b.yaw);
	b.yaw += clamp(turn, TURNS * dt);
	const afloat = of.swims > 0 && land.deep(b.x, b.z) > of.wades;
	const pace = (afloat ? of.swims : of.walks) * Math.max(0, Math.cos(turn));
	b.speed += (pace - b.speed) * (1 - Math.exp(-dt * 4));
	const far = b.speed * dt;
	const [x, z] = [b.x + Math.sin(b.yaw) * far, b.z + Math.cos(b.yaw) * far];
	// One that hops stops only once it is down again.
	const was = b.hops;
	b.hops += far / HOP.far;
	const down = !!of.gait || Math.floor(b.hops) > Math.floor(was);
	const fits = land.fits(x, z);
	if (fits) [b.x, b.z] = [x, z];
	if (!fits || (Math.hypot(dx, dz) < 0.25 && down)) return stand(b, random);
	if (afloat || !of.gait) play(b, 'idle');
	else play(b, 'walk', Math.max(0.4, b.speed / of.gait));
}

function flight(b: Fowl, dt: number, land: Land, random: () => number): void {
	const trip = b.trip!;
	trip.t += dt;
	const u = Math.min(1, Math.max(0, (trip.t - RISES) / trip.long));
	const left = trip.long + RISES - trip.t;
	const at = along(trip, u);
	const [next, before] = [along(trip, Math.min(1, u + 0.02)), along(trip, Math.min(1, u + 0.02) - 0.02)];
	const step = wrap(Math.atan2(next.x - before.x, next.z - before.z) - b.yaw) * (1 - Math.exp(-dt * 7));
	b.yaw += step;
	const flies = u > 0 && left > LANDS;
	const soft = 1 - Math.exp(-dt * 5);
	b.bank += ((flies ? clamp((-step / (dt || 1)) * 0.35, BANKS) : 0) - b.bank) * soft;
	b.pitch += ((flies ? clamp(-Math.atan2(next.y - before.y, Math.hypot(next.x - before.x, next.z - before.z)) * 0.7, TIPS) : 0) - b.pitch) * soft;
	[b.x, b.z] = [at.x, at.z];
	// The land may rise between its two ends.
	const top = (p: { x: number; z: number }) => land.ground(p.x, p.z) + land.deep(p.x, p.z);
	const under = ({ x, y, z }: Spot, t: number) => (top({ x, z }) - y) * (1 - smooth(t / CLEARS));
	b.y = Math.max(at.y, top(at) + 0.6 * Math.sin(Math.PI * u) - under(trip.from, trip.t) - under(trip.to, left));
	if (left <= LANDS) play(b, 'land', LONG.land / LANDS);
	else if (b.clip === 'rise') {
		if (b.t >= LONG.rise) play(b, 'fly', b.of.beats);
	} else if (b.t >= LONG[b.clip]) {
		b.t = 0;
		if (next.y < before.y && random() < 0.6) play(b, 'glide');
		else play(b, 'fly', b.of.beats);
	}
	if (left > 0) return;
	b.trip = null;
	b.y = trip.to.y;
	stand(b, random);
}

/** How one that stays up goes round, for ever: about where, how far out, how high at least, how fast, and its own step through that. */
export interface Round {
	x: number;
	z: number;
	low: number;
	wide: number;
	/** How far it goes up and down, and how far its way is bent from a ring, 0 to 1. */
	rises: number;
	bends: number;
	speed: number;
	phase: number;
}

/** Where one is on its round after `t` seconds. */
export function round(r: Round, t: number): Spot {
	const a = r.phase + (t * r.speed) / r.wide;
	const out = r.wide * (1 + r.bends * 0.45 * Math.sin(a * 2.3 + r.phase) + r.bends * 0.25 * Math.sin(a * 5.1));
	return { x: r.x + Math.cos(a) * out, y: r.low + r.rises * (0.5 + 0.5 * Math.sin(a * 1.7 + r.phase * 3)), z: r.z + Math.sin(a) * out };
}

/** How it faces there, rolls into its turn and tips. */
export function heads(r: Round, t: number): { yaw: number; bank: number; pitch: number } {
	const E = 0.12;
	const [a, b, c] = [round(r, t - E), round(r, t), round(r, t + E)];
	const [one, two] = [Math.atan2(b.x - a.x, b.z - a.z), Math.atan2(c.x - b.x, c.z - b.z)];
	const level = Math.hypot(c.x - a.x, c.z - a.z);
	const fast = level / (E * 2);
	return { yaw: Math.atan2(c.x - a.x, c.z - a.z), bank: clamp(-Math.atan((fast * wrap(two - one)) / E / 9.8), 1.1), pitch: clamp(-Math.atan2(c.y - a.y, level) * 0.8, TIPS) };
}
