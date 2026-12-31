import { DataTexture, LinearFilter, RedFormat, RepeatWrapping, UnsignedByteType } from 'three';

/** The map of prints pressed into the ground: how many texels a side, and how many metres it spans before it comes round again. A texel is 3 cm, as the old machines would draw a heel. */
export const PRINTS = { side: 1024, span: 32, reach: 14 } as const;
const TEXEL = PRINTS.span / PRINTS.side;
/** How long a print takes to fill in again, in seconds, and in how many slices of rows it is worn away a frame at a time. */
const FILLS = 420;
const SLICES = 64;

/** How a foot of each kind lies: its length and width in metres, and how far either side of the walker's line the feet fall. A hoof and a paw are rounder. */
export const FEET = {
	boot: { long: 0.27, wide: 0.1, apart: 0.11, deep: 1 },
	hoof: { long: 0.13, wide: 0.12, apart: 0.16, deep: 1 },
	paw: { long: 0.07, wide: 0.06, apart: 0.07, deep: 0.7 },
} as const;
export type Foot = keyof typeof FEET;

/** Prints pressed into the ground near the player, laid where each foot comes down and filling in again over some minutes. */
export class Prints {
	readonly data = new Uint8Array(PRINTS.side * PRINTS.side);
	readonly texture = new DataTexture(this.data, PRINTS.side, PRINTS.side, RedFormat, UnsignedByteType);
	private slice = 0;
	private wear = 0;
	/** Whether a foot has come down since the map last went up, and whether it has only worn. */
	private pressed = false;
	private worn = false;
	private since = 0;

	constructor() {
		this.texture.wrapS = this.texture.wrapT = RepeatWrapping;
		this.texture.magFilter = this.texture.minFilter = LinearFilter;
		this.texture.needsUpdate = true;
	}

	/** Presses one foot into the ground at `x`, `z`, its toe toward `yaw`: a sole and a heel for a boot, a round cup for a hoof, a pad for a paw. */
	press(x: number, z: number, yaw: number, foot: Foot): void {
		const { long, wide, deep } = FEET[foot];
		const [c, s] = [Math.cos(yaw), Math.sin(yaw)];
		const r = Math.ceil(Math.max(long, wide) / TEXEL);
		const [ci, cj] = [Math.floor(x / TEXEL), Math.floor(z / TEXEL)];
		for (let j = -r; j <= r; j++)
			for (let i = -r; i <= r; i++) {
				const [dx, dz] = [(ci + i + 0.5) * TEXEL - x, (cj + j + 0.5) * TEXEL - z];
				// Along the foot toward its toe, and across it.
				const [along, across] = [dx * s + dz * c, dx * c - dz * s];
				const [u, v] = [along / (long / 2), across / (wide / 2)];
				let depth = 0;
				if (foot === 'boot') {
					// A sole and a heel, with the arch between them pressed less.
					const sole = u > -0.1 ? 1 - ((u - 0.4) / 0.62) ** 2 - (v / (1 - 0.15 * u)) ** 2 : -1;
					const heel = u < -0.35 ? 1 - ((u + 0.68) / 0.32) ** 2 - (v * 1.2) ** 2 : -1;
					depth = Math.max(sole, heel) > 0 ? 1 : 0;
				} else if (foot === 'hoof') depth = u * u + v * v < 1 && !(u > 0.3 && Math.abs(v) < 0.18) ? 1 : 0;
				else depth = u * u + v * v < 1 ? 1 : 0;
				if (!depth) continue;
				const k = (((cj + j) & (PRINTS.side - 1)) * PRINTS.side + ((ci + i) & (PRINTS.side - 1)));
				this.data[k] = Math.max(this.data[k], Math.round(255 * deep));
			}
		this.pressed = true;
	}

	/** Wears every print a little shallower, a slice of the rows each time, and hands the map over if it has changed. */
	fill(dt: number): void {
		this.wear += (dt * 255 * SLICES) / FILLS;
		const by = Math.floor(this.wear);
		if (by > 0) {
			this.wear -= by;
			const rows = PRINTS.side / SLICES;
			const [from, to] = [this.slice * rows * PRINTS.side, (this.slice + 1) * rows * PRINTS.side];
			for (let k = from; k < to; k++) if (this.data[k]) this.data[k] = Math.max(0, this.data[k] - by), (this.worn = true);
			this.slice = (this.slice + 1) % SLICES;
		}
		// The whole map goes up at once: as soon as a foot comes down, but for wear only now and then.
		this.since += dt;
		if (this.pressed || (this.worn && this.since > 2)) (this.texture.needsUpdate = true), (this.pressed = this.worn = false), (this.since = 0);
	}
}

export const prints = new Prints();
/** For the ground's shader. */
export const printed = { uPrints: { value: prints.texture } };
