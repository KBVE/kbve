import { AnimationMixer, Group, LoopOnce, Quaternion, Vector3, type AnimationAction, type AnimationClip, type Object3D } from 'three';
import { clone } from 'three/addons/utils/SkeletonUtils.js';
import { SPEED, type Flight, type Mode } from './insect';

/** What its rig has a clip for: one that is dead keeps the pose it died in. */
export type Played = Exclude<Mode, 'dead'>;

/** How far its head turns to who is near, in radians. */
const TURNS = 0.7;
/** How hard and how quickly its tail and feelers come after its body, as a spring and its damping. */
const SPRING = { pull: 70, damp: 11 };
/** How far its tail swings out of a turn and hangs from a climb, at most, in radians. */
const SWINGS = 0.45;
const HANGS = 0.35;
/** How fast its wings beat, against the clip, gliding and at its hardest. */
const BEATS = [0.7, 1.7] as const;

/** A value that goes after another as a spring does. */
class Spring {
	at = 0;
	speed = 0;

	follow(to: number, dt: number): number {
		const step = Math.min(dt, 1 / 30);
		for (let left = dt; left > 1e-6; left -= step) {
			const h = Math.min(step, left);
			this.speed += (SPRING.pull * (to - this.at) - SPRING.damp * this.speed) * h;
			this.at += this.speed * h;
		}
		return this.at;
	}
}

/** Turns a bone by `angle` about an axis given in the world, keeping the rest of its pose. */
const [held, back, turn] = [new Quaternion(), new Quaternion(), new Quaternion()];
const spot = new Vector3();
function about(bone: Object3D, axis: Vector3, angle: number): void {
	if (!angle) return;
	bone.parent!.getWorldQuaternion(held);
	back.copy(held).invert();
	bone.quaternion.premultiply(back.multiply(turn.setFromAxisAngle(axis, angle)).multiply(held));
}

/** Turns the joints of a chain, from the last up, so that its tip comes to `target`; each turns no more than `most` radians a pass. */
const [from, to, joint, end, scale] = [new Vector3(), new Vector3(), new Vector3(), new Vector3(), new Vector3()];
const bend = new Quaternion();
export function reach(chain: readonly Object3D[], tip: Object3D, target: Vector3, passes = 2, most = 0.6): number {
	// The chain's matrices are current going in, and are kept so as each joint turns.
	for (let pass = 0; pass < passes; pass++)
		for (let i = chain.length - 1; i >= 0; i--) {
			const bone = chain[i];
			joint.setFromMatrixPosition(bone.matrixWorld);
			from.setFromMatrixPosition(tip.matrixWorld).sub(joint);
			to.copy(target).sub(joint);
			if (from.lengthSq() < 1e-12 || to.lengthSq() < 1e-12) continue;
			bend.setFromUnitVectors(from.normalize(), to.normalize());
			const angle = 2 * Math.acos(Math.min(1, Math.abs(bend.w)));
			if (angle < 1e-4) continue;
			if (angle > most) bend.slerp(turn.identity(), 1 - most / angle);
			bone.parent!.matrixWorld.decompose(end, held, scale);
			back.copy(held).invert();
			bone.quaternion.premultiply(back.multiply(bend).multiply(held));
			bone.updateMatrixWorld(true);
		}
	return end.setFromMatrixPosition(tip.matrixWorld).distanceTo(target);
}

/** The bone whose name starts so: three takes the dots out of the names the file gives them. */
export function named(root: Object3D, name: string): Object3D | null {
	let found: Object3D | null = null;
	root.traverse((o) => (found ??= o.name.startsWith(name) ? o : null));
	return found;
}

/** One bee as it is drawn: its rig plays the clips, and on top of them its head looks, its tail and feelers lag and its wings beat as hard as it flies. */
export class Bee {
	readonly root = new Group();
	readonly mixer: AnimationMixer;
	private readonly plays: Record<Played, AnimationAction>;
	private was: Played = 'sit';
	private readonly head: Object3D;
	private readonly tail: Object3D;
	private readonly feelers: Object3D[];
	/** Those of what it turns that are on nothing else it turns. */
	private readonly turned: Object3D[];
	/** Each leg, its joints that bend and its foot. */
	private readonly legs: { chain: Object3D[]; foot: Object3D }[];
	private readonly sway = { side: new Spring(), up: new Spring() };
	private yaw: number | null = null;
	private readonly axes = { up: new Vector3(), right: new Vector3() };
	private readonly phase = Math.random() * 10;
	/** How the bones it turns sit before it turns them, should a clip not move them. */
	private readonly rest: [Object3D, Quaternion][];

	constructor(model: Object3D, clips: Record<Played, AnimationClip>, ahead = Math.random() * 5) {
		this.root.add(clone(model));
		this.head = named(this.root, 'head_Jnt')!;
		this.tail = named(this.root, 'abdomen_root_jnt')!;
		this.feelers = ['l_antenna_jnt01', 'r_antenna_jnt01'].map((n) => named(this.root, n)!);
		this.turned = [this.tail, this.head, ...this.feelers.filter((f) => !this.head.getObjectById(f.id))];
		this.legs = ['l_foreleg', 'l_middle', 'l_hindleg', 'r_foreleg', 'r_middle', 'r_hindleg']
			.map((leg) => ({ chain: ['01', '03', '04'].map((j) => named(this.root, `${leg}_jnt${j}`)), foot: named(this.root, `${leg}_jnt010`) }))
			.filter((l): l is { chain: Object3D[]; foot: Object3D } => !!l.foot && l.chain.every(Boolean));
		this.rest = [this.tail, this.head, ...this.feelers, ...this.legs.flatMap((l) => l.chain)].map((b) => [b, b.quaternion.clone()]);
		this.mixer = new AnimationMixer(this.root);
		this.plays = Object.fromEntries(Object.entries(clips).map(([mode, clip]) => [mode, this.mixer.clipAction(clip)])) as Record<Played, AnimationAction>;
		for (const m of ['rise', 'land'] as const) this.plays[m].setLoop(LoopOnce, 1).clampWhenFinished = true;
		this.plays.sit.play();
		this.mixer.update(ahead);
	}

	/** Where it is and how it holds itself. */
	place(f: Flight): void {
		this.root.position.set(f.x, f.y, f.z);
		this.root.rotation.set(f.pitch, f.yaw, f.bank, 'YXZ');
	}

	/** Moves its rig on by `dt`; `eye` is who it looks to if near, `wind` which way the air goes across it, -1 to 1, and `under` where a foot of one that sits would rest, from where the clip has it. */
	pose(f: Flight, dt: number, eye: Vector3 | null, wind: number, now: number, under: ((foot: Vector3) => Vector3) | null = null): void {
		if (f.mode === 'dead') {
			this.root.updateMatrixWorld(true);
			return;
		}
		if (f.mode !== this.was) {
			const next = this.plays[f.mode];
			next.reset().play();
			this.plays[this.was].crossFadeTo(next, 0.25, false);
			this.was = f.mode;
		}
		const level = Math.hypot(f.vx, f.vz);
		const effort = f.mode === 'fly' ? Math.max(0, f.vy) / 0.8 + (0.6 * level) / SPEED.flee - Math.max(0, -f.vy) / 0.6 : 0;
		this.plays.fly.timeScale = Math.max(BEATS[0], Math.min(BEATS[1], 1 + effort * 0.6));
		for (const [bone, q] of this.rest) bone.quaternion.copy(q);
		this.mixer.update(dt);
		this.root.updateMatrixWorld(true);

		const turning = this.yaw === null || !dt ? 0 : Math.atan2(Math.sin(f.yaw - this.yaw), Math.cos(f.yaw - this.yaw)) / dt;
		this.yaw = f.yaw;
		const flying = f.mode === 'fly' || f.mode === 'land';
		const side = this.sway.side.follow(flying ? Math.max(-SWINGS, Math.min(SWINGS, -turning * 0.12)) : 0, dt);
		const hang = this.sway.up.follow(flying ? Math.max(-HANGS, Math.min(HANGS, -f.vy * 0.3)) : 0, dt);
		const { up, right } = this.axes;
		up.set(0, 1, 0).applyQuaternion(this.root.quaternion);
		right.set(1, 0, 0).applyQuaternion(this.root.quaternion);
		about(this.tail, up, side);
		about(this.tail, right, hang);
		if (eye && f.mode !== 'rise') {
			const want = Math.atan2(eye.x - f.x, eye.z - f.z) - f.yaw;
			about(this.head, up, Math.max(-TURNS, Math.min(TURNS, Math.atan2(Math.sin(want), Math.cos(want)))));
		}
		const flutter = 0.07 * Math.sin(now * 2.3 + this.phase) + 0.12 * wind;
		for (const [i, feeler] of this.feelers.entries()) {
			about(feeler, up, side * 0.8 + flutter * (i ? 1 : 0.8));
			about(feeler, right, hang * 0.6);
		}
		for (const bone of this.turned) bone.updateMatrixWorld(true);
		if (f.mode === 'sit' && under)
			for (const { chain, foot } of this.legs) reach(chain, foot, under(spot.setFromMatrixPosition(foot.matrixWorld)));
	}
}
