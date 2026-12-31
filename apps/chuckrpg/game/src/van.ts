import { Vector3 } from 'three';
import type { Game } from './game';

/** How far behind its place one goes at the player's pace, and how far off it sets out for it, in metres; and how fast the player goes for it to be there. */
const THERE = [0.4, 1.2] as const;
const GOES = 0.5;
const BREAST = 0.7;
/** How much of the way to a foe who is after the player counts for one who guards them. */
export const PEELS = 0.5;

/** The place of one who goes before the player while they walk: so far ahead, and to their right, or their left below 0, in metres. */
export class Van {
	private readonly was = new Vector3(NaN);
	private readonly way = new Vector3();
	private pace = 0;

	constructor(
		private readonly game: Pick<Game, 'ground'>,
		private readonly before: number,
		private readonly beside: number,
	) {}

	/** Where that is, if they walk and there is room for it. */
	place(dt: number, foot: Vector3): Vector3 | null {
		const went = foot.clone().sub(this.was).setY(0);
		this.was.copy(foot);
		const pace = dt ? went.length() / dt : 0;
		// One put somewhere else did not walk there.
		if (!(pace < 12)) return null;
		this.pace += (pace - this.pace) * (1 - Math.exp(-dt * 6));
		if (pace > GOES) this.way.lerp(went.normalize(), 1 - Math.exp(-dt * 4));
		if (this.pace < GOES || this.way.lengthSq() < 0.1) return null;
		const way = this.way.clone().normalize();
		const to = foot.clone().addScaledVector(way, this.before).add(new Vector3(-way.z, 0, way.x).multiplyScalar(this.beside));
		const up = (p: Vector3) => p.clone().setY(foot.y + BREAST);
		return this.game.ground.struck(up(foot), up(to)) ? null : to;
	}

	/** How fast one at `at` goes to be there, in metres a second: 0 until it is far enough off to set out. */
	keeps(at: Vector3, to: Vector3, coming: boolean): number {
		const off = Math.hypot(to.x - at.x, to.z - at.z);
		return coming || off > THERE[1] ? Math.max(0, this.pace + off - THERE[0]) : 0;
	}
}
