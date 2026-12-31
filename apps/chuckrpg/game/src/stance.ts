import { Object3D, Quaternion, Vector3 } from 'three';
import type { Arm } from './arms';
import { Course } from './course';
import type { Game } from './game';
import { DRAWS, HIP, SHEATHES, type Aim } from './moves';

/** How quickly the body comes to its stance, per second. */
const SETTLES = 9;
/** How long the hand takes to its work, and from it, in seconds. */
const COMES = 0.28;
/** Past how far a stoop is a crouch, in metres. */
const CROUCHED = 0.3;

/** How a body leans over and gets down to low work, with what was looked at still looked at. */
export class Stance {
	private leans = 0;
	private sinks = 0;
	private to = { leans: 0, sinks: 0 };
	private anchor: Vector3 | null = null;
	private readonly way = new Vector3();

	constructor(private readonly game: Game) {}

	/** Gets down until a place is `spare` ahead of the eye and below it, in metres, but no further than `most`. */
	over(there: Vector3, spare: { ahead: number; down: number }, most: { leans: number; sinks: number }): void {
		const { feet, stage } = this.game;
		this.anchor = there.clone();
		this.to.leans = Math.max(-0.3, Math.min(most.leans, Math.hypot(there.x - feet.x, there.z - feet.z) - spare.ahead));
		this.to.sinks = Math.max(0, Math.min(most.sinks, stage.camera.position.y + this.sinks - there.y - spare.down));
	}

	up(): void {
		this.to = { leans: 0, sinks: 0 };
		this.anchor = null;
	}

	/** Whether it has all but come to where it goes. */
	get there(): boolean {
		return Math.abs(this.to.leans - this.leans) + Math.abs(this.to.sinks - this.sinks) < 0.06;
	}

	go(dt: number): void {
		const { game, to } = this;
		if (!this.leans && !this.sinks && !to.leans && !to.sinks) return;
		const k = 1 - Math.exp(-dt * SETTLES);
		const [leant, sunk] = [(to.leans - this.leans) * k, (to.sinks - this.sinks) * k];
		this.leans += leant;
		this.sinks += sunk;
		if (this.anchor && Math.abs(leant) + Math.abs(sunk) > 1e-4) {
			const { me } = game;
			const at = game.stage.camera.position;
			// Turned by as much as the place shifts, or a look that has gone on elsewhere would be drawn back.
			const aims = (x: number, y: number, z: number) => [Math.atan2(-x, -z), Math.atan2(y, Math.hypot(x, z))];
			this.way.copy(this.anchor).sub(at);
			const was = aims(this.way.x, this.way.y, this.way.z);
			const now = aims(this.way.x + Math.sin(me.yaw) * leant, this.way.y + sunk, this.way.z + Math.cos(me.yaw) * leant);
			me.yaw += Math.atan2(Math.sin(now[0] - was[0]), Math.cos(now[0] - was[0]));
			me.pitch += now[1] - was[1];
		}
		if (!to.leans && !to.sinks && Math.abs(this.leans) + this.sinks < 0.005) this.leans = this.sinks = 0;
		game.leans = this.leans;
		game.sink = this.sinks;
		game.legs.stoops = this.sinks > CROUCHED;
	}
}

/** Finds how the right hand has to be for the end of what it holds to be at a place. */
export class Reacher {
	private readonly bones: Object3D[] = [];
	private readonly kept: Quaternion[];
	private readonly got = new Vector3();

	constructor(private readonly arm: Arm, own: Object3D) {
		own.traverse((o) => void this.bones.push(o));
		this.kept = this.bones.map(() => new Quaternion());
	}

	/** `end` is on what is held, `there` in the arm's own space, where a hand aimed at `fist` is posed by `posed`. */
	fit(end: Object3D, there: Vector3, fist: Vector3, posed: (fist: Vector3) => Aim, turns = 6): Aim {
		const { arm, bones, got, kept } = this;
		// Posing the arm to find it leaves it so, and this frame is drawn as it stands.
		bones.forEach((b, k) => kept[k].copy(b.quaternion));
		for (let k = 0; k < turns; k++) {
			const { at, curl, turn } = posed(fist);
			arm.apply(at, turn, curl);
			end.updateWorldMatrix(true, false);
			fist.add(there).sub(end.getWorldPosition(got)).sub(arm.shoulder).clampLength(0, arm.reach * 0.95).add(arm.shoulder);
		}
		bones.forEach((b, k) => b.quaternion.copy(kept[k]));
		return posed(fist);
	}
}

/** The right hand taken from the sword to work, and given back to it after. */
export class Busy {
	private course: Course | null = null;
	private drawn = false;
	leaving = false;
	/** Whether the hand is free of the sword and at the work. */
	ready = false;
	private readonly work = { aim: (): Aim => this.course?.aim ?? this.rest(), out: 0 };

	/** `rest` is where the hand is at the work, asked each frame; `holds` is told as a tool is to be in it or not. */
	constructor(private readonly game: Game, private readonly rest: () => Aim, private readonly holds: (it: boolean) => void = () => {}) {}

	get on(): boolean {
		return this.game.hands.works === this.work;
	}

	begin(): void {
		const { game } = this;
		const { hands, pack, shield } = game;
		game.blocking = false;
		this.drawn = pack.sword !== null && hands.armed && !shield.sheathed;
		[this.leaving, this.ready] = [false, false];
		this.course = new Course([
			...(this.drawn ? [{ long: SHEATHES, to: () => hands.right.aim(HIP), does: () => (this.holds(true), void (shield.sheathed = true)) }] : []),
			{ long: COMES, to: this.rest, does: () => void (this.ready = true) },
		]);
		if (!this.drawn) this.holds(true);
		hands.works = this.work;
	}

	leave(): void {
		if (this.leaving) return;
		const { hands, pack, shield } = this.game;
		const was = this.work.aim();
		[this.leaving, this.ready] = [true, false];
		this.course = new Course([
			{ long: 0, to: () => was },
			...(this.drawn && pack.sword ? [{ long: COMES, to: () => hands.right.aim(HIP), does: () => (this.holds(false), void (shield.sheathed = false)) }, { long: DRAWS }] : [{ long: COMES }]),
		]);
	}

	/** Returns whether it is done with for good. */
	go(dt: number): boolean {
		const { course, game, work } = this;
		const going = course?.go(dt) ?? false;
		work.out = going ? course!.out : 1;
		if (going || this.course !== course) return false;
		this.course = null;
		if (!this.leaving) return false;
		if (game.hands.works === work) game.hands.works = null;
		this.holds(false);
		return true;
	}
}
