import type { Spot } from './dungeon';

/** The opening, how wide its jambs are and how high its lintel is, and how far they stand out from the wall, in metres: as far on the other side, so that it is seen to go through a thick wall. Those in the valley are `DEEP`, as the door's leaves turn between them. */
export const OPEN = { w: 1.5, h: 2.2 };
export const JAMB = 0.42;
export const LINTEL = 0.42;
export const STANDS = 0.8;
export const DEEP = 1.3;
/** How far out from the wall the door hangs: its leaves clear what is seen through the opening when they are turned in. */
export const HANGS = 1.15;
/** How far in from its edge a jamb lets a shoulder by, in metres. Without that only the very middle could be walked through. */
const GIVES = 0.17;

/** The jambs of a doorway at the foot of a wall, which nobody goes through: their middles, how wide they are, and how far out. */
export const jambs = (at: Spot, yaw: number, stands = STANDS): (Spot & { w: number; d: number })[] =>
	[-1, 1].map((side) => {
		const [x, z] = [side * (OPEN.w / 2 + (JAMB + GIVES) / 2), stands / 2];
		return { x: at.x + Math.cos(yaw) * x + Math.sin(yaw) * z, z: at.z - Math.sin(yaw) * x + Math.cos(yaw) * z, w: JAMB - GIVES, d: stands };
	});
