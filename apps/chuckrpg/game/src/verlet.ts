import { Vector3 } from 'three';
import type { Footing } from './walker';

const GRAVITY = 9.8;
/** Short enough that nothing falls through a floor between two steps. */
const STEP = 1 / 120;
const PASSES = 6;

export interface Point {
	at: Vector3;
	r: number;
}

/** Holds two points as far apart as they began, or no nearer than `least` of that. */
export interface Stick {
	a: number;
	b: number;
	least?: number;
}

/** Balls joined by sticks, thrown about a level: what a limb or a body is once nobody holds it up. */
export class Loose {
	private readonly old: Vector3[];
	private readonly lengths: number[];
	private owed = 0;
	private calm = 0;
	/** It has come to rest. */
	still = false;

	constructor(
		readonly points: Point[],
		private readonly sticks: Stick[],
		throws: Vector3[],
		private readonly level: Footing,
	) {
		this.old = points.map((p, i) => p.at.clone().addScaledVector(throws[i], -STEP));
		this.lengths = sticks.map((s) => Math.max(1e-3, points[s.a].at.distanceTo(points[s.b].at)));
	}

	/** Knocks every point along, as `way` in metres a second. */
	push(way: Vector3, only?: number): void {
		this.old.forEach((o, i) => (only === undefined || only === i) && o.addScaledVector(way, -STEP));
		this.wake();
	}

	/** Is `by` further on, as if it had always been. */
	shift(by: Vector3): void {
		for (const { at } of this.points) at.add(by);
		for (const o of this.old) o.add(by);
	}

	/** Looks again for what holds it up. */
	wake(): void {
		this.still = false;
		this.calm = 0;
	}

	/** Lets go of every stick to the points `free` picks. */
	part(free: (point: number) => boolean): void {
		for (let i = this.sticks.length - 1; i >= 0; i--)
			if (free(this.sticks[i].a) || free(this.sticks[i].b)) {
				this.sticks.splice(i, 1);
				this.lengths.splice(i, 1);
			}
		this.wake();
	}

	update(dt: number): void {
		this.owed = this.still ? 0 : Math.min(0.1, this.owed + dt);
		for (; this.owed >= STEP && !this.still; this.owed -= STEP) this.step();
	}

	private step(): void {
		const way = new Vector3();
		this.points.forEach(({ at }, i) => {
			way.copy(at).sub(this.old[i]).clampLength(0, 0.12);
			this.old[i].copy(at);
			at.add(way).y -= GRAVITY * STEP * STEP;
		});
		for (let pass = 0; pass < PASSES; pass++) {
			this.sticks.forEach((s, i) => {
				const [a, b] = [this.points[s.a].at, this.points[s.b].at];
				way.copy(b).sub(a);
				const far = way.length() || 1e-6;
				const want = s.least === undefined ? this.lengths[i] : Math.max(far, this.lengths[i] * s.least);
				way.multiplyScalar((far - want) / far / 2);
				a.add(way);
				b.sub(way);
			});
			this.points.forEach((p, i) => this.keep(p, this.old[i], pass === 0));
		}
		const most = this.points.reduce((m, p, i) => Math.max(m, p.at.distanceTo(this.old[i])), 0);
		this.calm = most < 0.0008 ? this.calm + 1 : 0;
		this.still = this.calm > 30;
	}

	/** Out of the walls, and on the floor, which gives back a little and drags. */
	private keep({ at, r }: Point, old: Vector3, first: boolean): void {
		this.level.collide(at, r, Math.max(0, at.y - r));
		const floor = this.level.ground(at, 0, Math.max(0, old.y - r) + 0.02) + r;
		if (at.y >= floor) return;
		const fell = old.y - at.y;
		at.y = floor;
		if (!first) return;
		old.y = floor + (fell > 0.004 ? -fell * 0.2 : 0);
		old.x += (at.x - old.x) * 0.08;
		old.z += (at.z - old.z) * 0.08;
	}
}
