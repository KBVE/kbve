/** How a robin keeps to the ground, hops about it and flies from place to place: worked out here, while its clips only move its body. */

export interface Spot {
	x: number;
	y: number;
	z: number;
}
export type Clip = 'idle' | 'look' | 'glance' | 'crouch' | 'hop' | 'stand' | 'rise' | 'fly' | 'glide' | 'land';

export interface Robin extends Spot {
	yaw: number;
	pitch: number;
	bank: number;
	mode: 'stand' | 'hop' | 'fly' | 'roost';
	/** Which clip it is in, and how long it has been in it, in seconds as they pass here. */
	clip: Clip;
	t: number;
	/** How long it stands still yet, how many hops are left and how far it turns in each. */
	waits: number;
	hops: number;
	turns: number;
	trip: Trip | null;
	/** Whether it goes for good at the end of its flight. */
	leaves: boolean;
	/** The nest it goes to for the night, once it is time to, and how fast it sleeps, 0 to 1. */
	home: Home | null;
	sleeps: number;
}
/** Where a robin sits in a nest, and which way it faces there. */
export interface Home extends Spot {
	yaw: number;
	/** The way out of what the nest is built against. */
	out: { x: number; z: number };
}
/** How wide a nest is from its middle and how high its rim, and how high over its foot a robin in it has its own feet, which are out of sight then, in metres. */
export const BOWL = { wide: 0.13, high: 0.12, sits: 0.004 };
/** A flight: from where to where, how high over the straight line and how far out to its side it goes, and how long it is on its way, in seconds. */
export interface Trip {
	from: Spot;
	to: Spot;
	high: number;
	wide: number;
	long: number;
	t: number;
	flees?: boolean;
}
export interface Threat {
	x: number;
	z: number;
	speed: number;
}
export interface Land {
	ground(x: number, z: number): number;
	/** Whether a bird can stand there. */
	free(x: number, z: number): boolean;
	/** Somewhere for it to go, at least so far from who scares it if anyone does. */
	goal(from: Spot, threat: Threat | null): Spot;
	/** Where it flies next on its way to a nest: right to it if nothing is between, or before it. */
	way(from: Spot, home: Home): Spot;
}

/** How long each clip is, and how much faster than it was made it is played. */
export const CLIPS: Record<Clip, { long: number; rate: number }> = {
	idle: { long: 0.87, rate: 1 },
	look: { long: 2.43, rate: 1.3 },
	glance: { long: 2.5, rate: 1.3 },
	crouch: { long: 0.83, rate: 2 },
	hop: { long: 0.83, rate: 2 },
	stand: { long: 0.83, rate: 2 },
	rise: { long: 1.23, rate: 1.7 },
	fly: { long: 1.03, rate: 2.6 },
	glide: { long: 2.03, rate: 1.6 },
	land: { long: 1.23, rate: 1.7 },
};
const lasts = (clip: Clip) => CLIPS[clip].long / CLIPS[clip].rate;
/** When in each hop its feet are off the ground, as shares of the clip; how far it goes in one and how high, in metres. */
const AIR = [0.36, 0.66] as const;
const HOP = { far: 0.13, high: 0.045 };
/** When its feet leave the ground in getting up, and when they touch it in coming down, as shares of those clips. */
const OFF = 0.33;
const TOUCH = 0.56;
/** How long one that was startled out of its nest stays away, at least and at most, and how long one takes to fall asleep and to wake, in seconds. */
const AWAY = [7, 14] as const;
const DOZES = 5;
const WAKES = 0.7;
/** How fast it flies and flees, in metres a second. */
const SPEED = { cruise: 6, flee: 8.5 };
/** How near one who walks and one who runs may come, in metres, and how fast running is. */
export const SHY = { slow: 2.6, fast: 6, quick: 3 };
/** The most it rolls and tips, in radians. */
const BANKS = 0.6;
const TIPS = 0.6;

const wrap = (a: number) => Math.atan2(Math.sin(a), Math.cos(a));
const ease = (u: number) => u * u * (3 - 2 * u);
const clamp = (v: number, most: number) => Math.max(-most, Math.min(most, v));

export const robin = (at: Spot, random: () => number): Robin => ({ ...at, yaw: random() * Math.PI * 2, pitch: 0, bank: 0, mode: 'stand', clip: 'idle', t: 0, waits: 0.5 + random() * 3, hops: 0, turns: 0, trip: null, leaves: false, home: null, sleeps: 0 });

/** One asleep in its nest already. */
export const roosting = (home: Home, random: () => number): Robin => ({ ...robin(home, random), yaw: home.yaw, mode: 'roost', home, sleeps: 1 });

/** Where a flight is at a share `u` of its way. */
export function along({ from, to, high, wide }: Trip, u: number): Spot {
	const s = ease(u);
	const [dx, dz] = [to.x - from.x, to.z - from.z];
	const far = Math.hypot(dx, dz) || 1;
	const out = wide * Math.sin(Math.PI * s);
	return { x: from.x + dx * s - (dz / far) * out, y: from.y + (to.y - from.y) * s + high * 4 * s * (1 - s), z: from.z + dz * s + (dx / far) * out };
}

export function depart(b: Robin, to: Spot, flees: boolean, random: () => number): void {
	const far = Math.hypot(to.x - b.x, to.z - b.z);
	b.trip = { from: { x: b.x, y: b.y, z: b.z }, to, high: 0.8 + far * (0.1 + random() * 0.08), wide: far * (random() - 0.5) * 0.4, long: Math.max(1.6, far / (flees ? SPEED.flee : SPEED.cruise)), t: 0, flees };
	b.mode = 'fly';
	play(b, 'rise');
}

function play(b: Robin, clip: Clip): void {
	b.clip = clip;
	b.t = 0;
}

function settle(b: Robin, random: () => number): void {
	b.mode = 'stand';
	b.waits = 0.8 + random() * 3.5;
	play(b, random() < 0.35 ? 'look' : random() < 0.5 ? 'glance' : 'idle');
}

/** Moves it on by `dt` seconds; says false once it is gone for good. */
export function live(b: Robin, dt: number, land: Land, random: () => number, threat: Threat | null = null): boolean {
	b.t += dt;
	if (b.mode === 'fly') return flight(b, dt, land, random);
	const near = threat ? Math.hypot(b.x - threat.x, b.z - threat.z) : Infinity;
	if (b.mode === 'roost') return roost(b, dt, land, random, near < SHY.fast && threat!.speed > SHY.quick ? threat : null);
	if (b.leaves || near < ((threat?.speed ?? 0) > SHY.quick ? SHY.fast : SHY.slow)) {
		depart(b, land.goal(b, threat), true, random);
		return true;
	}
	if (b.mode === 'hop') hop(b, dt, land, random);
	else {
		b.y = land.ground(b.x, b.z);
		b.waits -= dt;
		if (b.waits <= 0 && (b.clip === 'idle' || b.t >= lasts(b.clip))) {
			if (b.home) depart(b, land.way(b, b.home), false, random);
			else if (random() < 0.12) depart(b, land.goal(b, null), false, random);
			else {
				b.mode = 'hop';
				b.hops = 2 + Math.floor(random() * 4);
				b.turns = ((random() - 0.5) * 2.4) / b.hops;
				play(b, 'crouch');
			}
		} else if (b.clip !== 'idle' && b.t >= lasts(b.clip)) play(b, 'idle');
	}
	const still = 1 - Math.exp(-dt * 10);
	b.pitch -= b.pitch * still;
	b.bank -= b.bank * still;
	return true;
}

/** It sits in its nest, and is asleep before long. Only who runs by wakes it. */
function roost(b: Robin, dt: number, land: Land, random: () => number, threat: Threat | null): boolean {
	if (threat || !b.home) {
		b.sleeps = Math.max(0, b.sleeps - dt / WAKES);
		b.waits -= dt;
		// One that is startled is off at once; by morning light it wakes first.
		if (!threat && (b.sleeps > 0 || b.waits > 0)) return true;
		depart(b, land.goal(b, threat), !!threat, random);
		return true;
	}
	b.sleeps = Math.min(1, b.sleeps + dt / DOZES);
	const settles = 1 - Math.exp(-dt * 3);
	b.yaw += wrap(b.home.yaw - b.yaw) * settles;
	b.pitch -= b.pitch * settles;
	b.bank -= b.bank * settles;
	[b.x, b.y, b.z] = [b.home.x, b.home.y, b.home.z];
	if (b.clip !== 'idle' && b.t >= lasts(b.clip)) play(b, 'idle');
	return true;
}

function hop(b: Robin, dt: number, land: Land, random: () => number): void {
	const long = lasts(b.clip);
	const share = (t: number) => Math.min(1, Math.max(0, (t / long - AIR[0]) / (AIR[1] - AIR[0])));
	const [was, now] = [share(b.t - dt), share(b.t)];
	b.yaw += b.turns * (now - was);
	const far = HOP.far * (now - was);
	const [x, z] = [b.x + Math.sin(b.yaw) * far, b.z + Math.cos(b.yaw) * far];
	if (land.free(x, z)) [b.x, b.z] = [x, z];
	else b.turns = Math.PI * 0.6;
	b.y = land.ground(b.x, b.z) + HOP.high * Math.sin(Math.PI * now);
	if (b.t < long) return;
	b.hops--;
	if (b.hops > 0) play(b, b.hops === 1 ? 'stand' : 'hop');
	else settle(b, random);
}

function flight(b: Robin, dt: number, land: Land, random: () => number): boolean {
	const trip = b.trip!;
	b.sleeps = Math.max(0, b.sleeps - dt / WAKES);
	const [up, down] = [lasts('rise') * OFF, lasts('land') * TOUCH];
	trip.t += dt;
	const u = Math.min(1, Math.max(0, (trip.t - up) / trip.long));
	const left = trip.long + up - trip.t;
	const at = along(trip, u);
	const next = along(trip, Math.min(1, u + 0.02));
	const before = along(trip, Math.min(1, u + 0.02) - 0.02);
	const heading = Math.atan2(next.x - before.x, next.z - before.z);
	const turned = wrap(heading - b.yaw);
	const step = turned * (1 - Math.exp(-dt * 9));
	b.yaw += step;
	const level = Math.hypot(next.x - before.x, next.z - before.z);
	const flying = u > 0 && left > down;
	const soft = 1 - Math.exp(-dt * 6);
	b.bank += ((flying ? clamp(-step / (dt || 1) * 0.35, BANKS) : 0) - b.bank) * soft;
	b.pitch += ((flying ? clamp(-Math.atan2(next.y - before.y, level) * 0.7, TIPS) : 0) - b.pitch) * soft;
	// The land may rise between its two ends.
	[b.x, b.z] = [at.x, at.z];
	b.y = u <= 0 || u >= 1 ? at.y : Math.max(at.y, land.ground(at.x, at.z) + 0.5 * Math.sin(Math.PI * u));
	if (left <= down) {
		if (b.clip !== 'land') play(b, 'land');
	} else if (b.clip === 'rise') {
		if (b.t >= lasts('rise')) play(b, 'fly');
	} else if (b.t >= lasts(b.clip)) play(b, next.y < before.y && random() < 0.5 ? 'glide' : 'fly');
	if (b.clip !== 'land' || b.t < lasts('land')) return true;
	if (b.leaves) return false;
	b.trip = null;
	settle(b, random);
	if ('yaw' in trip.to) {
		b.mode = 'roost';
		b.waits = random() * 6;
	} else if (b.home && trip.flees) b.waits = AWAY[0] + (AWAY[1] - AWAY[0]) * random();
	return true;
}
