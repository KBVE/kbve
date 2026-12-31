import { Object3D, Quaternion, Vector3, type BufferAttribute, type Mesh } from 'three';
import type { Pose, Triple } from './arms';
import { Course, type Step } from './course';
import type { Game } from './game';
import { DRAWS, HIP, SHEATHES, wielding, type Aim } from './moves';

/** How long the hand takes to its hip or shoulder and back, in seconds. */
const TAKES = 0.3;

/** A right hand that puts its sword to the hip, works with some other tool, and has the sword out again after. */
export class Tooled {
	private course: Course | null = null;
	private drawn = false;
	/** Whether it can be set to something, whether it is on its way back, and whether it is out at all. */
	ready = false;
	leaving = false;
	private readonly mine = { aim: (): Aim => this.course?.aim ?? this.rest(), out: 0 };

	constructor(
		private readonly game: Game,
		private readonly tool: Object3D,
		/** How the tool is held while nothing is done with it, and where it comes from. */
		private readonly rest: () => Aim,
		private readonly from: Pose,
	) {}

	get out(): boolean {
		return this.game.hands.works === this.mine;
	}

	take(): void {
		const { game, tool } = this;
		const { hands, pack, shield } = game;
		game.blocking = false;
		this.drawn = pack.sword !== null && hands.armed && !shield.sheathed;
		[this.leaving, this.ready] = [false, false];
		this.course = new Course([
			...(this.drawn ? [{ long: SHEATHES, to: () => hands.right.aim(HIP), does: () => void (shield.sheathed = true) }] : []),
			{ long: TAKES, to: () => hands.right.aim(this.from), does: () => void (tool.visible = true) },
			{ long: TAKES, to: this.rest, does: () => void (this.ready = !this.leaving) },
		]);
		hands.works = this.mine;
	}

	/** Goes through some steps and comes back to rest. */
	does(steps: Step[], back = 0.24): void {
		const was = this.mine.aim();
		this.ready = false;
		this.course = new Course([{ long: 0, to: () => was }, ...steps, { long: back, to: this.rest, does: () => void (this.ready = !this.leaving) }]);
	}

	put(): void {
		if (this.leaving || !this.out) return;
		const { hands, pack, shield } = this.game;
		const was = this.mine.aim();
		[this.leaving, this.ready] = [true, false];
		this.course = new Course([
			{ long: 0, to: () => was },
			{ long: TAKES, to: () => hands.right.aim(this.from), does: () => void (this.tool.visible = false) },
			...(this.drawn && pack.sword ? [{ long: TAKES, to: () => hands.right.aim(HIP), does: () => void (shield.sheathed = false) }, { long: DRAWS }] : [{ long: TAKES }]),
		]);
	}

	update(dt: number): void {
		if (!this.out) return;
		const { course } = this;
		const going = course?.go(dt) ?? false;
		this.mine.out = going ? course!.out : 1;
		// A step may have set the hand on another course.
		if (going || this.course !== course) return;
		this.course = null;
		if (!this.leaving) return;
		this.game.hands.works = null;
		this.tool.visible = this.leaving = false;
	}
}

/** A blow as it lands, and how it is swung back about the shoulder from there. */
export interface Blow {
	aim: Aim;
	about: Vector3;
	into: Vector3;
	shoulder: Vector3;
}

/** The blow that brings `point`, some way up a tool, to a place before the eye: `haft` is the way from the fist to its head as it lands and `into` the way that goes, and `off` how far the head is up from the fist. */
export function lands(game: Game, point: Object3D, there: Vector3, haft: Vector3, into: Vector3, off: number): Blow {
	const { right } = game.hands;
	const bones: Object3D[] = [];
	game.own.traverse((o) => bones.push(o));
	// Posing the arm to find the blow leaves it so, and this frame is drawn as it stands.
	const kept = bones.map((b) => b.quaternion.clone());
	const [up, way] = [haft.clone().normalize(), into.clone().normalize()];
	way.addScaledVector(up, -way.dot(up)).normalize();
	const fist = there.clone().addScaledVector(up, -off);
	const posed = () => right.aim(wielding(fist.toArray() as Triple, up.toArray() as Triple, way.toArray() as Triple));
	const got = new Vector3();
	for (let k = 0; k < 10; k++) {
		const aim = posed();
		right.apply(aim.at, aim.turn, aim.curl);
		point.updateWorldMatrix(true, false);
		point.getWorldPosition(got);
		fist.add(there).sub(got).sub(right.shoulder).clampLength(0, right.reach * 0.95).add(right.shoulder);
	}
	bones.forEach((b, k) => b.quaternion.copy(kept[k]));
	return { aim: posed(), about: way.clone().cross(up), into: way, shoulder: right.shoulder.clone() };
}

/** A blow's landing turned back about the shoulder, and `lean` out to the side, in radians. */
export function swung({ aim, about, into, shoulder }: Blow, back: number, lean = 0): Aim {
	const q = new Quaternion().setFromAxisAngle(into, lean).multiply(new Quaternion().setFromAxisAngle(about, back));
	return { ...aim, at: aim.at.clone().sub(shoulder).applyQuaternion(q).add(shoulder), turn: q.multiply(aim.turn) };
}

/** Has a rod `long` metres bend toward -z from so far up it, `most` at its tip. What it returns bends it by a share of that, and says how far off a place up it is. */
export function bender({ geometry }: Mesh, long: number, from: number, most: number): { by(much: number): void; off(y: number): number } {
	const at = geometry.getAttribute('position') as BufferAttribute;
	const straight = (at.array as Float32Array).slice();
	let bent = 0;
	const off = (y: number) => most * bent * (Math.max(0, y - from) / (long - from)) ** 2;
	return {
		off,
		by(much) {
			if (Math.abs(much - bent) < 0.01 && (much || !bent)) return;
			bent = much;
			for (let i = 0; i < at.count; i++) at.setZ(i, straight[i * 3 + 2] - off(straight[i * 3 + 1]));
			at.needsUpdate = true;
		},
	};
}
