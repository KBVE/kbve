import { Matrix4, Quaternion, Vector3 } from 'three';
import { BOWL } from './bird';
import { felled } from './felling';
import type { Nest } from './nest';
import { tumble, type Tumbling } from './tumble';
import type { Footing } from './walker';

/** How far over what a nest lies on is before it slides off, as the height of its own up. */
const HOLDS = 0.9;
/** How many of its eggs come down whole, as a share. */
const WHOLE = 0.5;
const HALF = new Vector3(BOWL.wide * 0.9, BOWL.high / 2, BOWL.wide * 0.9);

/** What has brought what a nest is on from where it stood, or null while that stands; or that it is gone altogether. */
export function carried({ on }: Pick<Nest, 'on'>): Matrix4 | null | 'gone' {
	if (!on) return null;
	for (const k of on) {
		const moves = felled.moves.get(k);
		if (moves) return moves;
	}
	return on.some((k) => felled.gone.has(k)) ? 'gone' : null;
}

/** How many of so many eggs are whole once they have come down. */
export const whole = (count: number, roll: () => number): number => Array.from({ length: count }, roll).filter((v) => v < WHOLE).length;

/** A nest that comes down: with what it lies on until that tips it off, and then by itself. */
export class Falling {
	private readonly from: Vector3;
	private readonly faced: Quaternion;
	private p: Tumbling | null = null;
	/** Where its middle is and how it is turned. */
	readonly at: Vector3;
	readonly turn: Quaternion;
	private readonly speed = new Vector3();

	constructor(
		{ x, y, z }: Nest,
		yaw: number,
		private readonly level: Pick<Footing, 'collide' | 'ground'>,
	) {
		this.from = new Vector3(x, y + HALF.y, z);
		this.faced = new Quaternion().setFromAxisAngle(new Vector3(0, 1, 0), yaw);
		[this.at, this.turn] = [this.from.clone(), this.faced.clone()];
	}

	get lies(): boolean {
		return this.p?.state === 'lying';
	}

	/** Moves it on, `by` being what `carried` says of it. Returns whether it has just struck the ground. */
	update(dt: number, by: Matrix4 | null | 'gone'): boolean {
		if (this.lies || !dt) return false;
		if (!this.p) {
			if (by && by !== 'gone') {
				const now = this.from.clone().applyMatrix4(by);
				this.speed.copy(now).sub(this.at).divideScalar(dt);
				this.at.copy(now);
				const turned = new Quaternion().setFromRotationMatrix(by);
				this.turn.copy(turned).multiply(this.faced);
				const ground = this.level.ground(now, 0, now.y);
				if (new Vector3(0, 1, 0).applyQuaternion(turned).y > HOLDS && now.y > ground + HALF.y + 0.05) return false;
			}
			const over = new Vector3(0, 1, 0).applyQuaternion(this.turn).cross(new Vector3(0, -1, 0));
			this.p = { at: this.at, turn: this.turn, speed: this.speed, spin: over.multiplyScalar(-3), state: 'flying' };
		}
		const { p } = this;
		const fell = p.state === 'flying' && p.speed.y <= 0;
		tumble(p, HALF, 0, dt, this.level);
		return fell && !this.struck && (p.speed.y > 0 || p.state !== 'flying') && (this.struck = true);
	}
	private struck = false;

	/** Where its foot is, for what is drawn standing on that. */
	foot(): Vector3 {
		return new Vector3(0, -HALF.y, 0).applyQuaternion(this.turn).add(this.at);
	}
}
