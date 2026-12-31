import { Vector3 } from 'three';
import { REACH } from './foe';

/** Which side of someone is looked at: the viewer's left, right, or neither. */
export type Side = 'left' | 'right' | null;

/** How far to either side of the middle is still the middle, and how far past the body is no longer at it, in metres. */
const MIDDLE = 0.045;
const PAST = 0.6;

/** The side of whoever is looked at most squarely that `look` passes, of those whose `middles` a sword could reach. */
export function side(eye: Vector3, look: Vector3, middles: Vector3[]): Side {
	const ahead = look.clone().setY(0).normalize();
	const right = new Vector3(-ahead.z, 0, ahead.x);
	let [off, least] = [0, PAST];
	for (const m of middles) {
		const to = m.clone().sub(eye).setY(0);
		const far = to.dot(ahead);
		const over = -to.dot(right);
		if (far > 0 && to.length() < REACH + 0.5 && Math.abs(over) < least) [off, least] = [over, Math.abs(over)];
	}
	return least === PAST || least < MIDDLE ? null : off < 0 ? 'left' : 'right';
}
