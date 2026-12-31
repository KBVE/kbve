import { chance } from './masonry';
import { roll, smooth } from './relief';

/** The land that beds of rock come out of. */
export interface Land {
	height(x: number, z: number): number;
	road(z: number): number;
	/** What none may stand before or upon, and how far each keeps clear, in metres. */
	free: readonly { x: number; z: number; r: number }[];
}

/** One block of a bed: where its middle is in the slope, how wide and high it is, how it is turned, and how the slope leans under it. */
export interface Scar {
	x: number;
	y: number;
	z: number;
	r: number;
	yaw: number;
	own: number;
	tall: number;
	nx: number;
	nz: number;
}

/** How long a stretch of road is whose walls are worked out together, how far from the road rock comes out of them, how steep they are there, which is more than anyone climbs, how far from ground that is climbed they keep, as they stop nobody, and how wide the blocks are, in metres. */
export const SCARS = { each: 24, near: 11, far: 38, steep: [1.6, 2], clear: 0.6, least: 1.2, most: 4.4 } as const;
/** How far into the slope a block is set for how steep it is there, in its own widths, so that none hangs out over what is below. */
const SET = { least: 0.05, each: 0.13, most: 0.45 };
/** How high over the road the lowest bed is and how far each is over the last, in metres, and how many there are. */
const TIERS = { first: 4.5, apart: 7.5, many: 4 };

/** The beds of rock in the wall on one side of one stretch of road: rows of blocks that keep to a level, as beds do, and break off here and there. */
export function scars({ height, road, free }: Land, j: number, side: -1 | 1): Scar[] {
	const all: Scar[] = [];
	const middle = (j + 0.5) * SCARS.each;
	const lean = (x: number, z: number) => [(height(x + 2, z) - height(x - 2, z)) / 4, (height(x, z + 2) - height(x, z - 2)) / 4];
	const [mx, mz] = lean(road(middle) + side * 24, middle);
	if (Math.hypot(mx, mz) < 0.7) return all;
	for (let tier = 0; tier < TIERS.many; tier++) {
		const salt = 700 + tier * 10 + (side > 0 ? 5 : 0);
		let z = j * SCARS.each + chance(j, tier, salt) * 2;
		for (let n = 0; z < (j + 1) * SCARS.each; n++) {
			const own = (k: number) => chance(j * 32 + n, k, salt);
			const much = smooth(-0.25, 0.3, roll(z, tier * 40, 17, salt + 1));
			let r = SCARS.least + (SCARS.most - SCARS.least) * much * (0.35 + 0.65 * own(1));
			const at = z + r * 0.5;
			z += r * (0.95 + 0.5 * own(2));
			if (much < 0.12) continue;
			const level = height(road(at), at) + TIERS.first + tier * TIERS.apart + roll(at, tier * 40, 47, salt + 2) * 2.6 + (own(3) - 0.5) * r * 0.7;
			let d: number = SCARS.near;
			while (d < SCARS.far && height(road(at) + side * d, at) < level) d += 0.5;
			if (d <= SCARS.near || d >= SCARS.far) continue;
			const x = road(at) + side * d;
			const [gx, gz] = lean(x, at);
			const steep = Math.hypot(gx, gz);
			if (own(4) > smooth(SCARS.steep[0], SCARS.steep[1], steep)) continue;
			const up = Math.hypot(steep, 1);
			const set = () => r * Math.min(SET.most, SET.least + SET.each * steep);
			const sheer = (px: number, pz: number) => Math.hypot(...lean(px, pz)) >= SCARS.steep[0];
			const held = () => {
				const [into, out] = [set(), r + SCARS.clear];
				const [px, pz] = [x + (gx / steep) * into, at + (gz / steep) * into];
				return sheer(px, pz) && [-1, -0.5, 0, 0.5, 1].every((turn) => {
					const way = Math.atan2(gx, gz) + Math.PI + turn;
					return sheer(px + Math.sin(way) * out, pz + Math.cos(way) * out);
				});
			};
			while (r >= SCARS.least && !held()) r *= 0.85;
			if (r < SCARS.least) continue;
			const into = set();
			const [px, pz] = [x + (gx / steep) * into, at + (gz / steep) * into];
			if (free.some((f) => Math.hypot(f.x - px, f.z - pz) < f.r + r)) continue;
			all.push({ x: px, y: level, z: pz, r, yaw: Math.atan2(gx, gz) + (own(5) - 0.5) * 0.5, own: own(6), tall: 1.02 + 0.3 * own(7), nx: (-gx / up) * 0.45, nz: (-gz / up) * 0.45 });
		}
	}
	return all;
}
