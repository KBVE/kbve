import { DOWNS, UPS } from './clock';
import { SCARS, scars } from './scars';
import { OUTCROPS, height, road, shore, type Boulder } from './valley';

const FREE = OUTCROPS.map(({ x, z, w }) => ({ x, z, r: w / 2 + 3 }));

/** A block of a bed, which is never seen from close by. */
export interface Bed extends Boulder {
	bed: true;
}

/** The blocks of the beds of rock beside the road within `out` of a place along x and z. They are only drawn: nobody gets to where one is, but by falling past it. */
export function strata(at: { x: number; z: number }, out = 500): Bed[] {
	const all: Bed[] = [];
	for (let j = Math.floor((at.z - out) / SCARS.each) - 1; j <= Math.floor((at.z + out) / SCARS.each) + 1; j++)
		for (const side of [-1, 1] as const)
			for (const b of scars({ height, road, free: FREE }, j, side))
				if (Math.max(Math.abs(b.x - at.x), Math.abs(b.z - at.z)) <= out && shore(b.x, b.z) > b.r + 6) all.push({ ...b, from: UPS, to: DOWNS, sunk: 0, bed: true });
	return all;
}
