import { buried, footing, storey } from './valley';
import { RADIUS, Walker, stood } from './walker';

type At = { x: number; y: number; z: number };

/** How far one gets who is not shut in, in metres, how near each other two places are one, along the ground and in height, and how many ways are tried from each. */
const LEAVES = 1.5;
const SAME = [0.5, 0.25];
const WAYS = 8;
// Longer ones get by what stops a quick screen's.
const TICK = 1 / 120;
/** How tall they are, in metres. */
const TALL = 1.6;
/** How many steps are gone one way at the most, and in all. */
const TRIES = 120;
const SEEKS = 80_000;
/** How many of them are done before a frame has to be drawn. */
const FRAME = 500;
/** How far off, and at how many places about it, room is looked for on a floor, in metres. */
const RINGS = Array.from({ length: 17 }, (_, ring) => ring * 0.5);
const ABOUT = 12;

const gap = (a: At, b: At): number => Math.hypot(a.x - b.x, a.z - b.z);

/** Whether a house's floor is so close over feet that nobody is there: they only get about there as what pushes them out of it has them. */
function beneath(feet: At): boolean {
	if (!buried(feet)) return false;
	const y = footing.ground(feet, 0, storey(feet)!);
	return !buried({ ...feet, y }) && y - feet.y < TALL;
}

/** Whether one gets away from a place on foot, by a winding way too, to where no house's floor is over them. */
function* leaves(from: At, winding = true): Generator<void, boolean> {
	const places = [from];
	let left = SEEKS;
	for (const place of places) {
		for (let way = 0; way < WAYS; way++) {
			const feet = new Walker(place.x, place.z, footing);
			feet.y = place.y;
			const [dx, dz] = [Math.sin((way * 2 * Math.PI) / WAYS), Math.cos((way * 2 * Math.PI) / WAYS)];
			for (let t = 0; t < TRIES && left-- > 0; t++) {
				if (left % FRAME === 0) yield;
				const was = { x: feet.x, y: feet.y, z: feet.z };
				feet.step(TICK, dx, dz);
				if (beneath(feet)) break;
				if (gap(feet, from) > LEAVES && !buried(feet)) return true;
				if (winding && feet.grounded && places.every((p) => gap(feet, p) >= SAME[0] || Math.abs(feet.y - p.y) >= SAME[1])) places.push({ x: feet.x, y: feet.y, z: feet.z });
				if (gap(feet, was) < 0.005) break;
			}
		}
	}
	return false;
}

/** Whether there is room to stand at a place, but for as much as one is pushed there, in metres. */
function roomy(at: At, by: number): boolean {
	const to = { x: at.x, z: at.z };
	footing.collide(to, RADIUS, at.y);
	return Math.hypot(to.x - at.x, to.z - at.z) <= by;
}
/** How far who stood there may be off by the way that is written. */
const ROUGH = 0.05;

/** Where one begins who was last at a place in the valley, at `y` if that is known: there, but nobody under a house's floor who could not walk out from there, nor who may as well have been on it. It may be found over some frames. */
export function* enters(at: { x: number; z: number }, y?: number): Generator<void, At> {
	const [floor, there] = [storey(at), { x: at.x, y: stood(footing, at, y), z: at.z }];
	if (floor === null || !buried(there)) return there;
	const on = ({ x, z }: { x: number; z: number }): At => ({ x, y: footing.ground({ x, z }, 0, floor), z });
	function* holds(to: At): Generator<void, boolean> {
		return storey(to) === floor && !buried(to) && roomy(to, 1e-3) && (yield* leaves(to, false));
	}
	if (!Number.isFinite(y) && (yield* holds(on(at)))) return on(at);
	if (!beneath(there) && roomy(there, ROUGH) && (yield* leaves(there))) return there;
	for (const far of RINGS)
		for (let i = 0; i < ABOUT; i++) {
			const way = (i / ABOUT) * 2 * Math.PI;
			const to = on({ x: at.x + Math.sin(way) * far, z: at.z + Math.cos(way) * far });
			if (yield* holds(to)) return to;
		}
	return there;
}
/** The same, all at once. */
export function entered(at: { x: number; z: number }, y?: number): At {
	const found = enters(at, y);
	for (;;) {
		const { done, value } = found.next();
		if (done) return value;
	}
}
