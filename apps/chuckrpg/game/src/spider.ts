import { type AnimationAction, type AnimationClip, AnimationMixer, LoopOnce, LoopRepeat, type Object3D, Vector3 } from 'three';
import { Coat } from './blood';
import type { Spot } from './dungeon';
import { Blend } from './blend';
import { suffers } from './hurts';
import { Limb, type Plan } from './limbs';
import { npcdb } from './rows';
import { Seams, type Blow } from './sever';
import type { Target } from './target';

const { abilities, stats } = npcdb['cave-spider'];

/** Nothing comes off it. */
export const SEAMS = new Seams([]);

/** Its bones have no names but numbers: 25 is its body, and each leg has the two after it. */
const PLANS: Plan[] = [
	{ name: 'chest', from: 'Bone25', to: 'Bone13', past: 1, r: 0.13, health: 8 },
	...([['l', 'Bone05', 'Bone11'], ['r', 'Bone20', 'Bone14']] as const).flatMap(([s, fore, hind]) => [
		{ name: `fore_${s}`, from: 'Bone25', to: fore, past: 0.7, r: 0.05, health: 4 },
		{ name: `hind_${s}`, from: 'Bone25', to: hind, past: 0.7, r: 0.05, health: 4 },
	]),
];
/** What a full sword blow takes of its health, and how much of that counts on a leg. */
const BLOW = 4;
const LEGS = 0.6;

/** How near someone has to come for it to be after them, on the floor and from where it hangs over them, and how far off it lets them go, in metres. */
export const NOTICES = 6.5;
export const DROPS = 1.9;
export const LOSES = 13;
/** How long it looks for one it does not see, in seconds. */
const LOOKS = 4;
/** How fast it goes on its own and after someone, and how fast its feet go back in each clip, in metres a second. */
export const SPEED = { walk: 0.5, run: 2.9 };
const GAIT = { walk: 0.25, run: 0.79 };
/** Its legs would only flicker any faster. */
const QUICKEST = 2.6;
const TURNS = 9;
const FALLS = 14;
/** How near it comes to bite, how far its bite goes, when in it that lands and how long it waits for the next, in metres and seconds. */
const NEARS = 0.85;
export const BITES = { far: 1.25, at: 0.4, long: 0.95, again: [0.5, 1.2] } as const;
/** How long it rears before it comes on, and is put off by a blow, in seconds, and how fast a blow sends it. */
const REARS = 0.75;
const REELS = 0.35;
const SHOVED = 2.4;
const SPENT = 6;
const RESTS = [2, 8] as const;
const ROAMS = 3;
/** Venom, by its row: what it takes in all and for how long it works, in seconds. */
const LASTS = 6;
export const VENOM = { much: abilities[0].damage / LASTS, left: LASTS };
export const BITE: number = stats.attack;

export type Does = 'lurk' | 'drop' | 'rest' | 'roam' | 'rear' | 'hunt' | 'bite' | 'reel' | 'die';
export interface Land {
	ground(x: number, z: number): number;
	/** Where it can get to from a place that way in a straight line, at most so far. */
	reach(from: Spot & { y: number }, way: number, far: number): Spot & { y: number };
	/** Where a short step that way takes it, along whatever it brushes. */
	step(from: Spot & { y: number }, way: number, far: number): Spot & { y: number };
	/** Where to go next to get from one place to another, or null. */
	toward(from: Vector3, to: Vector3): Spot | null;
	/** Whether nothing is between a place and someone, and whether at most bars are. */
	clear(from: Vector3, to: Vector3): boolean;
	sees(from: Vector3, to: Vector3): boolean;
}

const between = ([least, most]: readonly [number, number], random: () => number) => least + (most - least) * random();
const wrap = (a: number) => Math.atan2(Math.sin(a), Math.cos(a));

/** A cave spider: it waits on the floor or hangs from the ceiling, comes down on whoever walks under it, and bites. */
export class Spider implements Target {
	readonly kind = 'cave-spider';
	readonly size = 0.5;
	readonly post = false;
	readonly bleeds = true;
	readonly gone = 0;
	readonly at: Vector3;
	readonly limbs: Limb[];
	hits = 0;
	health: number = stats.hp;
	fallen: true | null = null;
	/** Whether the cold holds it: where it hangs or stands, or on the floor once it is done falling. */
	frozen = false;
	does: Does = 'rest';
	/** How long it has done it, in seconds. */
	t = 0;
	/** How far it hangs upside down, 0 to 1. */
	private over = 0;
	private yaw: number;
	private waits: number;
	private speed = 0;
	private drop = 0;
	private unseen = 0;
	private bit = false;
	private woken = false;
	private to: Spot | null = null;
	private readonly thrown = new Vector3();
	private readonly mixer: AnimationMixer;
	private readonly clips = new Map<string, AnimationAction>();
	private playing: AnimationAction | null = null;
	private readonly blend: Blend;

	/** `roof` is how high the ceiling is that it hangs from, if it does. */
	constructor(
		readonly figure: Object3D,
		clips: AnimationClip[],
		private readonly land: Land,
		readonly roof: number | null = null,
		private readonly random: () => number = Math.random,
		readonly blood = new Coat(),
	) {
		figure.rotation.order = 'YXZ';
		this.at = figure.position;
		this.yaw = random() * Math.PI * 2;
		this.waits = between(RESTS, random);
		this.mixer = new AnimationMixer(figure);
		for (const c of clips) this.clips.set(c.name, this.mixer.clipAction(c));
		const bone = (name: string) => figure.getObjectByName(name)!;
		this.limbs = PLANS.map((p) => new Limb(p, bone(p.from), bone(p.to)));
		this.blend = new Blend(figure);
		if (roof !== null) [this.does, this.over, this.at.y] = ['lurk', 1, roof];
		this.play('idle', { fade: 0 });
		this.pose(0);
	}

	get middle(): Vector3 {
		return this.at.clone().setY(this.at.y + 0.13 * (1 - 2 * this.over));
	}

	get left(): number {
		return this.fallen ? 0 : this.health / stats.hp;
	}

	/** Whether it is upside down yet. */
	get hangs(): boolean {
		return this.over > 0;
	}

	/** Whether it is after someone. */
	get hunting(): boolean {
		return !this.fallen && !/lurk|rest|roam/.test(this.does);
	}

	hit(way: Vector3, force = 1): void {
		this.hits++;
		this.woken = true;
		if (this.fallen || this.over || this.drop) return;
		this.thrown.set(way.x, 0, way.z).normalize().multiplyScalar(SHOVED * Math.min(2, force));
		// How long it was to rest is not how long until it bites.
		if (!this.hunting) this.waits = 0;
		this.begin('reel');
	}

	cut(limb: Limb, harm: number): Blow {
		const was = limb.health;
		limb.health = Math.max(0, was - harm);
		this.woken = true;
		if (!this.fallen) {
			const takes = harm * BLOW * (limb.name === 'chest' ? 1 : LEGS);
			suffers(this, takes, limb.follow().a.clone().lerp(limb.b, 0.5));
			this.health = Math.max(0, this.health - takes);
			if (!this.health) {
				this.fallen = true;
				this.begin('die');
			} else if (!limb.health) limb.health = limb.most;
		}
		return harm < was ? 'holds' : 'limp';
	}

	lose(): void {}

	private play(name: string, { fade = 0.15, once = false, speed = 1 } = {}): void {
		const next = this.clips.get(name)!;
		if (this.playing === next && !once) return;
		if (this.playing !== next) this.playing?.stop();
		this.blend.cut(fade);
		next.reset().setLoop(once ? LoopOnce : LoopRepeat, Infinity);
		next.clampWhenFinished = once;
		next.timeScale = speed;
		next.play();
		this.playing = next;
	}

	private begin(does: Does): void {
		[this.does, this.t] = [does, 0];
		if (does === 'rest') [this.to, this.speed, this.waits] = [null, 0, between(RESTS, this.random)];
		if (does === 'rest' || does === 'reel') this.play('idle');
		if (does === 'rear' || does === 'drop') this.waits = 0;
		if (does === 'rear') this.play('rear', { once: true, speed: 1.6 });
		else if (does === 'bite') {
			this.bit = false;
			this.play('bite', { once: true, speed: 1.35 });
		} else if (does === 'die') this.play('die', { once: true, speed: 1.8, fade: 0.08 });
	}

	/** Goes toward a place, and gives how far off it is. */
	private walk(dt: number, to: Spot, pace: number): number {
		const { at } = this;
		const [dx, dz] = [to.x - at.x, to.z - at.z];
		const off = wrap(Math.atan2(dx, dz) - this.yaw);
		this.yaw += off * (1 - Math.exp(-dt * TURNS));
		this.speed += (pace * Math.max(0, Math.cos(off)) - this.speed) * (1 - Math.exp(-dt * 8));
		const far = Math.hypot(dx, dz);
		this.goes(Math.atan2(dx, dz), Math.min(far, this.speed * dt));
		const gait = this.speed > 1 ? 'run' : 'walk';
		this.play(gait);
		this.playing!.timeScale = Math.min(QUICKEST, Math.max(0.5, this.speed / GAIT[gait]));
		return far;
	}

	private goes(way: number, far: number): void {
		if (far < 1e-5) return;
		const { x, y, z } = this.land.step(this.at, way, far);
		this.at.set(x, y, z);
	}

	private pose(dt: number): void {
		this.figure.rotation.set(0, this.yaw, Math.PI * this.over);
		this.blend.clears();
		this.mixer.update(dt);
		this.blend.eases(dt);
	}

	/** Moves it on, with `prey` at their feet if there is anyone to be after. Gives which way it bites them, on the frame that it does. */
	update(dt: number, prey: Vector3 | null): Vector3 | null {
		if (this.frozen && !this.fallen && !this.drop) {
			this.thrown.set(0, 0, 0);
			return null;
		}
		this.t += dt;
		const { at, land } = this;
		let bite: Vector3 | null = null;
		const far = prey ? Math.hypot(prey.x - at.x, prey.z - at.z) : Infinity;
		// It is not after someone on another shelf or up a flight of steps.
		const near = (most: number) => prey !== null && far < most && (this.over > 0 || Math.abs(prey.y - at.y) < 1.2);
		const finds = (most: number) => near(most) && land.sees(this.middle, prey!);
		if (this.thrown.lengthSq() > 1e-3) {
			this.goes(Math.atan2(this.thrown.x, this.thrown.z), this.thrown.length() * dt);
			this.thrown.multiplyScalar(Math.exp(-dt * SPENT));
		}
		if (this.drop || ((this.fallen || this.does === 'drop') && this.over)) {
			this.drop += FALLS * dt;
			at.y -= this.drop * dt;
			this.over = Math.max(0, this.over - dt * 5);
			const floor = land.ground(at.x, at.z);
			if (at.y <= floor) {
				[at.y, this.over, this.drop] = [floor, 0, 0];
				if (!this.fallen) this.begin(prey ? 'hunt' : 'rest');
			}
		} else if (this.does === 'lurk') {
			if (this.woken || finds(DROPS)) this.begin('drop');
		} else if (this.does === 'rest' || this.does === 'roam') {
			if (prey && (this.woken || finds(NOTICES))) this.begin('rear');
			else if (this.does === 'rest' && this.t > this.waits) {
				this.to = land.reach(at, this.random() * Math.PI * 2, ROAMS * (0.3 + this.random()));
				this.begin('roam');
			} else if (this.does === 'roam' && (this.walk(dt, this.to!, SPEED.walk) < 0.05 || this.t > ROAMS * 4)) this.begin('rest');
		} else if (this.does === 'rear' || this.does === 'reel') {
			if (prey && this.does === 'rear') this.yaw += wrap(Math.atan2(prey.x - at.x, prey.z - at.z) - this.yaw) * (1 - Math.exp(-dt * TURNS));
			if (this.t > (this.does === 'rear' ? REARS : REELS)) this.begin('hunt');
		} else if (this.does === 'hunt') {
			this.waits -= dt;
			this.unseen = finds(LOSES) ? 0 : this.unseen + dt;
			if (!prey || far > LOSES || this.unseen > LOOKS) {
				this.unseen = 0;
				this.begin('rest');
			} else if (near(NEARS)) {
				this.speed = 0;
				this.play('idle');
				this.yaw += wrap(Math.atan2(prey.x - at.x, prey.z - at.z) - this.yaw) * (1 - Math.exp(-dt * TURNS));
				if (this.waits <= 0) this.begin('bite');
			} else {
				const to = land.toward(at, prey);
				if (to) this.walk(dt, to, SPEED.run);
				else this.play('idle');
			}
		} else if (this.does === 'bite') {
			if (!this.bit && this.t >= BITES.at) {
				this.bit = true;
				if (near(BITES.far) && land.clear(this.middle, prey!)) bite = new Vector3(prey!.x - at.x, 0, prey!.z - at.z).normalize();
			}
			if (this.t > BITES.long) {
				this.begin('hunt');
				this.waits = between(BITES.again, this.random);
			}
		}
		this.woken &&= !prey || this.does === 'lurk';
		if (!this.over && !this.drop) at.y = land.ground(at.x, at.z);
		this.pose(dt);
		return bite;
	}

	dispose(): void {
		this.mixer.stopAllAction();
		this.figure.removeFromParent();
		this.blood.dispose();
	}
}
