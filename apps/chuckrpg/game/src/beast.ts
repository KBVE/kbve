import { suffers } from './hurts';
import { AnimationMixer, LoopOnce, LoopRepeat, Object3D, Quaternion, Vector3, type AnimationAction, type AnimationClip } from 'three';
import { Coat } from './blood';
import { Limb, type Plan } from './limbs';
import { bend } from './ragdoll';
import { npcdb } from './rows';
import { Seams, type Blow, type Cut } from './sever';
import type { Target } from './target';
import type { Hall } from './props';

const { stats } = npcdb['bone-triceratops'];

/** The brow horns have no bones: where each starts and ends, in the skull's own. */
const HORNS = {
	horn_l: { from: [0.4, 0.21, 0.36], tip: [0.91, 0.75, 0.43], wide: 0.17 },
	horn_r: { from: [0.45, 0.21, -0.13], tip: [0.93, 0.8, -0.38], wide: 0.17 },
} satisfies Record<string, NonNullable<Cut['part']>>;
type Horn = keyof typeof HORNS;

const horn = (limb: Horn, at: number, r: number): Cut => ({ limb, bone: 'headtop', to: 'headtop_end', part: HORNS[limb], at, slant: 0, r });
const cut = (limb: string, bone: string, to: string, at: number, r: number): Cut => ({ limb, bone, to, at, slant: 0, r });

/** Where it comes apart: its horns and tail at any time, its head and legs once it is down. */
export const SEAMS = new Seams(
	[
		{ ...cut('head', 'neck', 'headtop', 0.1, 0.3), whole: true },
		horn('horn_l', 0.15, 0.07),
		horn('horn_l', 0.5, 0.05),
		horn('horn_r', 0.15, 0.07),
		horn('horn_r', 0.5, 0.05),
		cut('tail', 'Tail', 'Tail008', 0.4, 0.1),
		cut('tail', 'Tail', 'Tail008', 0.8, 0.07),
		cut('whip', 'Tail008', 'Tail017', 0.15, 0.05),
		cut('arm_l', 'handl1', 'handl2', 0.6, 0.09),
		cut('arm_r', 'handr1', 'handr2', 0.6, 0.09),
		cut('thigh_l', 'legl2', 'legl3', 0.5, 0.1),
		cut('thigh_r', 'legr2', 'legr3', 0.5, 0.1),
	],
	[
		{ limbs: ['head', 'horn_l'], end: 'headtop_end' },
		{ limbs: ['head', 'horn_r'], end: 'headtop_end' },
		{ limbs: ['tail', 'whip'], end: 'Tail017' },
		{ limbs: ['arm_l', 'fore_l'], end: 'handl4' },
		{ limbs: ['arm_r', 'fore_r'], end: 'handr4' },
		{ limbs: ['thigh_l', 'shin_l'], end: 'legl032' },
		{ limbs: ['thigh_r', 'shin_r'], end: 'legr4' },
	],
);

const PLANS: Plan[] = [
	{ name: 'head', from: 'headtop', to: 'headtop_end', r: 0.3, health: 8 },
	{ name: 'horn_l', from: 'horn_l', to: 'horn_l_end', r: 0.07, health: 3 },
	{ name: 'horn_r', from: 'horn_r', to: 'horn_r_end', r: 0.07, health: 3 },
	{ name: 'neck', from: 'Bone005', to: 'headtop', r: 0.16, health: 8 },
	{ name: 'chest', from: 'Bone002', to: 'Bone005', r: 0.42, health: 8 },
	{ name: 'belly', from: 'Bone', to: 'Bone002', r: 0.36, health: 8 },
	{ name: 'tail', from: 'Tail', to: 'Tail008', r: 0.17, health: 4 },
	{ name: 'whip', from: 'Tail008', to: 'Tail017', r: 0.08, health: 2 },
	...['l', 'r'].flatMap((s) => [
		{ name: `arm_${s}`, from: `hand${s}1`, to: `hand${s}2`, r: 0.15, health: 5 },
		{ name: `fore_${s}`, from: `hand${s}2`, to: `hand${s}4`, r: 0.13, health: 5 },
		{ name: `thigh_${s}`, from: `leg${s}2`, to: `leg${s}3`, r: 0.15, health: 5 },
		{ name: `shin_${s}`, from: `leg${s}3`, to: s === 'l' ? 'legl032' : 'legr4', past: 0.3, r: 0.12, health: 5 },
	]),
];

const LEG = /arm|fore|thigh|shin/;
/** What comes off it while it still stands. */
const LOOSE = /horn|tail|whip/;
/** What a full sword blow takes of its health, and how much of that counts by where it lands. */
const BLOW = 4;
const WORTH: [RegExp, number][] = [[/head/, 1.4], [/horn|tail|whip/, 0.5], [LEG, 0.7]];

/** From its middle to its nose and to the end of its tail, how near a wall either comes, and half its width, in metres. */
const NOSE = 2.4;
const TAIL = -2.3;
const CLEAR = 0.35;
const WIDE = 0.95;
/** What others come up against: a line down its back, between these, this wide. */
const BACK = [-1.1, 1.7];
const THICK = 0.5;
/** How high a bone on the floor may be and still be stepped over. */
const STEPPED = 0.75;

/** How near wakes it, in metres, and how long it stands with nobody about, in seconds. */
export const WAKES = 8.5;
const BORED = 14;
const PACE = stats.speed * 0.5;
const CHARGE = 7.4;
const TURNS = 1.15;
/** How fast its feet go back in the walk clip, in metres a second. */
const STRIDE = 0.58;
/** From how far it charges, how far past whoever it charged it goes on, and how long until it may again, in seconds. */
const FAR = 4.6;
const PAST = 3.5;
const AGAIN = 8;

/** How long each thing it does takes, in seconds, where a clip does not say. */
const TOSS = { wind: 0.55, up: 0.72, done: 1.25 };
const SWEEP = { wind: 0.4, round: 0.95, done: 1.3 };
const BRACE = 1.05;
const REELS = 2.6;
const KNEELS = 1.7;
const ROUND = 2.7;

export type Does = 'sleep' | 'rise' | 'roar' | 'hunt' | 'toss' | 'sweep' | 'brace' | 'charge' | 'reel' | 'kneel' | 'settle' | 'die';
export type How = 'toss' | 'sweep' | 'charge';
/** An ally, the player, or by any other name another player. */
export type Who = number | string;
/** What it does by the number it is told of by; the last is the sweep the other way round. */
export const DOES: readonly Does[] = ['sleep', 'rise', 'roar', 'hunt', 'toss', 'sweep', 'brace', 'charge', 'reel', 'kneel', 'settle', 'die', 'sweep'];
/** One that another page moves: where it is, how fast it goes in metres a second, how many things it has begun and the last of them. */
export interface Led {
	x: number;
	z: number;
	yaw: number;
	speed: number;
	began: number;
	step: number;
}

/** What it did this frame. */
export type Deed = { on: Who; how: How; way: Vector3; harm: number } | { crash: Vector3; way: Vector3 };

/** What is remembered of one nobody is near. */
export interface Left {
	at?: { x: number; z: number };
	yaw: number;
	gone: number;
	health: number;
	dead: boolean;
	/** The triangles of the bones knocked out of it. */
	shed?: readonly number[];
}

const UP = new Vector3(0, 1, 0);
const round = (a: number) => Math.atan2(Math.sin(a), Math.cos(a));
const ease = (t: number) => {
	const k = Math.min(1, Math.max(0, t));
	return k * k * (3 - 2 * k);
};

/** A bone turned further than its clip has it, and how the clip has it. */
interface Added {
	bone: Object3D;
	share: number;
	own: Quaternion;
}

/** The old bones in a great hall. They keep their own rig and clips; only the nod of the head and the swing of the tail are added. */
export class Beast implements Target {
	readonly kind = 'bone-triceratops';
	readonly size = 3.4;
	readonly post = false;
	readonly bleeds = false;
	readonly at: Vector3;
	gone = 0;
	hits = 0;
	limbs: Limb[];
	health: number = stats.hp;
	fallen: true | null = null;
	does: Does = 'sleep';
	/** How long it has done it, in seconds, and how many things it has begun. */
	t = 0;
	began = 0;
	/** Told of all that lands on it here: how much of its health it takes, all it has lost, which way it goes and whether it is put off what it does. */
	told: ((harm: number, gone: number, way: Vector3, dazes: number) => void) | null = null;
	private readonly struck = new Vector3();
	private follows = false;
	private readonly mixer: AnimationMixer;
	private readonly clips = new Map<string, AnimationAction>();
	private playing: AnimationAction | null = null;
	private readonly bones: { neck: Added[]; tail: Added[] };
	/** How far its head is down and its tail round, in radians, and a spring that blows set off. */
	private nod = 0;
	private bends = 0;
	private jar = 0;
	private jars = 0;
	private prey: Who | null = null;
	private readonly met = new Set<Who>();
	private speed = 0;
	private from = 0;
	private turns = 1;
	private rest = 0;
	/** How long until it may charge again, in seconds. */
	private winded = 0;
	private alone = 0;
	private woken = false;

	constructor(
		readonly figure: Object3D,
		clips: AnimationClip[],
		private readonly hall: Pick<Hall, 'lo' | 'hi'>,
		readonly blood = new Coat(),
	) {
		this.at = figure.position;
		this.mixer = new AnimationMixer(figure);
		for (const c of clips) this.clips.set(c.name, this.mixer.clipAction(c));
		const bone = (name: string) => figure.getObjectByName(name)!;
		for (const [name, { from, tip }] of Object.entries(HORNS))
			[name, `${name}_end`].forEach((n, i) => {
				const o = new Object3D();
				o.name = n;
				o.position.fromArray(i ? tip : from);
				bone('headtop').add(o);
			});
		this.limbs = PLANS.map((p) => new Limb(p, bone(p.from), bone(p.to)));
		const added = (...all: [string, number][]) => all.map(([name, share]) => ({ bone: bone(name), share, own: bone(name).quaternion.clone() }));
		this.bones = {
			neck: added(['Bone005', 0.3], ['neck', 0.35], ['headtop', 0.35]),
			tail: added(['Tail', 0.3], ['Tail001', 0.3], ['Tail010', 0.4]),
		};
		this.play('IdleGround', { fade: 0 });
		this.mixer.update(0);
	}

	/** Goes on from how it was left. */
	resume({ at, yaw, gone, health, dead }: Left): void {
		if (at) this.at.set(at.x, 0, at.z);
		this.figure.rotation.y = yaw;
		this.health = health;
		this.without(gone);
		if (!dead) return;
		this.fallen = true;
		this.begin('die');
		const fall = this.clips.get('Fall')!;
		fall.time = fall.getClip().duration;
		this.t = fall.time;
	}

	leave(): Left {
		return { at: { x: this.at.x, z: this.at.z }, yaw: this.yaw, gone: this.gone, health: this.health, dead: this.fallen !== null };
	}

	get yaw(): number {
		return this.figure.rotation.y;
	}

	get ahead(): Vector3 {
		return new Vector3(Math.sin(this.yaw), 0, Math.cos(this.yaw));
	}

	get middle(): Vector3 {
		return this.at.clone().setY(this.low ? 0.6 : 1.3);
	}

	private get low(): boolean {
		return this.does === 'sleep' || this.does === 'die' || this.does === 'kneel';
	}

	get left(): number {
		return this.fallen ? 0 : this.health / stats.hp;
	}

	/** Whether it is up and after someone. */
	get awake(): boolean {
		return !this.fallen && this.does !== 'sleep' && this.does !== 'settle';
	}

	/** Whether it is in the middle of something that may land. */
	get busy(): boolean {
		return /toss|sweep|brace|charge/.test(this.does);
	}

	/** What it does, by its place in `DOES`. */
	get step(): number {
		return this.does === 'sweep' && this.turns < 0 ? DOES.length - 1 : DOES.indexOf(this.does);
	}

	/** Is as hurt as it is told that it is. */
	heed(health: number, dead: boolean): void {
		// Blows add up, so the least there was is what there is, until it has rested.
		this.health = this.awake ? Math.min(this.health, health) : health;
		if (!dead || this.fallen) return;
		this.fallen = true;
		this.begin('die');
	}

	/** Lies still where another page has it, as hurt as it is told that it is: what woke it was seen to there. */
	lies(health: number): void {
		[this.health, this.woken] = [health, false];
	}

	/** Goes down on its knees, if it stands. */
	kneels(): void {
		if (this.awake && this.does !== 'rise' && this.does !== 'kneel') this.begin('kneel');
	}

	/** The nearest of its side to `from`, on the floor. */
	near(from: { x: number; z: number }): Vector3 {
		const ahead = this.ahead;
		const along = (from.x - this.at.x) * ahead.x + (from.z - this.at.z) * ahead.z;
		const on = this.at.clone().addScaledVector(ahead, Math.min(BACK[1], Math.max(BACK[0], along)));
		const out = new Vector3(from.x - on.x, 0, from.z - on.z);
		return on.addScaledVector(out.normalize(), Math.min(THICK, Math.hypot(from.x - on.x, from.z - on.z)));
	}

	/** Its bones that nobody walks through. Once it has fallen the low ones are stepped over, or it could shut someone in a corner. */
	get bars(): Limb[] {
		return this.limbs.filter((l) => !this.fallen || Math.max(l.a.y, l.b.y) + l.r > STEPPED);
	}

	/** Moves someone standing at `at`, `r` wide, out of its bones. */
	shoulder(at: { x: number; y: number; z: number }, r: number): void {
		for (const l of this.bars) {
			const way = l.b.clone().sub(l.a);
			const flat = way.x ** 2 + way.z ** 2;
			const k = flat > 1e-6 ? Math.min(1, Math.max(0, ((at.x - l.a.x) * way.x + (at.z - l.a.z) * way.z) / flat)) : 0.5;
			const y = l.a.y + way.y * k;
			if (y - l.r > at.y + 1.7 || y + l.r < at.y) continue;
			const [x, z] = [at.x - l.a.x - way.x * k, at.z - l.a.z - way.z * k];
			const far = Math.hypot(x, z);
			const gap = l.r + r;
			if (far >= gap || far < 1e-6) continue;
			at.x += (x / far) * (gap - far);
			at.z += (z / far) * (gap - far);
		}
	}

	hit(way: Vector3, force = 1): void {
		this.hits++;
		this.woken = true;
		this.struck.copy(way);
		if (!this.fallen) this.jars += (way.dot(this.ahead) > 0 ? 1 : -1) * 1.6 * Math.min(2, force);
	}

	cut(limb: Limb, harm: number): Blow {
		const was = limb.health;
		limb.health = Math.max(0, was - harm);
		this.woken = true;
		if (!this.fallen) {
			const takes = harm * BLOW * (WORTH.find(([name]) => name.test(limb.name))?.[1] ?? 1);
			const folds = Number(LEG.test(limb.name) && !limb.health);
			suffers(this, takes, limb.follow().a.clone().lerp(limb.b, 0.5));
			this.health = Math.max(0, this.health - takes);
			this.told?.(takes, this.gone, this.struck, folds);
			if (!this.health) {
				this.fallen = true;
				this.begin('die');
			} else if (LEG.test(limb.name) && !limb.health) {
				limb.health = limb.most;
				if (!this.follows) this.kneels();
				return 'limp';
			}
		}
		if (harm < was) return 'holds';
		return (this.fallen || LOOSE.test(limb.name)) && SEAMS.of(limb.name).length && (was <= 0 || harm >= 1) ? 'off' : 'limp';
	}

	lose(n: number): void {
		this.without(SEAMS.without(this.gone, n));
		const stump = this.limbs.find((l) => l.name === SEAMS.cuts[n].limb);
		if (stump) stump.health = 1;
		this.told?.(0, this.gone, new Vector3(), 0);
	}

	private without(gone: number): void {
		this.gone = gone;
		this.limbs = this.limbs.filter((l) => !SEAMS.lost(gone, l.name) && !(/fore|shin/.test(l.name) && SEAMS.lost(gone, l.name.replace('fore', 'arm').replace('shin', 'thigh'))));
		for (const l of this.limbs) l.left = SEAMS.left(gone, l.name);
	}

	private has(limb: string): boolean {
		return this.limbs.some((l) => l.name === limb && l.left === 1);
	}

	/** How hard it hits, by how much of what it hits with is left. */
	private harm(how: How): number {
		const horns = (['horn_l', 'horn_r'] as const).filter((h) => this.has(h)).length;
		return stats.attack * { toss: 0.5 + horns * 0.25, sweep: 0.7, charge: 0.9 + horns * 0.25 }[how];
	}

	private play(name: string, { fade = 0.3, from = 0, speed = 1, once = false } = {}): void {
		const next = this.clips.get(name)!;
		const was = this.playing;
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
		const standing = this.playing === this.clips.get('Walk');
		[this.does, this.t] = [does, 0];
		this.began++;
		this.met.clear();
		if (does === 'sleep') this.play('IdleGround', { fade: 0.5 });
		else if (does === 'rise') this.play('RiseUp', { once: true, speed: 1.35, fade: 0.25 });
		else if (does === 'roar') this.play('Roar', { once: true, speed: 1.9, from: 0.1 });
		else if (does === 'kneel') this.play('RiseUp', { once: true, speed: 0.12, from: 0.5, fade: 0.22 });
		else if (does === 'settle') this.play('Fall', { once: true, speed: 1.2, from: 0.5 });
		else if (does === 'die') this.play('Fall', { once: true, speed: 1.25, from: 0.58, fade: 0.25 });
		else if (!standing) this.play('Walk', { fade: 0.35 });
	}

	private get over(): boolean {
		const { time, timeScale } = this.playing!;
		return timeScale > 0 && time >= this.playing!.getClip().duration - 1e-3;
	}

	/** Stands again after a blow. */
	private ends(rest: number): void {
		[this.rest, this.does, this.t] = [rest, 'hunt', 0];
		this.began++;
	}

	/** Is where another page has it, and does what it does there. */
	private follow({ x, z, yaw, began, step }: Led, deeds: Deed[]): void {
		[this.at.x, this.at.z] = [x, z];
		this.figure.rotation.y = yaw;
		if (began === this.began) return;
		const was = this.does;
		this.turns = step === DOES.length - 1 ? -1 : 1;
		this.begin(DOES[step]);
		this.began = began;
		if (was === 'charge') {
			[this.rest, this.winded] = [0.5, AGAIN];
			if (this.does === 'reel') this.crash(deeds);
		}
	}

	/** Goes on by itself from where another page had it. */
	private takes(): void {
		if (this.does === 'sweep') this.from = this.yaw - this.turns * ROUND * this.swept(this.t);
		if (this.does === 'charge') [this.from, this.speed] = [0, CHARGE];
	}

	/** How much of its sweep it has gone round. It winds up the other way, so that it can be seen coming. */
	private swept(t: number): number {
		const { wind, round: end } = SWEEP;
		return t < wind ? -0.12 * ease(t / wind) : -0.12 + 1.12 * ease((t - wind) / (end - wind));
	}

	private crash(deeds: Deed[]): void {
		deeds.push({ crash: this.at.clone().addScaledVector(this.ahead, NOSE).setY(1.2), way: this.ahead.negate() });
		this.jars -= 5;
	}

	/** One frame: `others` are those it can see and get at; `led` is how another page moves it, if one does. */
	update(dt: number, others: ReadonlyMap<Who, Vector3>, led: Led | null = null): Deed[] {
		const deeds: Deed[] = [];
		const faced = this.yaw;
		if (this.follows && !led) this.takes();
		this.follows = led !== null;
		if (led && !this.fallen) this.follow(led, deeds);
		const next = (does: Does) => {
			if (!led) this.begin(does);
		};
		this.t += dt;
		this.rest -= dt;
		this.winded -= dt;
		const walk = this.clips.get('Walk')!;
		let stride = 0;
		let [nod, bends, quick] = [0, 0, 7];
		const { t } = this;
		const prey = this.choose(others);
		const to = prey ? prey.clone().sub(this.at).setY(0) : null;
		const off = to ? round(Math.atan2(to.x, to.z) - this.yaw) : 0;
		const turn = (rate: number) => {
			if (led) return 0;
			const by = Math.min(rate * dt, Math.max(-rate * dt, off));
			this.figure.rotation.y += by;
			return by;
		};
		this.alone = others.size ? 0 : this.alone + dt;

		switch (this.does) {
			case 'sleep':
				if (this.woken || [...others.values()].some((o) => Math.hypot(o.x - this.at.x, o.z - this.at.z) < WAKES)) next('rise');
				break;
			case 'rise':
				if (this.over) next('roar');
				break;
			case 'roar':
				turn(0.7);
				if (this.over) next('hunt');
				break;
			case 'kneel':
				if (t > KNEELS) this.playing!.timeScale = 1.4;
				if (this.over) next('hunt');
				break;
			case 'settle':
				// Lying down is its only rest; what came off stays off.
				if (!this.over || led) break;
				this.health = stats.hp;
				this.woken = false;
				this.begin('sleep');
				break;
			case 'hunt': {
				if (led) {
					stride = Math.max(led.speed, dt ? (Math.abs(round(this.yaw - faced)) / dt) * 0.9 : 0);
					break;
				}
				if (!to) {
					if (this.alone > BORED) this.begin('settle');
					break;
				}
				const far = to.length();
				if (far < 3.7 && Math.abs(off) < 0.4 && this.rest <= 0) this.begin('toss');
				else if (far < 3.2 && Math.abs(off) > 1.5 && this.rest <= 0 && this.has('tail')) {
					this.turns = Math.sign(off) || 1;
					this.from = this.yaw;
					this.begin('sweep');
				} else if (far > FAR && Math.abs(off) < 0.5 && this.winded <= 0) this.begin('brace');
				else {
					const by = turn(TURNS);
					const go = far > 2.9 && Math.abs(off) < 1.2 ? PACE * (1 - Math.abs(off) * 0.5) : 0;
					this.at.addScaledVector(this.ahead, go * dt);
					stride = Math.max(go, dt ? (Math.abs(by) / dt) * 0.9 : 0);
				}
				break;
			}
			case 'toss': {
				const { wind, up, done } = TOSS;
				if (t < wind * 0.8) turn(0.9);
				nod = t < wind ? 0.5 * ease(t / wind) : -0.75 * (1 - ease((t - up) / (done - up)));
				quick = t < wind ? 9 : 24;
				if (t >= wind && t < up + 0.1) this.gore(others, 'toss', 1.3, 3.3, deeds);
				if (t > done && !led) this.ends(0.9);
				break;
			}
			case 'sweep': {
				const { wind, round: end, done } = SWEEP;
				if (!led) this.figure.rotation.y = this.from + this.turns * ROUND * this.swept(t);
				bends = this.turns * (t < wind ? 0.5 : t < end ? -0.9 : 0);
				quick = 12;
				stride = t > wind && t < end ? 2.5 : 0.5;
				if (t > wind && t < end) this.lash(others, deeds);
				if (t > done && !led) this.ends(0.8);
				break;
			}
			case 'brace':
				nod = 0.42;
				if (t < BRACE * 0.75) turn(1.6);
				// One foot scrapes the floor.
				stride = 0.5 + 0.5 * Math.sin(t * 14);
				this.speed = 0;
				if (t > BRACE && !led) {
					this.begin('charge');
					this.from = to ? to.length() : 12;
				}
				break;
			case 'charge': {
				nod = 0.42;
				if (led) {
					stride = led.speed * 0.75;
					this.gore(others, 'charge', 0.2, 2.8, deeds);
					break;
				}
				this.speed = Math.min(CHARGE, this.speed + 16 * dt);
				if (Math.abs(off) < 0.8) turn(0.12);
				this.at.addScaledVector(this.ahead, this.speed * dt);
				this.from -= this.speed * dt;
				stride = this.speed * 0.75;
				this.gore(others, 'charge', 0.2, 2.8, deeds);
				if (this.outside(this.at.clone().addScaledVector(this.ahead, NOSE)).length() > 0) {
					this.crash(deeds);
					this.begin('reel');
				} else if (this.from < -PAST) this.begin('hunt');
				if (this.does !== 'charge') [this.rest, this.winded] = [0.5, AGAIN];
				break;
			}
			case 'reel':
				nod = 0.3 + 0.12 * Math.sin(t * 5);
				if (t > REELS) next('hunt');
				break;
		}
		if (this.playing === walk) walk.timeScale = stride / STRIDE;
		if (!this.fallen && !this.low && !led) this.keep();

		// A clip that stands still sets nothing, so what was added has to be taken off again.
		const all = [...this.bones.neck, ...this.bones.tail];
		for (const { bone, own } of all) bone.quaternion.copy(own);
		this.mixer.update(dt);
		for (const { bone, own } of all) own.copy(bone.quaternion);
		this.nod += (nod - this.nod) * (1 - Math.exp(-dt * quick));
		this.bends += (bends - this.bends) * (1 - Math.exp(-dt * quick));
		this.jars += (-60 * this.jar - 9 * this.jars) * dt;
		this.jar += this.jars * dt;
		const left = new Vector3(1, 0, 0).applyQuaternion(this.figure.quaternion);
		this.figure.updateMatrixWorld(true);
		const add = (chain: Added[], about: Vector3, much: number) => {
			if (Math.abs(much) > 1e-4) for (const { bone, share } of chain) bend(bone, new Quaternion().setFromAxisAngle(about, much * share));
		};
		add(this.bones.neck, left, this.nod + (this.fallen ? 0 : this.jar));
		add(this.bones.tail, UP, this.bends);
		this.figure.updateMatrixWorld(true);
		for (const l of this.limbs) l.follow();
		return deeds;
	}

	/** Players before others, unless another is much nearer. */
	private choose(others: ReadonlyMap<Who, Vector3>): Vector3 | null {
		let [best, least] = [null as Who | null, Infinity];
		for (const [who, at] of others) {
			const far = Math.hypot(at.x - this.at.x, at.z - this.at.z) - (typeof who === 'string' ? 2 : 0) - (who === this.prey ? 1 : 0);
			if (far < least) [best, least] = [who, far];
		}
		// No player hides behind others from its charge.
		const far = (at: Vector3) => Math.hypot(at.x - this.at.x, at.z - this.at.z);
		const [player] = [...others].filter(([who]) => typeof who === 'string').sort(([, a], [, b]) => far(a) - far(b));
		if (player && this.does === 'hunt' && this.winded <= 0 && this.rest <= 0 && far(player[1]) > FAR) best = player[0];
		// Once it has put its head down it goes for whoever that was for.
		if (!(this.prey !== null && others.has(this.prey) && /toss|brace|charge/.test(this.does))) this.prey = best;
		return this.prey === null ? null : others.get(this.prey)!;
	}

	/** Where `at` is from its middle: ahead, and to its left. */
	private own(at: Vector3): [number, number] {
		const [x, z, a] = [at.x - this.at.x, at.z - this.at.z, this.ahead];
		return [x * a.x + z * a.z, x * a.z - z * a.x];
	}

	private gore(others: ReadonlyMap<Who, Vector3>, how: How, from: number, to: number, deeds: Deed[]): void {
		for (const [on, at] of others) {
			const [far, aside] = this.own(at);
			if (this.met.has(on) || far < from || far > to || Math.abs(aside) > WIDE) continue;
			this.met.add(on);
			const { ahead } = this;
			deeds.push({ on, how, harm: this.harm(how), way: ahead.clone().addScaledVector(new Vector3(ahead.z, 0, -ahead.x), Math.sign(aside) * 0.5).normalize() });
		}
	}

	private lash(others: ReadonlyMap<Who, Vector3>, deeds: Deed[]): void {
		for (const [on, at] of others) {
			const to = at.clone().sub(this.at).setY(0);
			const far = to.length();
			if (this.met.has(on) || far > 3.2 || Math.abs(round(Math.atan2(to.x, to.z) - this.yaw - Math.PI)) > 0.5) continue;
			this.met.add(on);
			const out = to.normalize();
			deeds.push({ on, how: 'sweep', harm: this.harm('sweep'), way: new Vector3(out.z, 0, -out.x).multiplyScalar(this.turns).add(out).normalize() });
		}
	}

	/** The way back in for what is past the walls. */
	private outside({ x, z }: { x: number; z: number }): Vector3 {
		const { lo, hi } = this.hall;
		const back = (v: number, a: number, b: number) => Math.max(0, a + CLEAR - v) - Math.max(0, v - b + CLEAR);
		return new Vector3(back(x, lo.x, hi.x), 0, back(z, lo.z, hi.z));
	}

	/** Holds both ends of it inside the hall. */
	private keep(): void {
		for (const end of [NOSE, TAIL]) this.at.add(this.outside(this.at.clone().addScaledVector(this.ahead, end)));
	}

	dispose(): void {
		this.mixer.stopAllAction();
		this.blood.dispose();
		this.figure.removeFromParent();
	}
}
