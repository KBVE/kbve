import { chance } from './masonry';

export const smooth = (lo: number, hi: number, v: number): number => {
	const t = Math.min(1, Math.max(0, (v - lo) / (hi - lo)));
	return t * t * (3 - 2 * t);
};

/** Rolling ground, -1 to 1, `size` metres from rise to rise. */
export function roll(x: number, z: number, size: number, salt: number): number {
	const [u, v] = [x / size, z / size];
	const [i, j] = [Math.floor(u), Math.floor(v)];
	const [a, b] = [smooth(0, 1, u - i), smooth(0, 1, v - j)];
	const row = (k: number) => chance(i, k, salt) + (chance(i + 1, k, salt) - chance(i, k, salt)) * a;
	return (row(j) + (row(j + 1) - row(j)) * b) * 2 - 1;
}

/** A mountain by itself: where its top is, how high that is and how far out its foot, in metres. */
export interface Peak {
	id: string;
	x: number;
	z: number;
	high: number;
	wide: number;
}
/** The sun goes up and down along the valley and leans to the west, so the highest stand east, where their faces are lit. */
export const PEAKS: readonly Peak[] = [
	{ id: 'horn', x: 540, z: -70, high: 318, wide: 330 },
	{ id: 'sisters', x: 450, z: 230, high: 236, wide: 230 },
	{ id: 'sister', x: 590, z: 330, high: 262, wide: 240 },
	{ id: 'anvil', x: 470, z: -430, high: 284, wide: 300 },
	{ id: 'saddle', x: -560, z: 110, high: 268, wide: 290 },
	{ id: 'tusk', x: -520, z: -250, high: 246, wide: 250 },
	{ id: 'watcher', x: 40, z: -1010, high: 336, wide: 360 },
	{ id: 'gate', x: -60, z: 760, high: 262, wide: 300 },
	// Too far off to be walked to by whoever shares the valley.
	{ id: 'far east', x: 1330, z: 160, high: 470, wide: 560 },
	{ id: 'far south', x: -1290, z: -180, high: 430, wide: 520 },
	{ id: 'far north', x: 1090, z: -1080, high: 440, wide: 520 },
	{ id: 'far west', x: -1010, z: 1090, high: 420, wide: 500 },
	{ id: 'far end', x: 620, z: 1290, high: 430, wide: 520 },
];

/** Along the road to the second valley, as `-z`: where the pass goes up and comes down, how high it is and how much of that is kept. */
export const PASS = { up: [140, 300], down: [320, 470], high: 40, keeps: 17 } as const;
/** Where the second valley opens and closes along the road, as `-z`, and how much wider it is than the first, at its floor and its rim. */
export const VALE = { opens: [330, 450], closes: [690, 800], wider: [22, 70] } as const;

/** How high the road has climbed at a distance along it. */
export const climb = (z: number): number => (z > -PASS.up[0] ? 0 : PASS.high * smooth(...PASS.up, -z) - (PASS.high - PASS.keeps) * smooth(...PASS.down, -z));
/** How much a place along the road is in the second valley, 0 to 1. */
export const vale = (z: number): number => (z > -VALE.opens[0] ? 0 : smooth(...VALE.opens, -z) * (1 - smooth(...VALE.closes, -z)));

/** A noise with a sharp crest where it goes through nothing, 0 to 1, turned by its own angle so that no two lie along each other. */
export function crest(x: number, z: number, size: number, salt: number, sharp = 2): number {
	const [c, s] = [Math.cos(salt), Math.sin(salt)];
	const ridge = 1 - Math.abs(roll(x * c - z * s, x * s + z * c, size, salt));
	return ridge ** sharp;
}

/** How high the mountains are, over the valley's floor: long ridges with spurs down from them, and `PEAKS` over all. */
export function mountains(x: number, z: number): number {
	const [u, v] = [x + roll(x, z, 290, 111) * 80, z + roll(x, z, 290, 112) * 80];
	// It goes up to summits and down to saddles along its length.
	const spine = crest(u, v, 420, 113, 2.4) * (0.72 + 0.62 * roll(u, v, 205, 118));
	const spur = crest(u, v, 170, 114);
	const rib = crest(u, v, 66, 115);
	const rough = crest(x, z, 27, 116);
	const far = 1 + 0.3 * smooth(700, 1500, Math.hypot(x, z));
	let high = (26 + spine * 172 + spur * (0.3 + spine) * 44) * far;
	for (const p of PEAKS) {
		const [dx, dz] = [u - p.x, v - p.z];
		if (Math.abs(dx) > p.wide || Math.abs(dz) > p.wide) continue;
		const up = 1 - Math.hypot(dx, dz) / p.wide;
		// Steeper toward its top, with arms that go down from it.
		if (up > 0) high = Math.max(high, p.high * up ** 1.25 * (0.72 + 0.28 * Math.max(up, spur)));
	}
	return high + (rib * 26 + rough * 8) * smooth(10, 110, high);
}

/** Where trees stop on a slope, and where snow lies, in metres of the land. */
export const HEIGHTS = { trees: [105, 150], rock: [115, 175], snow: [170, 225] } as const;
/** How well trees grow so high up, 0 to 1. */
export const growing = (x: number, z: number, y: number): number => (y < HEIGHTS.trees[0] - 22 ? 1 : 1 - smooth(...HEIGHTS.trees, y + roll(x, z, 43, 117) * 22));
