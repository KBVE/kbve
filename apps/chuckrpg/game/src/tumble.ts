import { Matrix4, Quaternion, Vector3 } from 'three';
import type { Footing } from './walker';

const FALL = 9.8;
const V = new Vector3();
const Q = new Quaternion();
const M = new Matrix4();

/** How far what is `half` as big each way reaches up and down from its middle, as it is turned. */
function reach(turn: Quaternion, { x, y, z }: Vector3): number {
	const e = M.makeRotationFromQuaternion(turn).elements;
	return Math.abs(e[1]) * x + Math.abs(e[5]) * y + Math.abs(e[9]) * z;
}

/** Something hard that has been knocked loose. */
export interface Tumbling {
	at: Vector3;
	turn: Quaternion;
	speed: Vector3;
	/** The way it spins about, as long as it is fast, in radians a second. */
	spin: Vector3;
	state: 'flying' | 'settling' | 'lying';
}

/** Falls, bounces, and comes to lie on its broadest side, `over` the floor. */
export function tumble(p: Tumbling, half: Vector3, over: number, dt: number, level: Pick<Footing, 'collide' | 'ground'>): void {
	p.speed.y -= FALL * dt;
	p.at.addScaledVector(p.speed, dt);
	level.collide(p.at, 0.08, p.at.y);
	const floor = level.ground(p.at, 0, p.at.y + 0.05) + over;
	if (p.state === 'flying') {
		const fast = p.spin.length();
		if (fast > 0.01) p.turn.premultiply(Q.setFromAxisAngle(V.copy(p.spin).divideScalar(fast), fast * dt));
		const low = floor + reach(p.turn, half);
		if (p.at.y > low) return;
		p.at.y = low;
		if (p.speed.y > -1.2) p.state = 'settling';
		p.speed.set(p.speed.x * 0.55, -p.speed.y * 0.28, p.speed.z * 0.55);
		p.spin.multiplyScalar(0.6);
		return;
	}
	// Over onto its broadest side, whichever way up is nearer.
	const { x, y, z } = half;
	const thin = Math.min(x, y, z);
	const up = V.set(+(x === thin), +(x !== thin && y === thin), +(x !== thin && y !== thin)).applyQuaternion(p.turn);
	const down = new Quaternion().setFromUnitVectors(up, new Vector3(0, up.y < 0 ? -1 : 1, 0));
	const left = 2 * Math.acos(Math.min(1, Math.abs(down.w)));
	const flat = left < 0.02;
	p.turn.premultiply(flat ? down : Q.identity().slerp(down, Math.min(1, (dt * (2 + 6 * (1 - left / Math.PI))) / left))).normalize();
	p.speed.set(p.speed.x * Math.exp(-6 * dt), 0, p.speed.z * Math.exp(-6 * dt));
	p.at.y = floor + reach(p.turn, half);
	if (flat) p.state = 'lying';
}
