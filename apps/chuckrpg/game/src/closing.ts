import { DOORS, type Leaf } from './doorways';
import { FOLK, task } from './folk';
import { walled } from './things';
import { HAMLET, indoors } from './valley';
import type { Solid } from './ways';

type House = (typeof HAMLET)[number]['house'];
/** From when until when a kind of house that is everyone's is open, or null if it never shuts. */
const HOURS: { [K in House]?: readonly [opens: number, shuts: number] | null } = {
	inn: null,
	viking_longhouse_a: [5.5, 22],
	merchants_house_half_timber_a: [8, 20],
	house_full_timber_a: [7, 21],
};
/** How far under a door's sill one still stands before it, in metres. */
const UNDER = 2;
/** How finely it is looked for when a house opens, in hours. */
const LOOKS = 0.25;

/** Whether a house of the village is shut at an hour: by its kind, or while nobody works there and all who live there sleep. One that is nobody's is open. */
export function closed(at: number, hours: number): boolean {
	const kept = HOURS[HAMLET[at].house];
	if (kept !== undefined) {
		const hour = ((hours % 24) + 24) % 24;
		return !!kept && (hour < kept[0] || hour >= kept[1]);
	}
	const [works, lives] = [FOLK.filter((v) => v.work === at), FOLK.filter((v) => v.home === at)];
	if (!works.length && !lives.length) return false;
	if (works.some((v) => task(v, hours) === 'work')) return false;
	return !lives.some((v) => (works.length ? task(v, hours) === 'home' : task(v, hours) !== 'sleep'));
}

/** The hour of the day at which a house that is shut opens. */
export function opens(at: number, hours: number): number {
	let to = Math.ceil(hours / LOOKS) * LOOKS;
	for (let n = 0; n < 24 / LOOKS && closed(at, to); n++) to += LOOKS;
	return ((to % 24) + 24) % 24;
}

/** An hour of the day as it is written. */
export const clocked = (hour: number): string => `${Math.floor(hour)}:${String(Math.round((hour % 1) * 60)).padStart(2, '0')}`;

/** How far before a leaf that is shut a place is, less than nothing within, and how far aside from the middle of its doorway. */
export function before({ x, z, way, nx, nz }: Leaf, at: { x: number; z: number }): { out: number; aside: number } {
	return { out: (at.x - x) * nx + (at.z - z) * nz, aside: Math.abs((at.x - way.x) * nz - (at.z - way.z) * nx) };
}

/** How near a doorway someone is for its door to open, in metres. */
const NEAR = 2.6;
/** Whether someone stands within, right behind a leaf: further aside may be outside, round a corner. */
function behind(leaf: Leaf, at: { x: number; z: number }): boolean {
	const { out, aside } = before(leaf, at);
	return out <= 0 && aside <= leaf.gap / 2 && Math.hypot(at.x - leaf.way.x, at.z - leaf.way.z) < NEAR;
}
/** Whether a height is of the floor a leaf is on or the ground before it, and not above or below them. */
const level = (leaf: Leaf, y: number): boolean => y >= leaf.y - UNDER && y <= leaf.y + leaf.high;
/** Whether a leaf swings for someone at a place on its floor: whoever is by it by day, and at night only who is `free` to come and go or stands right behind it. */
export function swings(leaf: Leaf, at: { x: number; y?: number; z: number }, hours: number, free: boolean): boolean {
	if (at.y !== undefined && !level(leaf, at.y)) return false;
	if (Math.hypot(at.x - leaf.way.x, at.z - leaf.way.z) >= NEAR) return false;
	return free || !closed(leaf.at, hours) || behind(leaf, at);
}

/** The leaves of each house, by its place in `HAMLET`, and further off than what from its middle nobody is in it, in metres. */
const LEAVES = HAMLET.map((_, i) => DOORS.filter((l) => l.at === i));
const WIDEST = 40;
/** How far along a wall from a door who stands under the eaves there is still before it, in metres. */
const EAVES = 12;
/** Whether a place under a house's roof is before a leaf of it, and not in a wing beside that: no wall stands along the leaf's side of the house from where the place is to the leaf. */
function porch(leaf: Leaf, at: { x: number; z: number }): boolean {
	const { way, nx, nz } = leaf;
	const off = (at.x - way.x) * nx + (at.z - way.z) * nz - 0.3;
	if (off < -0.3 || Math.hypot(at.x - way.x, at.z - way.z) > EAVES) return false;
	const by = { x: at.x - nx * off, z: at.z - nz * off };
	return !walled(HAMLET[leaf.at].walls, by, { x: way.x + nx * 0.3, z: way.z + nz * 0.3 });
}
/** Whether a place is within a house, its doorways only as far as their leaves: a leaf may hang further in than the wall's face. */
export function inside(i: number, at: { x: number; z: number }): boolean {
	if (Math.abs(HAMLET[i].x - at.x) > WIDEST || Math.abs(HAMLET[i].z - at.z) > WIDEST) return false;
	for (const l of LEAVES[i]) {
		const { out, aside } = before(l, at);
		if (aside <= l.gap / 2 && Math.hypot(at.x - l.way.x, at.z - l.way.z) < NEAR) return out <= 0;
	}
	return !!indoors(i, at.x, at.z) && !LEAVES[i].some((l) => porch(l, at));
}
/** Whether `to` is within a house that is shut to one at `at`. While a leaf of it is `ajar` they may walk in. */
export const shutOut = (at: { x: number; z: number }, to: { x: number; z: number }, hours: number, ajar?: ReadonlySet<Leaf>): boolean =>
	HAMLET.some((_, i) => inside(i, to) && !inside(i, at) && closed(i, hours) && !(ajar && LEAVES[i].some((l) => ajar.has(l))));
/** Whether the wall of a house that is shut is between two places. */
export const parted = (a: { x: number; z: number }, b: { x: number; z: number }, hours: number): boolean => shutOut(a, b, hours) || shutOut(b, a, hours);

/** The leaves within `far` of a place that are shut to who comes from without. */
export const barring = (at: { x: number; z: number }, far: number, hours: number, ajar: ReadonlySet<Leaf>): Leaf[] =>
	DOORS.filter((l) => Math.hypot(l.way.x - at.x, l.way.z - at.z) < far && !ajar.has(l) && closed(l.at, hours));
/** What a leaf that is shut takes up, across all of its doorway. */
export function shutter(leaf: Leaf): Solid {
	const { way, nx, nz, gap } = leaf;
	const { out } = before(leaf, way);
	const [x, z] = [way.x - nx * out, way.z - nz * out];
	return { a: { x: x + (nz * gap) / 2, z: z - (nx * gap) / 2 }, b: { x: x - (nz * gap) / 2, z: z + (nx * gap) / 2 }, r: 0.05 };
}

/** Stops who goes from one place to another `r` before the doors that are shut. Nobody is moved: whoever is nearer or within goes out as they like. */
export function barred(from: { x: number; z: number }, to: { x: number; y: number; z: number }, r: number, hours: number, ajar: ReadonlySet<Leaf>): void {
	for (const leaf of DOORS) {
		if (Math.abs(leaf.way.x - to.x) > 4 || Math.abs(leaf.way.z - to.z) > 4 || ajar.has(leaf) || !level(leaf, to.y)) continue;
		const [was, now] = [before(leaf, from), before(leaf, to)];
		if (was.out <= 0 || now.out >= Math.min(r, was.out) || now.aside > leaf.gap / 2 + r || !closed(leaf.at, hours)) continue;
		const back = Math.min(r, was.out) - now.out;
		to.x += leaf.nx * back;
		to.z += leaf.nz * back;
	}
}
