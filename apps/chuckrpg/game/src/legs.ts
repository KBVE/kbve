import { AnimationMixer, LoopOnce, Vector3, type AnimationAction, type AnimationClip, type Object3D } from 'three';
import { Kick } from './kick';
import { drawn } from './mount';
import type { Dodge } from './roll';
import { GRAVITY } from './walker';

/** How far behind the eyes the body stands, or looking down would be into its chest. */
const BEHIND = 0.1;
/** How far each clip goes in a second, measured from the planted foot, in metres. */
const STRIDES = { walk: 2.04, jog: 4.09, crouch: 2.21 };
/** How fast they go before the legs jog, and how slow before they walk again, in metres a second. */
const JOGS = 3;
const WALKS = 2.7;
/** The jump clip from when its feet leave the ground to when they are back, in seconds. */
export const LEAVES = 1.03;
export const BACK = 1.92;
/** The land clip from the feet striking to standing up again, in seconds, and how hard a landing must be to show it, in metres a second. */
export const STRIKES = 0.5;
export const STANDS = 1.2;
export const HARD = 2;
/** The pitch above which none of the body is in view. */
const SEEN = -0.3;
/** How far out from the stirrup the knee is sent, beside how far ahead. */
const SPLAYS = 0.9;
/** How far out from ahead a rider's toes turn, and how far up. */
const TOES = 0.3;
const HEELS = 0.25;

/** Where a rider sits, as the horse under them has it: their eyes, the saddle, both stirrups, where the reins are held, and which way and how far it leans. */
export interface Seat {
	eye: Vector3;
	seat: Vector3;
	stirrups: [left: Vector3, right: Vector3];
	reins: [left: Vector3, right: Vector3];
	/** How far they are settled in the saddle, holding the reins, 0 to 1, and which hands hold them. */
	held: number;
	grip: 'left' | 'right' | 'both';
	yaw: number;
	lean: number;
	/** Hangs the reins from the bit to `ends`, where the hands hold them once they are posed. */
	hang?: (ends: [Vector3, Vector3]) => void;
	/** While they climb on or off: how far through the mount clip, from feet at `base` facing `yaw`. */
	climb?: { t: number; base: Vector3; yaw: number };
}

/** Where a rider's toes point in the stirrup: ahead and a little out, the heel down. */
export const toes = (ahead: Vector3, out: Vector3) => ahead.clone().addScaledVector(out, TOES).setY(HEELS);

/** The player's own body, for when they look down. */
export class Legs {
	private readonly mixer: AnimationMixer;
	private readonly actions: Record<'idle' | 'walk' | 'jog' | 'fall' | 'jump' | 'land' | 'stoop' | 'crouch' | 'sit' | 'climb' | Dodge, AnimationAction>;
	private jogs = false;
	/** How long is left of the jump or the landing being shown, in seconds. */
	private leaping = 0;
	private landing = 0;
	private aloft = false;
	private readonly arms: Object3D | undefined;
	/** The way the hips turn from the view, toward where they walk. */
	private turn = 0;
	private readonly right: Kick;
	private readonly left: Kick;
	/** Where they sit, while they ride. */
	seat: Seat | null = null;
	/** How far the hips are twisted to the left of the view, in radians. */
	twist = 0;
	/** Whether they are down on their haunches. */
	stoops = false;
	/** The roll or leap they are in, how long it has gone on, how much of it is seen, and the way it has them face, if not the view's. */
	rolls: { kind: Dodge; t: number; much: number; yaw: number | null } | null = null;
	/** Where the right foot is being sent, the way it faces, and how far it has got, 0 to 1. */
	kick: { at: Vector3; ahead: Vector3; out: number } | null = null;

	constructor(
		readonly figure: Object3D,
		clip: (name: string) => AnimationClip,
	) {
		this.mixer = new AnimationMixer(figure);
		this.right = new Kick(figure, 'r');
		this.left = new Kick(figure, 'l');
		const play = (name: string, weight: number) => this.mixer.clipAction(clip(name)).setEffectiveWeight(weight).play();
		this.actions = {
			idle: play('idle', 1), walk: play('walk', 0), jog: play('jog', 0), fall: play('fall', 0), jump: play('jump', 0), land: play('land', 0),
			stoop: play('crouch_idle', 0), crouch: play('crouch_walk', 0), sit: play('sit', 0), climb: play('mount', 0),
			roll: play('roll', 0), leap_back: play('leap_back', 0), leap_left: play('leap_left', 0), leap_right: play('leap_right', 0),
		};
		for (const held of ['climb', 'roll', 'leap_back', 'leap_left', 'leap_right'] as const) this.actions[held].paused = true;
		for (const once of [this.actions.jump, this.actions.land]) once.setLoop(LoopOnce, 1).clampWhenFinished = true;
		this.arms = figure.getObjectByName('arms');
	}

	/** `x`, `z` is the way they go in the view's own axes, -z ahead, in metres a second; `rise` how fast they go up, and `landed` how hard they came down this step. */
	update(dt: number, x: number, z: number, airborne: boolean, rise = 0, landed = 0): void {
		const near = 1 - Math.exp(-dt * 12);
		const back = z > 0.1;
		const speed = Math.hypot(x, z);
		// Slower than this is a shift of weight, not a step.
		const moving = speed > 0.6;
		const climb = this.seat?.climb;
		if (climb) this.actions.climb.time = climb.t * this.actions.climb.getClip().duration;
		if (airborne && !this.aloft && rise > 0) this.leaping = this.start('jump', LEAVES, BACK, (2 * rise) / GRAVITY);
		if (!airborne && this.aloft && landed > HARD) this.landing = this.start('land', STRIKES, STANDS, STANDS - STRIKES);
		this.aloft = airborne;
		[this.leaping, this.landing] = [this.leaping - dt, airborne ? 0 : this.landing - dt];
		this.jogs = !back && moving && speed > (this.jogs ? WALKS : JOGS);
		const going = this.stoops ? (moving ? 'crouch' : 'stoop') : this.jogs ? 'jog' : moving ? 'walk' : 'idle';
		const want = climb ? 'climb' : this.seat ? 'sit' : airborne ? (this.leaping > 0 ? 'jump' : 'fall') : this.landing > 0 && !moving ? 'land' : going;
		// Legs do not cross over backward: walking back is the same walk, played the other way.
		const lean = moving ? Math.atan2(back ? x : -x, Math.abs(z)) : 0;
		this.turn += (Math.max(-1, Math.min(1, lean)) - this.turn) * near;
		this.actions.walk.timeScale = ((back ? -1 : 1) * speed) / STRIDES.walk;
		this.actions.jog.timeScale = speed / STRIDES.jog;
		this.actions.crouch.timeScale = ((back ? -1 : 1) * speed) / STRIDES.crouch;
		for (const [name, action] of Object.entries(this.actions)) action.setEffectiveWeight(action.getEffectiveWeight() + ((name === want ? 1 : 0) - action.getEffectiveWeight()) * near);
		const { rolls } = this;
		if (rolls) {
			for (const action of Object.values(this.actions)) action.setEffectiveWeight(action.getEffectiveWeight() * (1 - rolls.much));
			this.actions[rolls.kind].time = rolls.t;
			this.actions[rolls.kind].setEffectiveWeight(rolls.much);
		}
		this.right.rest();
		this.left.rest();
		this.mixer.update(dt);
		this.right.keep();
		this.left.keep();
	}

	/** Plays `name` once from `from` to `to` over `takes` seconds, and returns how long that is. */
	private start(name: 'jump' | 'land', from: number, to: number, takes: number): number {
		const a = this.actions[name];
		a.reset();
		a.time = from;
		a.timeScale = (to - from) / Math.max(0.1, takes);
		a.setEffectiveWeight(0);
		return takes;
	}

	place(at: { x: number; y: number; z: number }, yaw: number, pitch: number): void {
		const climb = this.seat?.climb;
		this.figure.visible = (pitch < SEEN && this.rolls?.kind !== 'roll') || this.kick !== null || !!climb;
		if (this.arms) this.arms.visible = !!climb;
		if (climb) return this.climbs(this.seat!.seat, climb);
		if (this.seat) return this.sit(this.seat);
		this.figure.position.set(at.x + Math.sin(yaw) * BEHIND, at.y, at.z + Math.cos(yaw) * BEHIND);
		// The character faces +Z and the camera -Z.
		this.figure.rotation.y = (this.rolls ? (this.rolls.yaw ?? yaw) : yaw + this.turn + this.twist) + Math.PI;
		if (this.kick) this.right.to(this.kick.at, this.kick.ahead, this.kick.out);
	}

	/** Stands them at the foot of the climb, facing its way, with their hips drawn up onto `seat` near the top. */
	private climbs(seat: Vector3, { t, base, yaw }: NonNullable<Seat['climb']>): void {
		const f = this.figure;
		f.rotation.set(0, yaw, 0);
		f.position.copy(base);
		f.updateWorldMatrix(true, true);
		const hips = f.getObjectByName('pelvis')!.getWorldPosition(new Vector3());
		f.position.addScaledVector(seat.clone().sub(hips), drawn(t));
		f.updateWorldMatrix(true, true);
	}

	/** Sits them astride: hips on the saddle, facing as the horse does, a foot in each stirrup. */
	private sit({ seat, stirrups, yaw }: Seat): void {
		const f = this.figure;
		f.rotation.set(0, yaw, 0);
		f.position.copy(seat);
		f.updateWorldMatrix(true, true);
		const hips = f.getObjectByName('pelvis')!.getWorldPosition(new Vector3());
		f.position.add(seat).sub(hips);
		const ahead = new Vector3(Math.sin(yaw), 0, Math.cos(yaw));
		const out = new Vector3(Math.cos(yaw), 0, -Math.sin(yaw));
		// The character's left is its +x, turned with it.
		this.left.to(stirrups[0], ahead.clone().addScaledVector(out, SPLAYS).normalize(), 1, toes(ahead, out));
		this.right.to(stirrups[1], ahead.clone().addScaledVector(out, -SPLAYS).normalize(), 1, toes(ahead, out.clone().negate()));
	}
}
