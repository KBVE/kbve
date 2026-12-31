import type { Vector3 } from 'three';
import { chance } from './masonry';
import { axes } from './outcrop';
import { LOOKS, type Vein } from './vein';

/** How much of its colour an ore gives the rock over its seam, where the cracks have to be read, and beside it, and how far to the sides it has washed, in metres. */
const MUCH = { seam: 0.4, side: 0.75 };
const WASHED = 1.3;
/** Coal lies in beds between pale clay, as light, or in shade it is one more shadow: how thick the two are together, how much of that is clay at the most, how far they dip, in metres, and how much of its colour the rock has. */
const CLAY = { is: [1.08, 0.94, 0.7], thick: 0.38, share: 0.42, dip: 0.16, much: 0.72 } as const;

const smooth = (a: number, b: number, x: number) => {
	const t = Math.max(0, Math.min(1, (x - a) / (b - a)));
	return t * t * (3 - 2 * t);
};

/** How much of a place is clay, 0 to 1, `across` a vein and `up` from its foot. */
function clay(v: Vein, across: number, up: number): number {
	const at = (up + CLAY.dip * across + 0.05 * Math.sin(across * 3.1 + v.salt)) / CLAY.thick + v.salt * 0.37;
	const bed = Math.floor(at);
	const off = Math.abs(at - bed - 0.3 - 0.4 * chance(v.salt, bed, 680)) * 2;
	// Each thins out and swells along its way.
	const share = CLAY.share * (0.35 + 0.65 * chance(v.salt, bed, 681)) * (0.75 + 0.45 * Math.sin(across * 2.3 + bed * 2.1));
	return 1 - smooth(share - 0.1, share + 0.12, off);
}

/** What a vein's ore stains the rock at a place about it: a colour, as light, and how much. */
export function stain(v: Vein, at: Vector3): [r: number, g: number, b: number, much: number] {
	const { right, out } = axes(v);
	const [x, z] = [at.x - v.x, at.z - v.z];
	const [along, ahead] = [x * right.x + z * right.z, x * out.x + z * out.z];
	const across = Math.abs(along);
	const seam = (1 - smooth(0.6, 0.95, across / (v.w / 2))) * smooth(0, 0.3, ahead / v.d);
	const washed = Math.exp(-Math.max(0, across - v.w / 2) / WASHED);
	// The wall round one in a cave is not stained, and the picture there is in its own values.
	if (v.cave) return [...(LOOKS[v.ore].stain.map(Math.sqrt) as [number, number, number]), 0.85 * (1 - smooth(0.45, 0.98, across / (v.w / 2))) * smooth(-0.1, 0.35, (at.y - v.foot) / v.high) * (1 - smooth(0.6, 1, (at.y - v.foot) / v.high))];
	const pale = v.ore === 'gather-coal' ? clay(v, along, at.y - v.foot) : 0;
	const [r, g, b] = LOOKS[v.ore].stain.map((c, k) => c + (CLAY.is[k] - c) * pale);
	const much = MUCH.side + (MUCH.seam - MUCH.side) * seam;
	return [r, g, b, (much + (CLAY.much - much) * pale) * washed * (0.45 + 0.55 * smooth(0, 0.7, (at.y - v.foot) / v.high))];
}
