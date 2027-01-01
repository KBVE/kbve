import { suffers } from './hurts';
import { DRAWN, DRAWS, type Prize } from './fray';
import { AnimationMixer, LoopOnce, LoopRepeat, Object3D, Quaternion, Vector3, type AnimationAction, type AnimationClip } from 'three';
import { Coat } from './blood';
import { Limb, type Plan } from './limbs';
import type { Led } from './online/herd';
import { npcdb } from './rows';
import type { Round } from './search';
import { Seams, type Blow, type Cut } from './sever';
import type { Target } from './target';

const { stats, behavior } = npcdb['timber-wolf'];

const B = (s: string) => `Wolf_-${s}`;
const cut = (limb: string, bone: string, to: string, at: number, r: number): Cut => ({ limb, bone: B(bone), to: B(to), at, slant: 0, r });

/** Where it comes apart: its tail at any time, its head and legs once it is down. */
export const SEAMS = new Seams(
	[
		cut('head', 'Neck2', 'Head', 0.2, 0.11),
		cut('tail', 'Tail', 'Tail5', 0.25, 0.05),
		cut('tail', 'Tail', 'Tail5', 0.6, 0.035),
		...['L', 'R'].flatMap((s) => [cut(`fore_${s.toLowerCase()}`, `${s}-Forearm`, `${s}-Hand`, 0.35, 0.04), cut(`hind_${s.toLowerCase()}`, `${s}-Calf`, `${s}-HorseLink`, 0.45, 0.045)]),
	],
	[{ limbs: ['tail'], end: B('Tail5') }, ...['L', 'R'].flatMap((s) => [{ limbs: [`fore_${s.toLowerCase()}`], end: B(`${s}-Finger0`) }, { limbs: [`hind_${s.toLowerCase()}`], end: B(`${s}-Foot`) }])],
);
/** What may come off it while it stands. */
const LOOSE = /tail/;
const PLANS: Plan[] = [
	{ name: 'head', from: B('Neck2'), to: B('Head'), past: 1.6, r: 0.11, health: 3 },
	{ name: 'neck', from: B('Neck'), to: B('Neck2'), r: 0.13, health: 4 },
	{ name: 'chest', from: B('Spine1'), to: B('Neck'), r: 0.17, health: 5 },
	{ name: 'belly', from: B('Pelvis'), to: B('Spine1'), r: 0.16, health: 5 },
	{ name: 'tail', from: B('Tail'), to: B('Tail5'), r: 0.06, health: 2 },
	...['L', 'R'].flatMap((s) => [
		{ name: `fore_${s.toLowerCase()}`, from: B(`${s}-UpperArm`), to: B(`${s}-Hand`), r: 0.05, health: 3 },
		{ name: `hind_${s.toLowerCase()}`, from: B(`${s}-Thigh`), to: B(`${s}-Foot`), r: 0.06, health: 3 },
	]),
];

/** What a full sword blow takes of its health, and how much of that counts by where it lands. */
const BLOW = 4;
const WORTH: [RegExp, number][] = [[/head|neck/, 1.4], [/tail/, 0.4], [/fore|hind/, 0.7]];

/** How fast its feet go back in the walk and run clips, and how fast it goes, in metres a second. */
const STRIDES = { Walk: 1.11, Run: 3.04 };
const WALKS = 1.1;
const RUNS = stats.speed;
/** How fast it turns, walking and running, in radians a second. */
const TURNS = { walk: 2.2, run: 4.5 };
/** From its middle, how near whom it hunts it bites, how far it leaps from, and how far a leap carries it, in metres. */
export const BITES = 1.55;
/** How far over or under its own feet it bites, less than from floor to floor, in metres. */
const HIGH = 2;
/** How long it stays under whom it cannot reach, in seconds. */
const TIRES = 6;
export const LEAPS = [2.6, 4.4];
export const LUNGE = 2.6;
/** When in each clip the jaws close, as a share of it, and how long it waits after, in seconds. */
export const SNAP = { bite: [0.3, 0.55], leap: [0.4, 0.65] };
const BREATHES = [1.1, 2.2];
/** How far round whom it hunts it waits its turn, in metres. */
const RING = 3.2;
/** How long it stands, at least and at most, between strolls, in seconds. */
const IDLES = [3, 9];
/** How far off the way it faces it tries to slide when that is shut, in radians. */
const SLIDES = [0, 0.5, -0.5, 1, -1, 1.5, -1.5];
/** How often a way round is looked for again while it is on one, in seconds. */
export const REROUTES = 0.6;
/** How long it stands at most, as a hunt begins, until it knows the way round what bars it, in seconds. */
const WAITS = 0.6;
/** How often it looks for a wall between it and whom it is near enough to bite, in seconds. */
const LOOKS = 0.25;
/** How long it is shaken by a blow, in seconds. */
const SHAKEN = 0.45;
/** How far off whom it hunts is still seen, in metres. */
const LOSES = behavior.aggro_range * 2;

export type Does = 'idle' | 'walk' | 'rest' | 'howl' | 'hunt' | 'bite' | 'leap' | 'shaken' | 'home' | 'die';

type Spot = { x: number; z: number };

/** What of a dead one bends to the ground on its own, by the bone it turns at, and whether it also sinks to it. */
const BENDS: [limb: string, bone: string, sinks: boolean][] = [['head', B('Neck'), true], ['tail', B('Tail'), true], ...['L', 'R'].flatMap((s): [string, string, boolean][] => [[`fore_${s.toLowerCase()}`, B(`${s}-UpperArm`), false], [`hind_${s.toLowerCase()}`, B(`${s}-Thigh`), false]])];
/** The furthest one of them bends, in radians. */
const BEND = 0.7;
/** How far from the middle of a dead one the ground is felt, along it and across, in metres. */
const LONG = 0.65;
const BROAD = 0.35;
/** How much of its thickness a dead one lies clear of the ground, as it gives a little. */
const CLEARS = 0.8;
const UP = new Vector3(0, 1, 0);
const mix = (a: number, b: number, k: number) => a + (b - a) * k;

/** How ground lies about a spot for whoever faces `yaw` there: how far it rises ahead and to their left, in metres a metre. */
export function lay(ground: Land['ground'], { x, z }: Spot, yaw: number): { ahead: number; aside: number } {
	const [s, c] = [Math.sin(yaw), Math.cos(yaw)];
	const at = (a: number, b: number) => ground(x + s * a * LONG + c * b * BROAD, z + c * a * LONG - s * b * BROAD);
	const all = [-1, 0, 1];
	const sum = (of: (k: number) => number) => all.reduce((n, k) => n + of(k), 0) / 3;
	return { ahead: sum((b) => at(1, b) - at(-1, b)) / (2 * LONG), aside: sum((a) => at(a, 1) - at(a, -1)) / (2 * BROAD) };
}

/** What a wolf needs of where it is: `round` looks for a way round what stands between. */
export interface Land {
	ground(x: number, z: number): number;
	clear(a: Spot, b: Spot): boolean;
	round?: Round;
	/** How far a place is from what cannot be walked through, in metres. */
	clearance?(at: Spot): number;
	/** Whether a wall is between two within reach of each other. */
	walls?(a: Vector3, b: Vector3): boolean;
}

/** Whom it may go for: the player, as null, or an ally by their number. */
export interface Prey {
	at: Vector3;
	who: number | null;
	/** Whether it would sooner have this one than another as near. */
	guards?: boolean;
}

/** Its jaws closing on `who`, going `way`. */
export interface Bite {
	harm: number;
	way: Vector3;
	leap: boolean;
	who: number | null;
}

/** How far from where it keeps it goes back there of itself, and how far ahead it looks for a way, in metres. */
const STRAYS = behavior.wander_radius + 6;
const LEG = 30;
/** Where one is who has gone `far` from `a` to `b`, or `b` if that is nearer. */
const toward = (a: Spot, b: Spot, far: number): Spot => {
	const k = Math.min(1, far / Math.max(1e-6, Math.hypot(b.x - a.x, b.z - a.z)));
	return { x: a.x + (b.x - a.x) * k, z: a.z + (b.z - a.z) * k };
};

const round = (a: number) => Math.atan2(Math.sin(a), Math.cos(a));

/** One of a pack in the woods: it strolls about its den, and hunts whoever comes too near. */
export class Wolf implements Target {
	readonly kind = 'timber-wolf';
	readonly size = 1.3;
	readonly post = false;
	readonly bleeds = true;
	gone = 0;
	readonly at: Vector3;
	limbs: Limb[];
	hits = 0;
	health: number = stats.hp;
	fallen: true | null = null;
	does: Does = 'idle';
	t = 0;
	/** Set when something should set the rest of its pack on whom it hunts. */
	roused = false;
	private readonly mixer: AnimationMixer;
	protected readonly clips = new Map<string, AnimationAction>();
	protected playing: AnimationAction | null = null;
	private until = 0;
	private to: { x: number; z: number } | null = null;
	private rest = 0;
	private bit = false;
	private stuck = 0;
	/** How long it has stood for its first way in this hunt, in seconds. */
	private stood = 0;
	/** Until it looks for a wall again, in seconds, and whether there was one. */
	private peers = 0;
	private walled = false;
	/** Whom it is after. */
	private quarry: number | null = null;
	/** How long that one has been out of its reach over it, in seconds. */
	private under = 0;
	/** Where it was before it hunted, and whether it is on its way to where its pack keeps, and not back from a hunt. */
	private from: Spot = { x: 0, z: 0 };
	private treks = false;
	/** Told of blows in place of taking them, for one that the zone moves. */
	told: ((harm: number, shakes: boolean) => void) | null = null;
	/** Its number, for one the zone moves. */
	no: number | null = null;
	/** Told of what it has lost, each time it loses more. */
	severed: ((gone: number) => void) | null = null;
	private begun: number | null = null;
	/** The bones that were bent to the ground, as the clip has them. */
	protected readonly bent = new Map<Object3D, Quaternion>();

	constructor(
		readonly figure: Object3D,
		clips: AnimationClip[],
		readonly den: Spot,
		/** Its place about whom it hunts while it waits to bite, as a turn from the way they were found. */
		private readonly place: number,
		private readonly land: Land,
		private readonly random: () => number = Math.random,
		readonly blood = new Coat(),
	) {
		this.at = figure.position;
		figure.rotation.order = 'YXZ';
		this.mixer = new AnimationMixer(figure);
		for (const c of clips) this.clips.set(c.name, this.mixer.clipAction(c));
		const bone = (name: string) => figure.getObjectByName(name)!;
		this.limbs = PLANS.map((p) => new Limb(p, bone(p.from), bone(p.to)));
		this.play('IdleBreathe', { fade: 0, from: random() });
		this.until = IDLES[0] + random() * (IDLES[1] - IDLES[0]);
	}

	get yaw(): number {
		return this.figure.rotation.y;
	}

	get ahead(): Vector3 {
		return new Vector3(Math.sin(this.yaw), 0, Math.cos(this.yaw));
	}

	get middle(): Vector3 {
		return this.at.clone().setY(this.at.y + (this.fallen ? 0.25 : 0.6));
	}

	/** Its health when whole. */
	get most(): number {
		return stats.hp;
	}

	get left(): number {
		return this.fallen ? 0 : this.health / stats.hp;
	}

	/** Whether it is after someone. */
	get hunting(): boolean {
		return /howl|hunt|bite|leap|shaken/.test(this.does);
	}

	hit(way: Vector3): void {
		this.hits++;
		if (this.told) return this.fallen ? undefined : this.told(0, true);
		this.roused = true;
		if (this.fallen || this.does === 'leap') return;
		const side = way.x * Math.cos(this.yaw) - way.z * Math.sin(this.yaw);
		this.begin('shaken');
		this.play(Math.abs(side) < 0.5 ? 'GetHitFront' : side > 0 ? 'GetHitLeft' : 'GetHitRight', { once: true, fade: 0.08 });
	}

	cut(limb: Limb, harm: number): Blow {
		const was = limb.health;
		limb.health = Math.max(0, was - harm);
		this.roused = true;
		const took = harm * BLOW * (WORTH.find(([name]) => name.test(limb.name))?.[1] ?? 1);
		if (!this.fallen) suffers(this, took, limb.follow().a.clone().lerp(limb.b, 0.5));
		if (!this.fallen && this.told) this.told(took, false);
		else if (!this.fallen) {
			this.health = Math.max(0, this.health - took);
			if (!this.health) {
				this.fallen = true;
				this.begin('die');
			}
		}
		if (harm < was) return 'holds';
		return (this.fallen || LOOSE.test(limb.name)) && SEAMS.of(limb.name).length && (was <= 0 || harm >= 1) ? 'off' : 'limp';
	}

	lose(n: number): void {
		this.without(SEAMS.without(this.gone, n));
		const stump = this.limbs.find((l) => l.name === SEAMS.cuts[n].limb);
		if (stump) stump.health = 1;
		this.severed?.(this.gone);
	}

	without(gone: number): void {
		this.gone = gone;
		this.limbs = this.limbs.filter((l) => !SEAMS.lost(this.gone, l.name));
		for (const l of this.limbs) l.left = SEAMS.left(this.gone, l.name);
	}

	/** Has its pack keep at `to`, once it is not after anyone. */
	keep(to: Spot): void {
		if (this.hunting || (to.x === this.den.x && to.z === this.den.z)) return;
		Object.assign(this.den, { x: to.x, z: to.z });
		this.treks ||= this.does === 'home';
	}

	/** Goes for `who` from wherever it is, as one of its pack heard. */
	rouse(who: number | null = null): void {
		if (this.fallen || this.hunting || (this.does === 'home' && !this.treks)) return;
		this.quarry = who;
		this.begin('hunt');
	}

	/** Whom it is after, while it hunts. */
	get after(): number | null {
		return this.quarry;
	}

	protected play(name: string, { fade = 0.25, from = 0, speed = 1, once = false } = {}): void {
		const next = this.clips.get(name)!;
		const was = this.playing;
		if (was === next && !once) return;
		next.reset().setLoop(once ? LoopOnce : LoopRepeat, Infinity);
		next.clampWhenFinished = once;
		next.time = from * next.getClip().duration;
		next.timeScale = speed;
		next.play();
		if (was && was !== next && fade) was.crossFadeTo(next, fade, false);
		else if (was !== next) was?.stop();
		this.playing = next;
	}

	private begin(does: Does): void {
		[this.does, this.t, this.bit, this.stuck] = [does, 0, false, 0];
		if (does === 'idle') this.play(this.random() < 0.3 ? 'IdleLookAround' : 'IdleBreathe', { fade: 0.4 });
		else if (does === 'walk' || does === 'home') this.play('Walk', { fade: 0.35 });
		else if (does === 'rest') this.play('GoToRest', { once: true, fade: 0.3 });
		else if (does === 'howl') this.play('Howl', { once: true, fade: 0.25 });
		else if (does === 'hunt') this.play('Run', { fade: 0.2 });
		else if (does === 'bite') this.play('Bite', { once: true, fade: 0.1 });
		else if (does === 'leap') this.play('JumpBite', { once: true, fade: 0.1 });
		else if (does === 'die') this.play('Death', { once: true, fade: 0.15 });
	}

	protected get over(): boolean {
		const p = this.playing!;
		return p.time >= p.getClip().duration - 1e-3;
	}

	/** Turns it toward `to` at `rate`, and returns how far off it still is. */
	private face(to: { x: number; z: number }, rate: number, dt: number): number {
		const off = round(Math.atan2(to.x - this.at.x, to.z - this.at.z) - this.yaw);
		this.figure.rotation.y += Math.max(-rate * dt, Math.min(rate * dt, off));
		return off - Math.max(-rate * dt, Math.min(rate * dt, off));
	}

	/** Goes `speed` along the way it faces, or slides off aside along what stands there. */
	private go(speed: number, dt: number): void {
		const far = speed * dt;
		for (const turn of SLIDES) {
			const [x, z] = [Math.sin(this.yaw + turn), Math.cos(this.yaw + turn)];
			if (!this.land.clear(this.at, { x: this.at.x + x * far * 5, z: this.at.z + z * far * 5 })) continue;
			// Aside it goes slower, the further off it turns.
			const much = Math.cos(turn * 0.6);
			this.at.x += x * far * much;
			this.at.z += z * far * much;
			if (!turn) this.stuck = 0;
			else this.stuck += dt * 0.25;
			return;
		}
		this.stuck += dt;
		// Pushed in against a trunk, it backs out the way that gives it most room.
		const room = this.land.clearance;
		if (!room) return;
		let [best, most] = [-1, room(this.at)];
		for (let k = 0; k < 8; k++) {
			const r = room({ x: this.at.x + Math.sin(k * 0.785) * far, z: this.at.z + Math.cos(k * 0.785) * far });
			if (r > most) [best, most] = [k, r];
		}
		if (best < 0) return;
		this.at.x += Math.sin(best * 0.785) * far;
		this.at.z += Math.cos(best * 0.785) * far;
	}

	private barred(them: Vector3): boolean {
		return !!this.land.walls?.(this.at, them);
	}

	/** Where to head for `goal` from here: straight at it, or along a way round what stands between. */
	private steer(goal: Spot, dt: number): Spot {
		const { round } = this.land;
		if (this.land.clear(this.at, goal)) {
			round?.drop();
			return goal;
		}
		round?.look(this.at, goal, dt);
		const way = round?.way;
		if (!way?.length) return goal;
		while (way.length > 1 && Math.hypot(way[0].x - this.at.x, way[0].z - this.at.z) < 0.4) way.shift();
		for (let i = way.length - 1; i > 0; i--) if (this.land.clear(this.at, way[i])) return way[i];
		return way[0];
	}

	/** Somewhere with room on the way to `goal`, not too far to look for a way. */
	private leg(goal: Spot): Spot {
		const far = Math.hypot(goal.x - this.at.x, goal.z - this.at.z);
		for (let leg = LEG; leg > 6; leg -= 3) {
			const to = toward(this.at, goal, leg);
			if (leg < far && (this.land.clearance?.(to) ?? 9) > 1) return to;
		}
		return goal;
	}

	/** Somewhere near its den to stroll to. */
	private stroll(): { x: number; z: number } | null {
		for (let i = 0; i < 8; i++) {
			const [a, r] = [this.random() * Math.PI * 2, Math.sqrt(this.random()) * behavior.wander_radius];
			const to = { x: this.den.x + Math.sin(a) * r, z: this.den.z + Math.cos(a) * r };
			if (this.land.clear(this.at, to)) return to;
		}
		return null;
	}

	/** One frame of one that the zone moves. */
	follow(dt: number, { x, z, yaw, left, does, begun, pace }: Led): void {
		this.t += dt;
		this.health = left * stats.hp;
		[this.at.x, this.at.z] = [x, z];
		this.figure.rotation.y = yaw;
		if (begun !== this.begun) {
			// One that lay dead before it was seen does not fall again.
			const lay = this.begun === null && does === 'die';
			this.begun = begun;
			this.fallen = does === 'die' ? true : null;
			this.begin(does);
			if (does === 'shaken') this.play('GetHitFront', { once: true, fade: 0.08 });
			if (lay) this.play('Death', { once: true, fade: 0, from: 1 });
		}
		if (does === 'rest' && this.over && this.playing === this.clips.get('GoToRest')) this.play('Rest', { fade: 0.2 });
		if (does === 'walk' || does === 'home') this.clips.get('Walk')!.timeScale = Math.max(0.3, pace / STRIDES.Walk);
		if (does === 'hunt') this.runs(pace);
		this.pose(dt);
	}

	/** Runs as fast as it goes, or stands and snarls. */
	private runs(speed: number): void {
		if (speed < 1.2) this.play('IdleAggressive', { fade: 0.2 });
		else this.play('Run', { fade: 0.2 });
		this.clips.get('Run')!.timeScale = Math.min(1.8, Math.max(0.6, speed / STRIDES.Run));
	}

	protected pose(dt: number): void {
		for (const [bone, was] of this.bent) bone.quaternion.copy(was);
		this.bent.clear();
		this.settle();
		this.mixer.update(dt);
		if (this.lying) return this.sprawl();
		this.figure.updateMatrixWorld(true);
		for (const l of this.limbs) l.follow();
	}

	/** Whether it is down, so that all of it is laid on the ground. */
	protected get lying(): boolean {
		return !!this.fallen;
	}

	/** Lays a dead one along the ground it fell on, the more so the further down it is. */
	private sprawl(): void {
		const { at, figure, limbs } = this;
		const { ground } = this.land;
		const follows = () => {
			figure.updateMatrixWorld(true);
			for (const l of limbs) l.follow();
		};
		const down = Math.min(1, this.playing!.time / this.playing!.getClip().duration);
		const k = down * down * (3 - 2 * down);
		const trunk = limbs.filter((l) => /chest|belly/.test(l.name));
		follows();
		const middle = trunk.reduce((n, l) => n.add(l.a).add(l.b), new Vector3()).divideScalar(trunk.length * 2);
		const { ahead, aside } = lay(ground, middle, this.yaw);
		const flat = Math.hypot(1, ahead, aside);
		figure.rotation.x = mix(figure.rotation.x, -Math.atan(ahead), k);
		figure.rotation.z = Math.asin(aside / flat) * k;
		follows();
		const sunk = (p: Vector3, r: number) => ground(p.x, p.z) + r * CLEARS - p.y;
		at.y += Math.max(...trunk.flatMap((l) => [sunk(l.a, l.r), sunk(l.b, l.r)])) * k;
		follows();
		for (const [name, on, sinks] of BENDS) {
			const limb = limbs.find((l) => l.name === name);
			if (!limb) continue;
			const bone = figure.getObjectByName(on)!;
			const from = bone.getWorldPosition(new Vector3());
			const goes = limb.b.clone().sub(from);
			const far = Math.hypot(goes.x, goes.z);
			const up = sunk(limb.b, limb.r) * k;
			if (far < 0.05 || (up < 0 && !sinks)) continue;
			const turn = new Quaternion().setFromAxisAngle(goes.cross(UP).normalize(), Math.max(-BEND, Math.min(BEND, Math.atan2(up, far))));
			const over = bone.parent!.getWorldQuaternion(new Quaternion());
			this.bent.set(bone, bone.quaternion.clone());
			bone.quaternion.premultiply(over.clone().invert().multiply(turn).multiply(over));
		}
		follows();
	}

	/** One frame, with those it could go for where they stand. */
	update(dt: number, prey: readonly Prey[]): Bite | null {
		this.t += dt;
		this.rest -= dt;
		let bite: Bite | null = null;
		const apart = (p: Prey) => Math.hypot(p.at.x - this.at.x, p.at.z - this.at.z);
		const draws = (p: Prey) => apart(p) * (p.guards && apart(p) < DRAWN ? DRAWS : 1);
		const low = ({ at }: Prey) => Math.abs(at.y - this.land.ground(at.x, at.z)) < HIGH;
		// Whoever it can reach comes before one on a floor over it.
		const last = (p: Prey) => !(low(p) && apart(p) <= LOSES);
		const nearest = prey.reduce<Prey | null>((best, p) => (!best || (last(p) === last(best) ? draws(p) < draws(best) : last(best)) ? p : best), null);
		const was = prey.find((p) => p.who === this.quarry);
		// It keeps to whom it is after, unless another comes a good deal nearer.
		const on = this.hunting && was && (!nearest || (last(was) === last(nearest) && draws(nearest) > draws(was) - 2.5)) ? was : nearest;
		if (on) this.quarry = on.who;
		const them = on?.at ?? null;
		const far = on ? apart(on) : Infinity;
		const level = !on || low(on);
		this.under = level || !this.hunting ? 0 : this.under + dt;
		const off = Math.hypot(this.at.x - this.den.x, this.at.z - this.den.z);
		if (!this.hunting) this.stood = 0;
		// One driven home does not begin a hunt anew wherever it is struck.
		if (!this.hunting && (this.treks || this.does !== 'home')) this.from = { x: this.at.x, z: this.at.z };
		const astray = Math.min(off, Math.hypot(this.at.x - this.from.x, this.at.z - this.from.z)) > behavior.leash_distance;
		const walk = this.clips.get('Walk')!;
		if (!this.fallen && !this.hunting && (this.does !== 'home' || this.treks) && far < behavior.aggro_range && level) {
			this.roused = true;
			this.begin(far > 6 ? 'howl' : 'hunt');
		}

		if (/idle|walk|rest/.test(this.does) && off > STRAYS) {
			this.begin('home');
			this.treks = true;
		}

		switch (this.does) {
			case 'idle':
				if (this.t < this.until) break;
				this.to = this.random() < 0.15 ? null : this.stroll();
				this.begin(this.to ? 'walk' : 'rest');
				break;
			case 'walk': {
				if (!this.to) break;
				this.face(this.to, TURNS.walk, dt);
				this.go(WALKS, dt);
				walk.timeScale = WALKS / STRIDES.Walk;
				if (Math.hypot(this.to.x - this.at.x, this.to.z - this.at.z) < 0.8 || this.stuck > 1.5) {
					this.begin('idle');
					this.until = IDLES[0] + this.random() * (IDLES[1] - IDLES[0]);
				}
				break;
			}
			case 'rest':
				if (this.playing === this.clips.get('GoToRest') && this.over) this.play('Rest', { fade: 0.2 });
				if (this.t > 14 + this.random() * 10 && this.playing === this.clips.get('Rest')) this.play('RestToGoBackUp', { once: true, fade: 0.2 });
				if (this.playing === this.clips.get('RestToGoBackUp') && this.over) this.begin('idle');
				break;
			case 'howl':
				if (them) {
					this.face(them, TURNS.walk, dt);
					// By the end of its howl it knows the way.
					this.steer(them, dt);
				}
				if (this.over) this.begin('hunt');
				break;
			case 'hunt': {
				if (!them || far > LOSES || astray || this.under > TIRES) {
					this.treks &&= !astray;
					this.begin('home');
					break;
				}
				const waits = this.rest > 0;
				// While it waits its turn it keeps its own place about them, and closes in for the bite.
				const a = Math.atan2(this.at.x - them.x, this.at.z - them.z);
				const ring = waits ? { x: them.x + Math.sin(a + 0.4 * Math.sign(round(this.place - a) || 1)) * RING, z: them.z + Math.cos(a + 0.4 * Math.sign(round(this.place - a) || 1)) * RING } : them;
				const goes = this.steer(ring, dt);
				const close = !waits && far < BITES;
				this.peers = close ? this.peers - dt : 0;
				if (close && this.peers <= 0) [this.peers, this.walled] = [LOOKS, this.barred(them)];
				const reaches = close && !this.walled;
				// Its way may lead aside of whom it already reaches.
				const off = this.face(reaches ? them : goes, TURNS.run, dt);
				const stands = this.stood < WAITS && !!this.land.round?.seeks && !this.land.round.way;
				this.stood = stands ? this.stood + dt : WAITS;
				const toward = Math.abs(round(Math.atan2(them.x - this.at.x, them.z - this.at.z) - this.yaw));
				if (reaches && toward < 0.6) this.begin('bite');
				else if (!waits && !stands && far > LEAPS[0] && far < LEAPS[1] && toward < 0.25 && this.random() < dt * 1.5 && !this.barred(them)) this.begin('leap');
				else {
					const near = Math.hypot(ring.x - this.at.x, ring.z - this.at.z);
					const speed = stands ? 0 : waits ? Math.min(RUNS * 0.6, near * 2) : reaches ? 0 : RUNS * Math.max(0.3, 1 - Math.abs(off) / 2);
					this.go(speed, dt);
					this.runs(speed);
				}
				break;
			}
			case 'bite':
			case 'leap': {
				const leap = this.does === 'leap';
				const k = this.playing!.time / this.playing!.getClip().duration;
				const [from, to] = SNAP[this.does];
				if (leap && k < to) this.go(LUNGE / (this.playing!.getClip().duration * to), dt);
				else if (them && k < from) this.face(them, TURNS.run, dt);
				if (!this.bit && k >= from && k <= to && them) {
					const way = new Vector3(them.x - this.at.x, 0, them.z - this.at.z);
					const toward = way.clone().normalize().dot(this.ahead);
					if (Math.abs(them.y - this.at.y) < HIGH && way.length() < BITES + 0.35 && toward > 0.5) {
						this.bit = true;
						this.settle();
						if (!this.barred(them)) bite = { harm: stats.attack * (leap ? 1.8 : 1.3), way: this.ahead, leap, who: on!.who };
					}
				}
				if (this.over) {
					this.rest = BREATHES[0] + this.random() * (BREATHES[1] - BREATHES[0]);
					this.begin('hunt');
				}
				break;
			}
			case 'shaken':
				if (this.t > SHAKEN && (this.over || this.t > 0.67)) this.begin('hunt');
				break;
			case 'home':
				this.face(this.steer(this.leg(this.den), dt), TURNS.walk, dt);
				this.go(WALKS * 1.6, dt);
				walk.timeScale = (WALKS * 1.6) / STRIDES.Walk;
				if (Math.hypot(this.den.x - this.at.x, this.den.z - this.at.z) < 2 || this.stuck > 3) {
					this.health = stats.hp;
					this.roused = this.treks = false;
					this.begin('idle');
					this.until = IDLES[0];
				}
				break;
		}
		this.pose(dt);
		return bite;
	}

	/** Stands it on the ground, leaning with the slope under it. */
	private settle(): void {
		const { x, z } = this.at;
		const { ground } = this.land;
		const [ax, az] = [Math.sin(this.yaw) * 0.8, Math.cos(this.yaw) * 0.8];
		const [front, back] = [ground(x + ax, z + az), ground(x - ax, z - az)];
		this.at.y = Math.max(ground(x, z), (front + back) / 2);
		this.figure.rotation.x = -Math.atan2(front - back, 1.6);
		this.figure.rotation.z = 0;
	}

	/** Lets go of its bones, as they lie, for another to move. */
	yields(): void {
		this.mixer.stopAllAction();
		this.mixer.uncacheRoot(this.figure);
	}

	dispose(): void {
		this.mixer.stopAllAction();
		this.blood.dispose();
		this.figure.removeFromParent();
	}
}

/** How one that hunts is met: at its side, at arm's length. */
export const quarry = ({ at }: Pick<Wolf, 'at'>): Prize => ({ low: true, near: (from) => at.clone().add(new Vector3(from.x - at.x, 0, from.z - at.z).clampLength(0, 0.45)) });
