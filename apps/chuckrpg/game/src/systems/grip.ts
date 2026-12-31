import { Vector3 } from 'three';
import { facing } from '../arms';
import type { Game } from '../game';
import { BAR } from '../joinery';
import { DRAWS, HIP, SHEATHES, blend, type Aim } from '../moves';

/** How far a bar lies slanted across the palm, in radians. */
const ASLANT = 0.3;
/** How long a hand takes to come up or go down, and its fingers to close, in seconds. */
export const RISES = 0.22;
export const GRASPS = 0.12;
const UP = new Vector3(0, 1, 0);
const ease = (t: number) => t * t * (3 - 2 * t);

/** The player's hands on what is in the room, in the hands' own space. */
export interface Gripper {
	/** Out of reach, a hand is held nearer on the same line from the eye, where it still covers what it holds. */
	within(at: Vector3, back: Vector3, right: boolean): Vector3;
	/** The hand round a bar at `at` in the room, with what that is on `into` from it; the bar is upright, or runs along `axis`. */
	barred(at: Vector3, into: Vector3, shut: number, right: boolean, axis?: Vector3): Aim;
}

export function gripper({ hands, stage: { camera } }: Game): Gripper {
	const rounds = [hands.left, hands.right].map((arm) => arm.grasp(BAR.thick * 0.57, ASLANT));

	function within(at: Vector3, back: Vector3, right: boolean): Vector3 {
		const arm = right ? hands.right : hands.left;
		const [shoulder, most] = [arm.shoulder, arm.reach * 0.985];
		const far = (k: number) => at.clone().multiplyScalar(k).add(back).distanceTo(shoulder) > most;
		let [low, high] = [0, 1];
		if (!far(1)) low = 1;
		else
			for (let i = 0; i < 12; i++) {
				const k = (low + high) / 2;
				if (far(k)) high = k;
				else low = k;
			}
		return at.multiplyScalar(low).add(back);
	}

	return {
		within,
		barred(at, into, shut, right, axis = UP) {
			const round = rounds[+right];
			const turn = camera.quaternion.clone().invert();
			// The knuckles go past the bar toward what it is on, turned that way from straight ahead only as far as a wrist goes.
			const point = at.clone().sub(camera.position).setY(0).normalize().add(into).applyQuaternion(turn);
			const hand = facing(axis.clone().applyQuaternion(turn), point).multiply(facing(round.axis, new Vector3(0, 0, -1)).invert());
			const on = camera.worldToLocal(at.clone());
			on.setZ(Math.min(on.z, -0.3));
			on.setX(Math.min(-on.z * 0.7, Math.max(on.z * 0.7, on.x)));
			return { at: within(on, round.at.clone().applyQuaternion(hand).negate(), right), turn: hand, curl: 0.25 + 0.75 * shut, round, fit: 1 };
		},
	};
}

/** The open left hand on a thing at `to` in the world, palm to it and fingers as far up as `up`; `shut` is how far it has closed. Past the arm's length it goes along the line from the eye instead, so it is still seen on it. */
export function open({ hands: { left }, stage: { camera, spread } }: Game, to: Vector3, shut: number, up = 0.7): Aim {
	// Drawn narrower than the view, it is pulled in to be seen there.
	const there = camera.worldToLocal(to.clone());
	there.set(there.x / spread, there.y / spread, there.z);
	const eye = there.clone().normalize();
	const { shoulder } = left;
	const along = eye.dot(shoulder);
	const room = along * along - shoulder.lengthSq() + (left.reach * 0.95) ** 2;
	const at = room >= 0 ? eye.multiplyScalar(Math.min(there.length(), along + Math.sqrt(room))) : there.sub(shoulder).clampLength(0, left.reach * 0.95).add(shoulder);
	const ahead = at.clone().sub(shoulder).normalize();
	const point = ahead.clone().add(new Vector3(0, up, 0)).normalize();
	const palm = ahead.clone().addScaledVector(point, -ahead.dot(point)).normalize();
	return { at: at.addScaledVector(palm, -0.04), turn: facing(point, palm), curl: 0.05 + 0.8 * shut };
}

/** Where the left fist is in the room, as it is seen: hands are drawn narrower than the view. */
export function fist({ hands, stage: { camera, spread } }: Game, to: Vector3): Vector3 {
	hands.left.grip.updateWorldMatrix(true, false);
	hands.left.grip.getWorldPosition(to);
	return to.set(to.x * spread, to.y * spread, to.z).applyMatrix4(camera.matrixWorld);
}

/** Whether the left hand has something in it, so that the right one has to do what there is to do. */
export const full = ({ pack }: Game): boolean => pack.torch || pack.bow || pack.shield !== null;

/** A hand that goes out to something, closes on it, and comes back; the right one puts its sword away first, and has it out again after. */
export class Reach {
	/** How far it is out, and how far it has closed, 0 to 1. */
	out = 0;
	shut = 0;
	private put = 0;
	private readonly sword: boolean;
	readonly right: boolean;
	private readonly mine = { aim: (): Aim => this.aims(), out: 0 };

	constructor(
		private readonly game: Game,
		private readonly aim: (shut: number) => Aim,
	) {
		this.right = full(game);
		this.sword = this.right && game.hands.armed;
	}

	private aims(): Aim {
		const on = this.aim(this.shut);
		return this.sword ? blend(this.game.hands.right.aim(this.game.hands.hip), on, ease(this.out)) : on;
	}

	/** Whether it has hold. */
	get has(): boolean {
		return this.out >= 1 && this.shut >= 1;
	}

	/** Goes on toward it, or back. Returns whether it is back where it was. */
	update(dt: number, to: boolean): boolean {
		const { hands, shield } = this.game;
		if (to && this.sword && this.put < 1) {
			this.put = Math.min(1, this.put + dt / SHEATHES);
			if (this.put === 1) shield.sheathed = true;
		} else {
			this.out = Math.min(1, Math.max(0, this.out + (to ? dt : -dt) / RISES));
			this.shut = Math.min(1, Math.max(0, this.shut + (to ? (this.out >= 1 ? dt : 0) : -dt) / GRASPS));
		}
		if (!to && !this.out && this.sword) {
			shield.sheathed = false;
			this.put = Math.max(0, this.put - dt / DRAWS);
		}
		if (!to && !this.out && !(this.sword && this.put)) {
			this.stop();
			return true;
		}
		this.mine.out = this.sword ? this.put : this.out;
		if (this.right) hands.works = this.mine;
		else hands.touch = { aim: () => this.aims(), out: this.out };
		return false;
	}

	/** Lets go at once. */
	stop(): void {
		const { hands, shield } = this.game;
		if (this.right) hands.works = null;
		else hands.touch = null;
		if (this.sword) shield.sheathed = false;
	}
}
