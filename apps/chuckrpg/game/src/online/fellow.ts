import { Mesh, Vector3, type BufferGeometry, type Object3D, type Scene, type ShaderMaterial, type SkinnedMesh } from 'three';
import { shown } from '../belongings';
import { Longbow, quiver } from '../bow';
import { HELD, SMALL, type Glow } from '../brands';
import { BLOW, SHOT } from '../fray';
import { GIRTH, NOCKED, type Foe } from '../foe';
import { Bulk, Enemy, In, here, type Game } from '../game';
import { Haul, poseOf } from '../haul';
import { RISEN, bodyAt, heard, pall } from '../risen';
import { addComponent, addEntity, removeEntity } from 'bitecs';
import { PACE, STRIDES, type Gait } from '../horse';
import { RELAXES } from '../moves';
import { BOW, SWORD, TORCH, kind, slot, type Ref } from '../pack';
import { surface } from '../psx';
import { gait } from '../ride';
import { HORSE } from '../systems/crowd';
import { casts } from '../shadow';
import { Flown, STRING, isKite } from '../kite';
import { CLEAN, grip, isShield, made, shield, socket, type ShieldRef } from '../shield';
import { Rod } from '../staff';
import { WAND, WANDS, isStaff } from '../staves';
import { COMES, LANDS } from '../swing';
import { arm, muster, yields, type Made } from '../systems/foes';
import type { Loan } from '../systems/horses';
import { tip } from '../systems/rival';
import { top } from '../roofs';
import { ground } from '../valley';
import { BACK, HARD, LEAVES, STANDS, STRIKES } from '../legs';
import { LONG as ROLLS, much, toward, type Dodge } from '../roll';
import { EYE, GRAVITY, LEAP } from '../walker';
import { ACTS } from './acts';
import { Caster, spellOf } from './caster';
import { spelldb } from '../rows';
import type { Seen, Track } from './track';
import { HZ } from './zone';

/** How far ahead what they look at is taken to be, in metres. */
const LOOKS = 4;
/** How far off what they shoot at is taken to be, and how weakly they shoot at least, 0 to 1. */
const AIMS = 40;
const WEAK = 0.35;
/** Below how fast they stand, in metres a second. */
const STILL = 0.15;
/** How far a rider's hips are over the bone of the horse's back, and how far apart its feet are along it, in metres. */
const SADDLE = 0.27;
const LONG = 0.95;
/** How long one gait takes to become another, in seconds. */
const BLENDS = 0.35;

/** What is seen of someone: whose body it is, what it has lost, and what it wears and holds. */
export interface Shape {
	kind: string;
	gone: number;
	worn: string[];
	held: string;
}

/** How long one is off the floor before it is a fall and not a step down, in seconds, how fast up it is a jump, in metres a second, and how long a jump is in the air. */
const DROPS = 0.08;
const JUMPS = 1;
const FLIGHT = (2 * LEAP) / GRAVITY;

/** How far along each thing they do is at its most, from when until when, and when it is over, in seconds. */
const DOES: Record<number, [most: number, until: number, over: number]> = { [ACTS.kick]: [0.31, 0.4, 0.78], [ACTS.cast]: [0.28, 0.45, 0.7], [ACTS.reach]: [0.25, 0.4, 0.7], [ACTS.roll]: [0, 0, ROLLS] };
/** Where the hand goes for that, ahead and up from the floor, in metres. */
const HANDS: Record<number, [ahead: number, up: number]> = { [ACTS.cast]: [1.2, 1.45], [ACTS.reach]: [0.8, 1.1] };
const ease = (t: number) => t * t * (3 - 2 * t);
/** Where over their hand a spell gathers, in metres. */
const PALM = { ahead: 0.08, up: 0.14 };
/** Where a staff is held out to cast with, ahead and up from the floor, in metres, as it is raised and as it is thrust, and how long it takes from the one to the other, in seconds. */
const LIFTED = { raised: [0.75, 1.35], thrust: [1.2, 1.3], takes: 0.09 } as const;
/** How hard they are shoved by what hurts them. */
const HURTS = 0.5;

let slung: BufferGeometry | null = null;
const shields = new Map<ShieldRef, Mesh>();

/** A shield for someone's arm. All of a kind are one shape. */
function borne({ walls }: Game, ref: ShieldRef): Mesh {
	let mesh = shields.get(ref);
	if (!mesh) {
		const { paint } = made(ref);
		const look = () => surface({ map: walls, wrought: CLEAN });
		const painted = look();
		if (paint) painted.uniforms.uTint.value.setRGB(...paint);
		shields.set(ref, (mesh = new Mesh(shield(ref), paint ? [look(), painted] : painted)));
	}
	return casts(mesh.clone());
}

/** How long after a blow an ally still watches who they fight, in seconds, and how much higher eyes are in a saddle, in metres. */
const FOUGHT = 2;
const MOUNTED = 0.75;

/** Another player's body, or that of one who goes with them, moved as the zone tells. */
export class Fellow {
	readonly at: Vector3;
	private readonly foe: Foe;
	private readonly made: Made;
	private y = 0;
	private blows: number | null = null;
	/** How far through a blow they are, 0 to 1. */
	private blow = 1;
	private loan: { of: Loan; yaw: number; playing: Gait } | null = null;
	private rides = 0;
	private shots: number | null = null;
	/** How far through letting go of an arrow they are, and how far they had drawn it, 0 to 1. */
	private looses = 1;
	private drew = 0;
	private readonly back: Mesh | null = null;
	private worn: string[] = [];
	/** Their staff or wand. */
	private rod: Rod | null = null;
	private torch: Object3D | null = null;
	private kite: Flown | null = null;
	/** How far their hand is drawn back to tug at it. */
	private pulls = 0;
	private readonly glow: Glow = { at: new Vector3(), lit: 1, yields: true };
	/** What they do, and for how long they have, in seconds. */
	private does = { act: 0, t: Infinity };
	/** The roll they are in, and the way it goes, once it is seen which that is. */
	private rolls: { kind: Dodge; yaw: number } | null = null;
	private acts: number | null = null;
	private hurts: number | null = null;
	/** Whether they are up again after a fall, which takes a body made anew. */
	risen = false;
	/** How long they have been off the floor, in seconds. */
	private aloft = 0;
	/** Whether they jumped, the height they last stood at and were seen at, how fast they last fell, and how long since they came down hard. */
	private jumped = false;
	private stood = 0;
	private high = 0;
	private falls = 0;
	private landed = Infinity;
	/** Whether their sword was away when last seen. */
	private away = true;
	/** Its part of the world's room, unless a body there already has one. */
	private e: number | null = null;
	/** How long since they last fought or did anything with their hands, in seconds. */
	private fought = Infinity;
	/** What they conjure, once they have. */
	private casts: Caster | null = null;
	/** How far round that has their body, in radians. */
	private turned = 0;
	/** How they are dragged up from where they lay, if they were raised in sight. */
	private haul: Haul | null = null;

	constructor(
		private readonly game: Game,
		private readonly scene: Pick<Scene, 'add'>,
		of: string,
		readonly name: string,
		seen: Seen,
		look: Shape,
		/** Has an arrow leave their bow, from one point toward another. */
		private readonly flies: (from: Vector3, to: Vector3, pull: number) => void,
		/** Whether a player looks out of their eyes, and not one who goes with them. */
		private readonly plays = true,
		/** A body there is already, which keeps what it wears and holds. */
		private readonly lent?: Made,
	) {
		const dead = heard(look.kind);
		const kind = dead?.kind ?? look.kind;
		const face = dead && dead.face !== null ? game.looks.get(`stranger ${dead.face}`) : undefined;
		this.made = lent ?? muster(game, { id: `fellow ${of}`, kind: kind in game.kinds ? (kind as Foe['kind']) : 'bandit', at: seen, yaw: seen.yaw, gone: look.gone }, 'ally', [], ...(face ? [face] : []));
		const { foe, outline } = this.made;
		if (dead) {
			pall(foe, dead.face);
			const body = bodyAt(game, seen);
			if (body !== null) {
				this.haul = new Haul(foe.figure, poseOf(Enemy[body].figure));
				yields(game, body);
				game.claims.push(body);
			}
		}
		this.foe = foe;
		this.at = foe.at;
		// The zone has seen to the walls already.
		foe.level = { collide: () => {}, ground: () => this.y, struck: () => null };
		this.y = this.stood = this.high = seen.y;
		if (lent) return;
		this.e = addEntity(game.ecs);
		for (const part of [Bulk, In]) addComponent(game.ecs, this.e, part);
		In[this.e] = here(game);
		this.stands();
		foe.limber();
		scene.add(foe.figure, outline);
		foe.sling((this.back = casts(new Mesh((slung ??= quiver()), game.arrows.mesh.material))), 0);
		this.hold(look.held);
		this.dress(look);
	}

	/** Takes up room, in the saddle as much as their horse, where only the zone can move them. */
	private stands(): void {
		if (this.e === null) return;
		const { at, loan, plays } = this;
		Bulk[this.e] = { at: at.clone(), weight: 1e6, ...(loan ? { r: HORSE.r, long: HORSE.long, yaw: loan.yaw } : { r: GIRTH, gives: plays }) };
	}

	private leaves(): void {
		if (this.e === null) return;
		removeEntity(this.game.ecs, this.e);
		delete Bulk[this.e];
		delete In[this.e];
		this.e = null;
	}

	/** `held` may be nothing, or whatever another page sent. */
	hold(held: string): void {
		const { foe, game } = this;
		foe.release()?.mesh.removeFromParent();
		this.rod?.dispose();
		this.rod = null;
		if (foe.bow) foe.disarm();
		if (this.back) this.back.visible = held === BOW;
		if (held === BOW) {
			const bow = new Longbow(game.arrows.mesh.material as ShaderMaterial);
			casts(bow.mesh);
			foe.string(bow, game.hands.left.grip.matrix);
		} else if (isStaff(held)) {
			this.rod = new Rod(held, game.arrows.mesh.material as ShaderMaterial);
			casts(this.rod.wood);
			foe.hold({ mesh: this.rod.group, pole: held !== WAND }, game.bearing.held);
		} else if (kind(held) && slot(held) === SWORD) arm(game, foe, held as Ref);
		this.bear();
	}

	dress({ worn }: Shape): void {
		const { body, foe } = this.made;
		const on = this.game.figures.clothe(body.body, shown(worn), foe.blood, body.look);
		body.dress(on.worn, on.covers);
		this.worn = worn;
		this.bear();
		const ref = worn.find(isKite);
		if (ref === this.kite?.ref) return;
		this.kite?.dispose();
		this.kite = ref ? new Flown(ref, this.game.arrows.mesh.material) : null;
		if (this.kite) this.scene.add(this.kite.group);
	}

	/** Puts their shield on their arm, and their torch in that hand or in the shield. */
	private bear(): void {
		const { foe, game, worn } = this;
		const ref = worn.find(isShield);
		const arm = ref ? borne(game, ref) : null;
		foe.strap(arm, ref && grip(ref));
		this.torch?.removeFromParent();
		this.torch = foe.brand = null;
		// A bow takes both hands.
		if (!worn.includes(TORCH) || foe.bow) return;
		this.torch = game.brands.figure();
		this.torch.children[1].scale.setScalar(SMALL);
		if (arm) {
			arm.add(this.torch);
			this.torch.position.copy(socket(ref!));
			return;
		}
		foe.carry({ mesh: this.torch, torch: true }, game.bearing.held);
		this.torch.translateY(HELD * this.torch.scale.y);
	}

	/** `eyes` are whose they may look into. */
	update(dt: number, { seen, vx, vz }: ReturnType<Track['at']>, eyes: readonly Vector3[]): void {
		const { foe } = this;
		this.haul?.rest();
		foe.figure.rotation.y -= this.turned;
		this.turned = 0;
		if (seen.dead || foe.fallen) {
			this.risen = !seen.dead;
			if (this.loan) this.alight();
			this.leaves();
			foe.die(new Vector3(-Math.sin(seen.yaw), 0, -Math.cos(seen.yaw)));
			foe.update(dt, foe.whom(eyes));
			return this.conjure(dt, seen, true);
		}
		const way = new Vector3(vx, 0, vz).multiplyScalar(HZ);
		const pace = way.length();
		this.y = seen.y;
		foe.at.set(seen.x, seen.y, seen.z);
		if (!this.lent) foe.stow(seen.sheathed || seen.riding);
		// One tick of it is a player who was put somewhere, not a rider.
		this.rides = seen.riding ? this.rides + dt : 0;
		if (this.rides > 0.15) this.ride(dt, seen, way, pace);
		else {
			if (this.loan) this.alight();
			this.walk(dt, seen, way, pace);
			if (seen.guarding) foe.ward();
			this.act(dt, seen, way);
		}
		this.stands();
		this.leap(dt, seen, pace);
		this.shoot(dt, seen);
		this.fought = this.blow < 1 || this.looses < 1 || seen.drawn > 0 || seen.guarding || (this.does.act !== ACTS.kick && this.does.act !== ACTS.roll && this.does.t < (DOES[this.does.act]?.[2] ?? 0)) || seen.sheathed !== this.away ? 0 : this.fought + dt;
		this.away = seen.sheathed;
		// Only a player's own aim is known: where an ally's body is turned says nothing of who they look at.
		foe.glances = !this.plays && this.fought > FOUGHT;
		this.pulls += ((seen.tugs ? 1 : 0) - this.pulls) * (1 - Math.exp(-dt * 9));
		if (this.kite) foe.flies(this.kite.at, this.pulls);
		const turned = this.casts?.turned ?? 0;
		// The sword held straight out.
		if (turned) foe.raise(LANDS, 0, 0.5);
		foe.update(dt, foe.whom(eyes));
		this.haul?.bend(dt);
		if (this.haul?.done) this.haul = null;
		if (this.kite) this.fly(this.kite, dt, seen);
		this.conjure(dt, seen);
		if (turned) foe.figure.rotation.y += this.turned = turned;
	}

	/** Whether what they cast is cast from what is in their right hand. */
	private rods({ spell, sheathed }: Pick<Seen, 'spell' | 'sheathed'>): boolean {
		return !!this.rod && !sheathed && (this.rod.ref !== WAND || spell === spelldb[WANDS].key);
	}

	private conjure(dt: number, seen: Seen, dead = false): void {
		this.rod?.update(dt, !dead && this.rods(seen) ? spellOf(seen.spell) : null, this.rods(seen) ? seen.drawn : 0);
		if (!this.casts && ((!seen.minion && (!seen.spell || seen.drawn <= 0)) || dead)) return;
		this.casts ??= new Caster(this.game, this.scene);
		const { rod } = this;
		const tip = !dead && rod && this.rods(seen) ? rod.tip() : null;
		const palm = dead ? null : (tip ?? this.foe.figure.getObjectByName('hand_l')!.getWorldPosition(new Vector3()));
		if (palm && !tip) palm.add(new Vector3(Math.sin(seen.yaw) * PALM.ahead, PALM.up, Math.cos(seen.yaw) * PALM.ahead));
		this.casts.update(dt, performance.now() / 1000, seen, palm);
	}

	/** The light of what they conjure, if there is any. */
	get shines(): Glow | null {
		return this.casts?.glow ?? null;
	}

	private fly(kite: Flown, dt: number, { string, tugs }: Seen): void {
		[kite.string, kite.tugs] = [string || STRING, tugs];
		const { camera } = this.game.stage;
		const hand = this.foe.figure.getObjectByName('hand_l')!.getWorldPosition(new Vector3());
		kite.update(dt, performance.now() / 1000, hand, this.game.wind.blows, ground(kite.at), camera.position, false, top);
	}

	/** Kicks, casts, reaches out and flinches when they do. */
	private act(dt: number, { x, y, z, yaw, act, acts, drawn, hurts, sheathed, spell }: Seen, way: Vector3): void {
		const { does, foe } = this;
		if (this.hurts !== null && hurts !== this.hurts) foe.hit(new Vector3(-Math.sin(yaw), 0, -Math.cos(yaw)), HURTS);
		if (this.acts !== null && acts !== this.acts) {
			if (act === ACTS.mine) this.blow = 0;
			Object.assign(does, { act, t: 0 });
			this.rolls = null;
		}
		[this.acts, this.hurts] = [acts, hurts];
		does.t += dt;
		const [most, until, over] = DOES[does.act] ?? [0, 0, 0];
		// The hand stays out while a spell gathers over it.
		if (does.act === ACTS.cast && spell && drawn > 0) does.t = Math.min(does.t, until);
		if (does.t >= over) return;
		if (does.act === ACTS.roll) return this.tumble(yaw, way);
		const much = ease(does.t < most ? does.t / most : does.t < until ? 1 : 1 - (does.t - until) / (over - until));
		// They face what they do it to.
		foe.face(new Vector3(x + Math.sin(yaw) * LOOKS, y, z + Math.cos(yaw) * LOOKS));
		if (does.act === ACTS.kick) return foe.boot(much);
		if (does.act === ACTS.cast && this.rods({ spell, sheathed })) {
			const thrust = this.rod!.ref === WAND ? 1 : spell && drawn > 0 ? 0 : ease(Math.min(1, Math.max(0, does.t - most) / LIFTED.takes));
			const [ahead, up] = LIFTED.raised.map((v, i) => v + (LIFTED.thrust[i] - v) * thrust);
			return foe.brandish(new Vector3(x + Math.sin(yaw) * ahead - Math.cos(yaw) * 0.15, y + up, z + Math.cos(yaw) * ahead + Math.sin(yaw) * 0.15), much, thrust);
		}
		const [ahead, up] = HANDS[does.act];
		foe.grab(new Vector3(x + Math.sin(yaw) * ahead, y + up, z + Math.cos(yaw) * ahead), much);
	}

	/** Jumps, falls and lands with the clips their own legs do, as far through them as the zone has them. */
	private leap(dt: number, { air, y }: Seen, pace: number): void {
		const { foe } = this;
		const { clip } = this.game.figures;
		const rise = dt ? (y - this.high) / dt : 0;
		this.high = y;
		if (!air || this.loan) {
			if (this.aloft) this.landed = this.falls > HARD && !this.loan ? 0 : Infinity;
			if (!this.aloft && Math.abs(rise) < JUMPS) this.stood = y;
			this.aloft = 0;
			this.landed += dt;
		} else {
			if (!this.aloft) {
				this.jumped = rise > JUMPS;
				// They leave the floor between two snapshots.
				this.aloft = this.jumped ? Math.min(0.1, Math.max(0, y - this.stood) / LEAP) : 0;
			}
			this.aloft += dt;
			this.landed = Infinity;
			this.falls = Math.max(0, -rise);
		}
		if (this.does.act === ACTS.roll && this.does.t < ROLLS) return;
		// A blow has the body, and only their legs are drawn up.
		if (this.blow < 1) return void (this.aloft > DROPS && foe.leap());
		if (this.aloft && this.jumped && this.aloft < FLIGHT) foe.perform(clip('jump'), LEAVES + (BACK - LEAVES) * (this.aloft / FLIGHT), Math.min(1, this.aloft / DROPS));
		else if (this.aloft > DROPS) foe.perform(clip('fall'), this.aloft % clip('fall').duration, Math.min(1, this.aloft / DROPS - 1));
		else if (!this.aloft && this.landed < STANDS - STRIKES && pace < STILL) foe.perform(clip('land'), STRIKES + this.landed, 1);
	}

	/** Rolls or leaps the way they go. */
	private tumble(yaw: number, way: Vector3): void {
		const { does, foe, game } = this;
		if (!this.rolls) {
			const goes = way.lengthSq() > 0.01 ? Math.atan2(way.x, way.z) : yaw + Math.PI;
			this.rolls = { kind: toward(goes - yaw), yaw: goes };
		}
		const { kind } = this.rolls;
		foe.figure.rotation.y = kind === 'roll' ? this.rolls.yaw : yaw;
		foe.perform(game.figures.clip(kind), does.t, much(does.t), true);
	}

	/** Draws the bow as far as they have, and lets go when they do. */
	private shoot(dt: number, { x, y, z, yaw, pitch, shots, drawn: much, spell }: Seen): void {
		const { foe } = this;
		const drawn = spell ? 0 : much;
		const goes = this.shots !== null && shots !== this.shots;
		this.shots = shots;
		if (!foe.bow && !foe.hexes) return;
		if (goes) {
			const from = foe.bow ? foe.bow.mesh.getWorldPosition(new Vector3()) : tip(foe);
			const to = new Vector3(Math.sin(yaw) * Math.cos(pitch), Math.sin(pitch), Math.cos(yaw) * Math.cos(pitch)).multiplyScalar(AIMS).add(new Vector3(x, y + EYE, z));
			if (foe.hexes) this.game.spears?.throws(from, to);
			else this.flies(from.addScaledVector(to.clone().sub(from).normalize(), 0.3), to, Math.min(1, Math.max(WEAK, this.drew * 2 - 1)));
			[this.looses, this.drew] = [LANDS, 0];
		}
		if (drawn > 0 && !goes) {
			[this.looses, this.drew] = [1, drawn];
			foe.shoot(drawn < 0.5 ? drawn * 2 * NOCKED : NOCKED + (drawn * 2 - 1) * (COMES - NOCKED));
		} else if (this.looses < 1) {
			foe.shoot(this.looses);
			this.looses += dt / SHOT;
		}
	}

	private walk(dt: number, { yaw, pitch, blows, step, sheathed, drawn }: Seen, way: Vector3, pace: number): void {
		const { foe } = this;
		const goes = pace > STILL;
		if (goes) way.divideScalar(pace);
		foe.walk(goes ? way : null, pace);
		const ahead = new Vector3(Math.sin(yaw), Math.tan(pitch), Math.cos(yaw));
		// Their own hands hang by then too.
		const ready = !sheathed && !(this.plays && this.fought > RELAXES);
		// Facing something they stand on guard, which one who is not ready does only to go sideways.
		if (ready || drawn > 0 || this.looses < 1 || (goes && way.x * ahead.x + way.z * ahead.z < 0.8)) foe.face(ahead.multiplyScalar(LOOKS).add(foe.at));
		else if (!goes) foe.figure.rotation.y = yaw;
		if (this.blows !== null && blows !== this.blows) this.blow = 0;
		this.blows = blows;
		if (this.blow < 1) foe.raise(this.blow, step, 0.5);
		this.blow = Math.min(1, this.blow + dt / BLOW);
	}

	private ride(dt: number, seen: Seen, way: Vector3, pace: number): void {
		const { x, z, yaw, blows } = seen;
		const { foe, game } = this;
		if (!this.loan) {
			const of = game.loans?.();
			// The horses are not there yet.
			if (!of) return this.walk(dt, seen, way, pace);
			this.scene.add(of.root);
			of.acts.Idle.play();
			this.loan = { of, yaw, playing: 'Idle' };
			foe.astride(game.figures.clip('saddle'), game.figures.clip('mount'));
		}
		const { loan } = this;
		this.blows = blows;
		const { root, acts, mixer, back, stirrups } = loan.of;
		if (pace > 0.5) {
			const off = Math.atan2(way.x, way.z) - loan.yaw;
			loan.yaw += Math.atan2(Math.sin(off), Math.cos(off)) * (1 - Math.exp(-dt * 8));
		}
		const goes = gait(pace);
		if (goes !== loan.playing) {
			acts[loan.playing].crossFadeTo(acts[goes].reset().play(), BLENDS, false);
			loan.playing = goes;
		}
		if (goes in STRIDES) acts[goes].timeScale = Math.max(0.6, Math.min(1.7, (pace || PACE[goes]) / STRIDES[goes as keyof typeof STRIDES]));
		mixer.update(dt);
		const [fx, fz] = [Math.sin(loan.yaw) * LONG, Math.cos(loan.yaw) * LONG];
		const [front, rear] = [ground({ x: x + fx, z: z + fz }), ground({ x: x - fx, z: z - fz })];
		root.position.set(x, (front + rear) / 2 - 0.02, z);
		root.rotation.set(-Math.atan2(front - rear, LONG * 2), loan.yaw, 0, 'YXZ');
		root.updateMatrixWorld(true);
		const hips = back.getWorldPosition(new Vector3());
		hips.y += SADDLE;
		foe.seat = { hips, yaw: loan.yaw, much: 1, feet: [stirrups[0].getWorldPosition(new Vector3()), stirrups[1].getWorldPosition(new Vector3())], horse: root };
	}

	/** The light of their torch, if one burns. */
	get fire(): Glow | null {
		if (!this.torch || !this.foe.figure.visible) return null;
		this.torch.getWorldPosition(this.glow.at).y += 0.12;
		return this.glow;
	}

	private alight(): void {
		this.loan?.of.free();
		this.loan = this.foe.seat = null;
	}

	get eyes(): Vector3 {
		return this.foe.at.clone().setY(this.foe.at.y + EYE + (this.loan ? MOUNTED : 0));
	}

	set visible(is: boolean) {
		this.foe.figure.visible = is;
		if (this.loan) this.loan.of.root.visible = is;
	}

	/** Where their name goes, over their head. */
	get over(): Vector3 {
		return this.foe.middle.setY(this.foe.at.y + (this.loan ? 1.75 : 2));
	}

	dispose(): void {
		RISEN.delete(this.foe);
		this.leaves();
		this.alight();
		this.kite?.dispose();
		this.casts?.dispose();
		this.rod?.dispose();
		this.made.body.dispose();
		this.foe.dispose();
		(this.made.outline as SkinnedMesh).removeFromParent();
	}
}
