/** What a horse makes of a slope: slower the steeper it climbs, and none too steep for it. */
import { GAITS } from './ride';
import { height } from './valley';

interface Spot {
	x: number;
	z: number;
}

/** How steep the ground is at a place, in metres to the metre. */
export const steep = (x: number, z: number): number => Math.hypot(height(x + 1, z) - height(x - 1, z), height(x, z + 1) - height(x, z - 1)) / 2;

/** The steepest ground a horse sets foot on, about 39 degrees: the road is up to 33. */
export const STEEPEST = 0.8;
/** The fastest it goes for how much the ground rises before it, in metres to the metre, and how much more of a fall slows it as much. */
const PACES: [rise: number, speed: number][] = [
	[0.15, GAITS.Gallop],
	[0.32, GAITS.Canter],
	[0.48, GAITS.Trot],
	[0.65, GAITS.Walk],
	[1, GAITS.Walk * 0.6],
];
const FALLS = 0.12;
/** How far apart its feet are from its middle, how far ahead it looks for ground too steep for it, in metres, and how hard it stops for that, in metres a second squared. */
const FEET = 0.95;
const SEES = [2, 4, 6, 9];
const STOPS = 8;
/** How far to either side of its way it goes along the foot of what is too steep, in radians. */
const SKIRTS = [0, 0.3, -0.3, 0.6, -0.6];

/** Whether it will not go from one place to one beside it. Down from where it should not be, it always will. */
export function barred(from: Spot, to: Spot): boolean {
	const there = steep(to.x, to.z);
	return there > STEEPEST && (steep(from.x, from.z) <= STEEPEST || height(to.x, to.z) > height(from.x, from.z));
}

/** How much the ground rises to where it is headed, in metres to the metre. */
export const rise = ({ x, z }: Spot, yaw: number): number => {
	const [dx, dz] = [Math.sin(yaw) * FEET, Math.cos(yaw) * FEET];
	return (height(x + dx, z + dz) - height(x - dx, z - dz)) / (2 * FEET);
};

/** The fastest it goes on from `at`, in metres a second, or anything over `wants` if it can go that fast. */
export function fastest(at: Spot, yaw: number, wants = Infinity): number {
	const up = rise(at, yaw);
	const much = up < 0 ? -up - FALLS : up;
	let most = PACES[PACES.length - 1][1];
	for (let i = 0; i < PACES.length; i++) {
		const [r, v] = PACES[i];
		if (much > r) continue;
		const [r0, v0] = PACES[Math.max(0, i - 1)];
		most = i ? v0 + ((v - v0) * (much - r0)) / (r - r0) : v;
		break;
	}
	for (const far of SEES) {
		const speed = Math.max(GAITS.Walk, Math.sqrt(2 * STOPS * (far - 1)));
		if (speed >= most || speed >= wants) break;
		if (steep(at.x + Math.sin(yaw) * far, at.z + Math.cos(yaw) * far) > STEEPEST) return speed;
	}
	return most;
}

/** Moves `at` on by `far` toward `yaw`, along the foot of ground too steep for it. Returns whether it could. */
export function tread(at: Spot, yaw: number, far: number): boolean {
	if (!far) return true;
	for (const aside of SKIRTS) {
		const go = far * Math.cos(aside);
		const to = { x: at.x + Math.sin(yaw + aside) * go, z: at.z + Math.cos(yaw + aside) * go };
		if (barred(at, to)) continue;
		[at.x, at.z] = [to.x, to.z];
		return true;
	}
	return false;
}
