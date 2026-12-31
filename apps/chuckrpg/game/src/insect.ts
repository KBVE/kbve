/** How an insect flies, lands and gets up again, steered and not animated: whatever plays on its rig only beats its wings and moves its legs. */

import { Vector3 } from 'three';

export type Mode = 'fly' | 'land' | 'sit' | 'rise' | 'dead';

export interface Flight {
	x: number;
	y: number;
	z: number;
	vx: number;
	vy: number;
	vz: number;
	/** Which way it faces, its roll into a turn and its nose up, in radians. */
	yaw: number;
	bank: number;
	pitch: number;
	mode: Mode;
	/** How long it has been doing it, in seconds, and how long it is to sit. */
	t: number;
	sits: number;
	/** Where it is going, and where it keeps to. */
	to: { x: number; y: number; z: number };
	home: { x: number; z: number };
	/** Its own step through the wobble of its flight. */
	phase: number;
	/** Whether it is drawn to something, and goes straight there, wherever that is put, and shy only of what comes fast. */
	drawn: boolean;
	/** How far above the ground it sits, on a flower; 0 on the ground. */
	seat: number;
	/** The ground under it where it sits, how it lies on that, and when that was felt for. */
	lies?: { x: number; z: number; yaw: number; t: number; floor: number; pitch: number; bank: number };
}

/** Somewhere to set down near a point, such as a flower: where, and how high above the ground. */
export type Rest = (x: number, z: number) => { x: number; z: number; high: number } | null;

export interface Threat {
	x: number;
	z: number;
	/** How fast it comes, in metres a second. */
	speed: number;
}

/** How fast it flies and flees, and how quickly it changes how it goes, in metres a second and a second squared. */
export const SPEED = { cruise: 1.4, flee: 3.6, turn: 5 };
/** How far from home it goes, how high over the ground, above the grass and at the height of a face, and how near a goal is near enough, in metres. */
export const ROAM = 7;
export const HIGH = [0.9, 1.7] as const;
const NEAR = 0.35;
/** How near what comes at it may get, and how near if slowly, in metres. */
const SHY = { fast: 2.6, slow: 1.1, quick: 2.5 };
/** How long it sits, in seconds, and how sure it is to land at each goal it gets to. */
const SITS = [2, 6] as const;
const LANDS = 0.2;
/** How long it takes to get up, and how high it is when it has. */
const RISES = 0.9;
/** How far over the ground its body is when it sits, in metres. */
export const STANDS = 0.012;
/** How far it rolls into a turn, and the most it rolls and tips. */
const BANKS = 0.35;
const TIPS = 0.6;

export function hatch(x: number, z: number, ground: (x: number, z: number) => number, random: () => number): Flight {
	const y = ground(x, z) + STANDS;
	const f: Flight = { x, y, z, vx: 0, vy: 0, vz: 0, yaw: random() * Math.PI * 2, bank: 0, pitch: 0, mode: 'sit', t: 0, sits: SITS[0] * random(), to: { x, y, z }, home: { x, z }, phase: random() * 100, drawn: false, seat: 0 };
	return f;
}

/** Somewhere new to go, near home, at a height it likes. */
export function wander(f: Flight, ground: (x: number, z: number) => number, random: () => number): void {
	const [a, r] = [random() * Math.PI * 2, Math.sqrt(random()) * ROAM];
	const [x, z] = [f.home.x + Math.cos(a) * r, f.home.z + Math.sin(a) * r];
	f.to = { x, y: ground(x, z) + HIGH[0] + (HIGH[1] - HIGH[0]) * random(), z };
}

const set = (f: Flight, mode: Mode) => {
	f.mode = mode;
	if (mode !== 'sit') f.seat = 0;
	f.t = 0;
};

/** How far apart the ground is tried under one that sits, to lie along its slope, in metres. */
const FEELS = 0.04;

/** For how long one that sits takes the ground under it to be as it was, in seconds. */
const TRUSTS = 1;
function lie(f: Flight, ground: (x: number, z: number) => number): NonNullable<Flight['lies']> {
	const had = f.lies;
	if (had && had.x === f.x && had.z === f.z && had.yaw === f.yaw && f.t >= had.t && f.t < had.t + TRUSTS) return had;
	const ax = Math.sin(f.yaw) * FEELS;
	const az = Math.cos(f.yaw) * FEELS;
	const { x, z, yaw, t } = f;
	return (f.lies = {
		x,
		z,
		yaw,
		t,
		floor: ground(x, z),
		pitch: -Math.atan2(ground(x + ax, z + az) - ground(x - ax, z - az), FEELS * 2),
		bank: Math.atan2(ground(x + az, z - ax) - ground(x - az, z + ax), FEELS * 2),
	});
}

/** Moves it on by `dt` seconds. `keep` puts it back out of anything it has flown into, and says whether it had to. */
export function fly(f: Flight, dt: number, ground: (x: number, z: number) => number, random: () => number, threat: Threat | null = null, keep: ((f: Flight) => boolean) | null = null, rest: Rest | null = null): void {
	f.t += dt;
	f.phase += dt;
	if (f.mode === 'dead') return fall(f, dt, ground(f.x, f.z));
	const [tx, tz] = threat ? [f.x - threat.x, f.z - threat.z] : [0, 0];
	const near = threat ? Math.hypot(tx, tz) : Infinity;
	const scared = threat !== null && (f.drawn ? near < SHY.fast && threat.speed > SHY.quick : near < SHY.slow || (near < SHY.fast && threat.speed > SHY.quick));
	if (scared) f.drawn = false;
	if (scared && f.mode !== 'rise') {
		const away = Math.atan2(tz, tx) + (random() - 0.5);
		const [x, z] = [f.x + Math.cos(away) * ROAM * 0.8, f.z + Math.sin(away) * ROAM * 0.8];
		f.to = { x, y: ground(x, z) + HIGH[1], z };
		set(f, f.mode === 'sit' ? 'rise' : 'fly');
	}
	if (f.mode === 'sit') {
		f.vx = f.vy = f.vz = 0;
		const lies = lie(f, ground);
		f.y = lies.floor + STANDS + f.seat;
		f.pitch = f.seat ? 0 : lies.pitch;
		f.bank = f.seat ? 0 : lies.bank;
		if (f.t > f.sits) {
			wander(f, ground, random);
			set(f, 'rise');
		}
		return;
	}
	if (f.mode === 'rise') {
		f.vx = f.vz = 0;
		f.vy = (1.2 * (1 - f.t / RISES)) / RISES + 0.2;
		f.y += f.vy * dt;
		f.pitch += (0.25 - f.pitch) * Math.min(1, dt * 4);
		if (f.t > RISES) set(f, 'fly');
		return;
	}
	const fast = scared || (threat !== null && near < SHY.fast) ? SPEED.flee : SPEED.cruise;
	const [dx, dy, dz] = [f.to.x - f.x, f.to.y - f.y, f.to.z - f.z];
	const far = Math.hypot(dx, dy, dz);
	// It slows as it comes to where it lands; in the air it weaves about its way there.
	const slow = f.mode === 'land' ? Math.min(1, far / 0.8) * 0.8 + 0.08 : Math.min(1, far / 0.6);
	const weave = f.mode === 'land' ? 0 : f.drawn ? 0.08 * Math.min(1, far / 0.4) : 0.45;
	const want = [
		(dx / (far || 1)) * fast * slow + weave * Math.sin(f.phase * 2.3),
		(dy / (far || 1)) * fast * slow + weave * 0.6 * Math.sin(f.phase * 3.1 + 1),
		(dz / (far || 1)) * fast * slow + weave * Math.cos(f.phase * 1.9),
	];
	// Down in the grass it climbs out before it goes anywhere.
	const low = f.mode === 'fly' ? HIGH[0] - (f.y - ground(f.x, f.z)) : 0;
	if (low > 0) want[1] = Math.max(want[1], low * 3 + 0.3);
	const [ax, ay, az] = [want[0] - f.vx, want[1] - f.vy, want[2] - f.vz];
	const pull = Math.hypot(ax, ay, az);
	const k = Math.min(1, (SPEED.turn * dt) / (pull || 1));
	const was = Math.atan2(f.vx, f.vz);
	f.vx += ax * k;
	f.vy += ay * k;
	f.vz += az * k;
	f.x += f.vx * dt;
	f.y += f.vy * dt;
	f.z += f.vz * dt;
	if (keep?.(f) && f.mode === 'fly') wander(f, ground, random);
	const under = ground(f.x, f.z) + STANDS;
	if (f.y < under) [f.y, f.vy] = [under, Math.max(0, f.vy)];
	const level = Math.hypot(f.vx, f.vz);
	if (level > 0.05) {
		const heading = Math.atan2(f.vx, f.vz);
		const turned = Math.atan2(Math.sin(heading - f.yaw), Math.cos(heading - f.yaw));
		f.yaw += turned * Math.min(1, dt * 6);
		const rate = Math.atan2(Math.sin(heading - was), Math.cos(heading - was)) / (dt || 1);
		f.bank += (clamp(-rate * level * BANKS, TIPS) - f.bank) * Math.min(1, dt * 5);
	}
	f.pitch += (clamp(-Math.atan2(f.vy, level + 0.3) * 0.6 + level * 0.12, TIPS) - f.pitch) * Math.min(1, dt * 4);
	if (f.mode === 'land' && f.y - f.to.y < 0.01 && far < 0.05) {
		set(f, 'sit');
		f.seat = Math.max(0, f.to.y - under);
		f.sits = SITS[0] + (SITS[1] - SITS[0]) * random();
		return;
	}
	if (f.mode === 'fly' && far < NEAR && !f.drawn) {
		if (random() < LANDS) {
			const [x, z] = [f.to.x, f.to.z];
			const on = rest?.(x, z) ?? null;
			f.to = on ? { x: on.x, y: ground(on.x, on.z) + STANDS + on.high, z: on.z } : { x, y: ground(x, z) + STANDS, z };
			set(f, 'land');
		} else wander(f, ground, random);
	}
	// Once well away from home, from fright, home is where it went.
	if (Math.hypot(f.x - f.home.x, f.z - f.home.z) > ROAM * 2) f.home = { x: f.x, z: f.z };
}

/** How fast one swatted falls, and how fast it tumbles on the way down. */
const GRAVITY = 9.8;
const TUMBLES = 9;

/** Knocks it out of the air, or off where it sat, along `way` at `speed` metres a second. */
export function swat(f: Flight, way: { x: number; z: number }, speed = 1.6): void {
	f.mode = 'dead';
	f.t = 0;
	[f.vx, f.vy, f.vz] = [way.x * speed, 0.6, way.z * speed];
}

function fall(f: Flight, dt: number, floor: number): void {
	const down = f.y - floor - STANDS;
	if (down < 1e-3 && f.vy <= 0) {
		f.y = floor + STANDS;
		f.vx = f.vy = f.vz = 0;
		// It ends on its back, or near enough.
		f.bank += (Math.PI * 0.85 - f.bank) * Math.min(1, dt * 8);
		f.pitch += (0 - f.pitch) * Math.min(1, dt * 8);
		return;
	}
	f.vy -= GRAVITY * dt;
	f.vx *= 1 - Math.min(1, dt * 1.5);
	f.vz *= 1 - Math.min(1, dt * 1.5);
	f.x += f.vx * dt;
	f.y = Math.max(floor + STANDS, f.y + f.vy * dt);
	f.z += f.vz * dt;
	f.bank += TUMBLES * dt;
	f.pitch += TUMBLES * 0.6 * dt;
}

/** Whether a blade seen going from `a` to `b` this frame passes within `r` of a point, from an eye that sees as far as `reach`. */
const [base, tip, way, p] = [new Vector3(), new Vector3(), new Vector3(), new Vector3()];
export function swept(eye: Vector3, a: { base: Vector3; tip: Vector3 }, b: { base: Vector3; tip: Vector3 }, at: { x: number; y: number; z: number }, r: number, reach: number): boolean {
	p.set(at.x, at.y, at.z).sub(eye);
	if (p.length() > reach + r) return false;
	const steps = Math.max(1, Math.ceil(a.tip.distanceTo(b.tip) / r));
	for (let i = 0; i <= steps; i++) {
		base.copy(a.base).lerp(b.base, i / steps);
		tip.copy(a.tip).lerp(b.tip, i / steps);
		for (let k = 0; k <= 8; k++) {
			way.copy(base).lerp(tip, k / 8).sub(eye).normalize();
			const along = Math.max(0, Math.min(reach, p.dot(way)));
			if (p.distanceToSquared(way.clone().multiplyScalar(along)) < r * r) return true;
		}
	}
	return false;
}

const clamp = (v: number, most: number) => Math.max(-most, Math.min(most, v));
