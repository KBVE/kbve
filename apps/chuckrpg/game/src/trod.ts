import type { Spot } from './dungeon';

/** How many squares of the land the map remembers each way, and how wide one is, in metres. */
export const LAND = { n: 128, cell: 32 } as const;
/** The low corner of the first of them, along both ways. */
export const CORNER = (-LAND.n / 2) * LAND.cell;
/** How far about them someone takes in the land, in metres. */
const SEES = 190;
/** What everyone who lives there knows: the first valley. */
const HOME = { x: [-230, 230], z: [-190, 300] } as const;

/** As much of the land as the player has been about: 255 for each square of it, row by row, and 0 for the rest. */
export class Trod {
	readonly data = new Uint8Array(LAND.n ** 2);
	/** Goes up whenever there is more of it. */
	version = 0;
	private last = '';

	constructor(kept?: string) {
		this.each((x, z) => x > HOME.x[0] && x < HOME.x[1] && z > HOME.z[0] && z < HOME.z[1]);
		if (!kept) return;
		try {
			const bits = Uint8Array.from(atob(kept), (c) => c.charCodeAt(0));
			if (bits.length * 8 === this.data.length) for (let i = 0; i < this.data.length; i++) if (bits[i >> 3] & (1 << (i & 7))) this.data[i] = 255;
		} catch {
			// One that cannot be read is as good as none.
		}
	}

	/** An eighth of a byte to each square. */
	get kept(): string {
		const bits = new Uint8Array(this.data.length / 8);
		this.data.forEach((v, i) => v && (bits[i >> 3] |= 1 << (i & 7)));
		return btoa(String.fromCharCode(...bits));
	}

	private each(within: (x: number, z: number) => boolean): void {
		for (let j = 0, i = 0; j < LAND.n; j++)
			for (let k = 0; k < LAND.n; k++, i++) {
				if (this.data[i] || !within(CORNER + (k + 0.5) * LAND.cell, CORNER + (j + 0.5) * LAND.cell)) continue;
				this.data[i] = 255;
				this.version++;
			}
	}

	knows({ x, z }: Spot): boolean {
		const [i, j] = [Math.floor((x - CORNER) / LAND.cell), Math.floor((z - CORNER) / LAND.cell)];
		return i >= 0 && j >= 0 && i < LAND.n && j < LAND.n && this.data[j * LAND.n + i] > 0;
	}

	see(at: Spot): void {
		const here = `${Math.floor(at.x / 8)},${Math.floor(at.z / 8)}`;
		if (here === this.last) return;
		this.last = here;
		this.each((x, z) => Math.hypot(x - at.x, z - at.z) < SEES);
	}
}
