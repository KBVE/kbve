import { Mesh, Object3D, Quaternion, Vector3, type BufferGeometry } from 'three';
import type { Triple } from '../arms';
import { Course } from '../course';
import type { Game } from '../game';
import { inks } from '../gear';
import { DRAWS, HIP, SHEATHES, type Aim } from '../moves';
import { surface } from '../psx';

/** How long the hand takes to come up with a tool, and to put it away, in seconds. */
const TAKES = 0.28;
/** How quickly the tool goes after what it is to touch, and the body to its stance, per second. */
const FOLLOWS = 22;
const SETTLES = 8;
/** How far a tool leans from across the fist toward the knuckles, in radians. */
const ALONG = 1.2;
/** Where the tool's point waits, in metres from the eye. */
const WAITS: Triple = [0.1, -0.16, -0.62];
/** The most the player leans in and stoops, and how far ahead of the eye and below it a tool works best, in metres. */
const MOST = { leans: 0.75, sinks: 0.95 };
const SPARE = { ahead: 0.68, down: 0.42 };

/** A tool that is held like a pen: along +y from the fist, its point `tip` metres on. */
export interface Tool {
	shape: BufferGeometry;
	tip: number;
	/** How far the hand is closed on it, 0 to 1: all the way if this is left out. */
	curl?: number;
	/** How far it is held across the view rather than away from the shoulder. */
	across?: number;
}

/** The right hand at fine work: it puts the sword away, takes a tool, brings its point to a place, and has the sword out again after. */
export class Handwork<T extends string> {
	/** Whether the tool is out and free to be used. */
	ready = false;
	leaving = false;
	/** Where the point is to be, in the room; null has it wait before the chest. */
	to: Vector3 | null = null;
	/** What is worked on, which the player leans over. */
	over: Vector3 | null = null;
	/** How far the tool is turned about its own length, in radians. */
	turn = 0;
	private readonly mesh: Mesh;
	private readonly tip = new Object3D();
	private course: Course | null = null;
	private drawn = false;
	private is = false;
	private readonly at = new Vector3(...WAITS);
	private curl = 1;
	private across = 0;
	private readonly works = { aim: (): Aim => this.course?.aim ?? this.held, out: 0 };
	private held!: Aim;
	private readonly bones: Object3D[] = [];
	private readonly kept: Quaternion[];
	private leans = 0;
	private sinks = 0;

	constructor(
		private readonly game: Game,
		private readonly tools: Record<T, Tool>,
	) {
		const { hands, later, own, stage } = game;
		const [first] = Object.values<Tool>(tools);
		this.mesh = new Mesh(first.shape, surface({ map: inks(), smooth: true, shine: 0.2, place: stage.camera.matrixWorld }));
		this.mesh.visible = this.mesh.frustumCulled = false;
		this.mesh.renderOrder = -2;
		this.mesh.add(this.tip);
		hands.right.grip.add(this.mesh);
		later.push(this.mesh);
		own.traverse((o) => this.bones.push(o));
		this.kept = this.bones.map(() => new Quaternion());
	}

	/** Whether the hand is at it, or still on its way back. */
	get out(): boolean {
		return this.is;
	}

	begin(tool: T, over: Vector3 | null): void {
		const { game } = this;
		const { hands, pack, shield } = game;
		const { shape, tip, curl = 1, across = 0 } = this.tools[tool];
		[this.curl, this.across] = [curl, across];
		this.mesh.geometry = shape;
		this.tip.position.y = tip;
		game.blocking = false;
		this.drawn = pack.sword !== null && hands.armed && !shield.sheathed;
		[this.is, this.ready, this.leaving, this.to, this.over, this.turn] = [true, false, false, null, over, 0];
		this.at.set(...WAITS);
		this.held = this.pose();
		const takes = () => void (this.mesh.visible = true);
		this.course = new Course([...(this.drawn ? [{ long: SHEATHES, to: () => hands.right.aim(HIP), does: () => (takes(), void (shield.sheathed = true)) }] : []), { long: TAKES, to: () => this.held, does: () => void (this.ready = !this.leaving) }]);
		if (!this.drawn) takes();
		hands.works = this.works;
	}

	leave(): void {
		if (!this.is || this.leaving) return;
		const { hands, pack, shield } = this.game;
		[this.leaving, this.ready, this.over] = [true, false, null];
		const was = this.works.aim();
		const puts = () => void (this.mesh.visible = false);
		this.course = new Course([{ long: 0, to: () => was }, ...(this.drawn && pack.sword ? [{ long: TAKES, to: () => hands.right.aim(HIP), does: () => (puts(), void (shield.sheathed = false)) }, { long: DRAWS }] : [{ long: TAKES }])]);
	}

	update(dt: number): void {
		const { game } = this;
		const { camera, spread } = game.stage;
		if (this.is && !this.leaving) {
			const to = this.to ? camera.worldToLocal(this.to.clone()) : new Vector3(...WAITS);
			if (this.to) to.set(to.x / spread, to.y / spread, to.z);
			this.at.lerp(to, 1 - Math.exp(-dt * FOLLOWS));
			this.held = this.pose();
		}
		if (this.is) {
			const { course } = this;
			const going = course?.go(dt) ?? false;
			this.works.out = going ? course!.out : 1;
			if (!going && this.course === course) {
				this.course = null;
				if (this.leaving) {
					if (game.hands.works === this.works) game.hands.works = null;
					this.mesh.visible = this.is = false;
				}
			}
		}
		this.stand(dt);
	}

	/** Leans and stoops to what is worked on, and stands up again after. */
	private stand(dt: number): void {
		if (!this.is && !this.leans && !this.sinks) return;
		const { camera } = this.game.stage;
		const { feet } = this.game;
		const { over } = this;
		const k = 1 - Math.exp(-dt * SETTLES);
		const settle = (is: number, to: number) => (!this.is && is < 0.005 ? 0 : is + (to - is) * k);
		this.leans = settle(this.leans, over ? Math.max(0, Math.min(MOST.leans, Math.hypot(over.x - feet.x, over.z - feet.z) - SPARE.ahead)) : 0);
		this.sinks = settle(this.sinks, over ? Math.max(0, Math.min(MOST.sinks, camera.position.y + this.sinks - over.y - SPARE.down)) : 0);
		[this.game.leans, this.game.sink] = [this.leans, this.sinks];
		this.game.legs.stoops = this.sinks > 0.3;
	}

	/** The hand that has the tool's point where it is to be. */
	private pose(): Aim {
		const { right } = this.game.hands;
		const { shoulder, reach } = right;
		const long = this.tip.position.y;
		const way = this.at.clone().sub(shoulder).normalize().add(new Vector3(-0.1 - this.across, -0.05 + this.across * 0.35, -0.25)).normalize();
		const fist = this.at.clone().addScaledVector(way, -long);
		const aim = () => right.aim({ at: fist.toArray() as Triple, point: way.toArray() as Triple, palm: [-0.75, -0.65, 0], curl: this.curl });
		this.mesh.rotation.set(-ALONG, this.turn, 0, 'XYZ');
		// Posing the arm to find it leaves it so, and this frame is drawn as it stands.
		this.bones.forEach((b, k) => this.kept[k].copy(b.quaternion));
		const got = new Vector3();
		for (let k = 0; k < 5; k++) {
			const { at, turn, curl } = aim();
			right.apply(at, turn, curl);
			this.tip.updateWorldMatrix(true, false);
			fist.add(this.at).sub(this.tip.getWorldPosition(got)).sub(shoulder).clampLength(0, reach * 0.96).add(shoulder);
		}
		this.bones.forEach((b, k) => b.quaternion.copy(this.kept[k]));
		return aim();
	}
}
