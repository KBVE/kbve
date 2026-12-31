import { Group, Object3D, Vector3, type Mesh, type Scene } from 'three';
import type { Triple } from '../arms';
import { Course, type Step } from '../course';
import type { Game } from '../game';
import { DRAWS, HIP, SHEATHES, wielding, type Aim } from '../moves';

/** How long the hand takes to come to the work and to go from it, in seconds. */
const TAKES = { ready: 0.3, back: 0.25 };
/** How quickly the body comes to its stance, per second, and for how long the view is brought round to the work, in seconds. */
const SETTLES = 9;
const TURNS = 0.45;
/** How far the player can go from the work before it is left, in metres. */
const LEAVES = 1.9;
const REST = wielding([0.2, -0.24, -0.38], [-0.1, 0.75, -0.65], [0, -0.6, -0.8]);

/** Work laid out on something flat: where its middle is, which way it faces, how far it goes from there, and how far before it and over it the eye is best, in metres. */
export interface Laid {
	at: Vector3;
	out: Vector3;
	up: Vector3;
	half: number;
	ahead: number;
	over: number;
}

/** Something flat before the player that they work at with what is in their right hand, whose point goes where they look. */
export class Bench {
	/** What lies on it goes in here: x across, y up it and z out of it, in halves of its size. */
	readonly board = new Group();
	private laid: Laid | null = null;
	private course: Course | null = null;
	private drawn = false;
	private leaves = false;
	private t = 0;
	ready = false;
	/** How far off the board the point is held, in metres, and where on it, if not where the player looks. */
	lifts = 0.02;
	holds: readonly [number, number] | null = null;
	/** Which way the hand is from the point, as the player sees it. */
	back = new Vector3(0.42, -0.55, 0.5).normalize();
	private readonly stance = { leans: 0, sinks: 0 };
	private readonly point = new Object3D();
	private readonly off = new Vector3();
	private readonly was = new Vector3();
	private readonly got = new Vector3();
	private readonly look = new Vector3();
	private readonly work = { aim: (): Aim => this.course?.aim ?? this.reaches(), out: 0 };

	/** `tip` is how far the tool's point is from the fist, in metres. */
	constructor(
		private readonly game: Game,
		private readonly tool: Mesh | null,
		private readonly tip: number,
	) {
		this.point.position.y = tip;
		game.hands.right.grip.add(this.point);
		if (tool) {
			game.hands.right.grip.add(tool);
			tool.visible = false;
			tool.frustumCulled = false;
			tool.renderOrder = -2;
			game.later.push(tool);
		}
		this.board.visible = false;
		game.later.push(this.board);
	}

	get out(): boolean {
		return this.laid !== null;
	}
	get leaving(): boolean {
		return this.leaves;
	}

	begin(laid: Laid, scene: Scene | Object3D): void {
		const { game, tool } = this;
		const { hands, pack, shield } = game;
		game.blocking = false;
		[this.laid, this.leaves, this.ready, this.t] = [laid, false, false, 0];
		this.off.set(0, 0, 0);
		this.was.set(0, 0, 0);
		scene.add(this.board);
		this.board.position.copy(laid.at);
		const across = laid.up.clone().cross(laid.out).normalize();
		this.board.matrixWorld.makeBasis(across, laid.up, laid.out);
		this.board.quaternion.setFromRotationMatrix(this.board.matrixWorld);
		this.board.scale.setScalar(laid.half);
		this.board.visible = true;
		this.drawn = pack.sword !== null && hands.armed && !shield.sheathed;
		this.course = new Course([
			...(this.drawn ? [{ long: SHEATHES, to: () => hands.right.aim(HIP), does: () => void ((shield.sheathed = true), tool && (tool.visible = true)) }] : []),
			{ long: TAKES.ready, to: () => this.reaches(), does: () => void (this.ready = true) },
		]);
		if (tool) tool.visible = !this.drawn;
		hands.works = this.work;
	}

	/** Has the hand go through steps of its own; it is ready again after. */
	goes(steps: Step[]): void {
		this.ready = false;
		this.course = new Course([{ long: 0, to: () => this.reaches() }, ...steps, { long: 0.12, to: () => this.reaches(), does: () => void (this.ready = !this.leaves) }]);
	}

	leave(): void {
		if (!this.laid || this.leaves) return;
		const { hands, pack, shield } = this.game;
		[this.leaves, this.ready] = [true, false];
		const was = this.work.aim();
		this.course = new Course([
			{ long: 0, to: () => was },
			...(this.drawn && pack.sword ? [{ long: TAKES.back, to: () => hands.right.aim(HIP), does: () => void ((shield.sheathed = false), this.tool && (this.tool.visible = false)) }, { long: DRAWS }] : [{ long: TAKES.back }]),
		]);
	}

	/** Where on the board a look lands, in halves of its size, or null off it. */
	sees(past = 1.15): [number, number] | null {
		const { laid } = this;
		if (!laid) return null;
		const { camera } = this.game.stage;
		camera.getWorldDirection(this.look);
		const facing = this.look.dot(laid.out);
		if (facing > -0.05) return null;
		const far = laid.at.clone().sub(camera.position).dot(laid.out) / facing;
		const on = camera.position.clone().addScaledVector(this.look, far).sub(laid.at).divideScalar(laid.half);
		const [u, v] = [on.dot(laid.up.clone().cross(laid.out)), on.dot(laid.up)];
		return Math.max(Math.abs(u), Math.abs(v)) < past ? [u, v] : null;
	}

	/** A place on the board in the world. */
	place(u: number, v: number, lifts = 0): Vector3 {
		const { at, half, out, up } = this.laid!;
		return at.clone().addScaledVector(up.clone().cross(out), u * half).addScaledVector(up, v * half).addScaledVector(out, lifts);
	}

	/** The hand with the point at a place, so far off the board. */
	aims(at: readonly [number, number], lifts: number): Aim {
		const [was, high] = [this.holds, this.lifts];
		[this.holds, this.lifts] = [at, lifts];
		const aim = this.reaches();
		[this.holds, this.lifts] = [was, high];
		return aim;
	}

	private reaches(): Aim {
		const { camera } = this.game.stage;
		const { right } = this.game.hands;
		if (!this.laid) return right.aim(REST);
		const [u, v] = this.holds ?? this.sees(9) ?? [0, 0];
		const to = camera.worldToLocal(this.place(Math.max(-1.1, Math.min(1.1, u)), Math.max(-1.1, Math.min(1.1, v)), this.lifts));
		// What the arm missed by last frame is made up for in this one.
		if (this.was.lengthSq() && this.work.out > 0.99) this.off.add(this.was.clone().sub(this.point.getWorldPosition(this.got)).multiplyScalar(0.4)).clampLength(0, 0.2);
		this.was.copy(to);
		const { back, tip } = this;
		const fist = to.clone().add(this.off).addScaledVector(back, Math.max(0.03, tip));
		fist.sub(right.shoulder).clampLength(0, right.reach * 0.96).add(right.shoulder);
		const haft = back.clone().negate();
		return right.aim(wielding(fist.toArray() as Triple, haft.toArray() as Triple, [-0.3, -0.7, -0.6]));
	}

	/** Moves the body and the hand on. Says whether the work was just put away. */
	step(dt: number): boolean {
		const { feet, hands, legs, life, me, stage: { camera } } = this.game;
		const { laid, stance } = this;
		if (laid && !this.leaves && (life.dead !== null || this.game.rides || this.game.menu || Math.hypot(laid.at.x - feet.x, laid.at.z - feet.z) > LEAVES + laid.ahead)) this.leave();
		if (laid || stance.leans || stance.sinks) {
			const over = laid && !this.leaves ? laid : null;
			const k = 1 - Math.exp(-dt * SETTLES);
			const settle = (is: number, to: number) => (!laid && Math.abs(is) < 0.005 ? 0 : is + (to - is) * k);
			stance.leans = settle(stance.leans, over ? Math.max(-0.2, Math.min(0.75, Math.hypot(over.at.x - feet.x, over.at.z - feet.z) - over.ahead)) : 0);
			stance.sinks = settle(stance.sinks, over ? Math.max(0, Math.min(1.1, camera.position.y + stance.sinks - over.at.y - over.over)) : 0);
			[this.game.leans, this.game.sink] = [stance.leans, stance.sinks];
			// Leaning where the player looks would swing their eyes about as they look over the work.
			if (over) this.game.leansTo = Math.atan2(feet.x - over.at.x, feet.z - over.at.z);
			else if (!laid && !stance.leans) this.game.leansTo = null;
			legs.stoops = stance.sinks > 0.3;
		}
		if (!laid) return false;
		if (!this.leaves && (this.t += dt) < TURNS) {
			const way = laid.at.clone().sub(camera.position);
			const turn = Math.atan2(-way.x, -way.z) - me.yaw;
			const j = 1 - Math.exp(-dt * 14);
			me.yaw += Math.atan2(Math.sin(turn), Math.cos(turn)) * j;
			me.pitch += (Math.atan2(way.y, Math.hypot(way.x, way.z)) - me.pitch) * j;
		}
		const { course } = this;
		const going = course?.go(dt) ?? false;
		this.work.out = going ? course!.out : 1;
		if (going || this.course !== course) return false;
		this.course = null;
		if (!this.leaves) return false;
		if (hands.works === this.work) hands.works = null;
		if (this.tool) this.tool.visible = false;
		this.board.visible = false;
		this.laid = null;
		return true;
	}
}
