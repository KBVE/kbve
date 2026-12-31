import type { Spot } from './dungeon';
import { home } from './horse';
import { NIGHTS } from './raid';
import { ALTAR, BARROWS, height, road, woods } from './valley';

/** How far out it is looked for, how near the altar and the herd it may be, and how far from the road, in metres. */
const OUT = 112;
const FROM = [55, 105];
const HERD = 45;
const ROAD = 22;
/** How far about it trees are counted, and how much room it needs about itself, in metres. */
const GROVE = 16;
const ROOM = 3;

const steep = (x: number, z: number) => Math.hypot(height(x + 1, z) - height(x - 1, z), height(x, z + 1) - height(x, z - 1)) / 2;

/** Where the wolves keep: a clearing in the thickest grove a long walk from the altar, the herd and the road. */
export const DEN = (() => {
	const trees = woods();
	let best = { x: 0, z: 0, score: -Infinity };
	for (let x = -OUT; x <= OUT; x += 4)
		for (let z = -OUT; z <= OUT; z += 4) {
			const altar = Math.hypot(x - ALTAR.x, z - ALTAR.z);
			if (altar < FROM[0] || altar > FROM[1] || Math.hypot(x - home.x, z - home.z) < HERD || Math.abs(x - road(z)) < ROAD) continue;
			if (BARROWS.some((b) => Math.hypot(b.x - x, b.z - z) < 20) || steep(x, z) > 0.3) continue;
			let [grove, nearest] = [0, Infinity];
			for (const t of trees) {
				const far = Math.hypot(t.x - x, t.z - z);
				if (far < GROVE) grove++;
				nearest = Math.min(nearest, far - 1.5 * t.size);
			}
			if (nearest < ROOM) continue;
			if (grove > best.score) best = { x, z, score: grove };
		}
	return { x: best.x, z: best.z };
})();

/** Every den, and how many wolves have each. The second is in a grove by the tarn. Saves know a wolf by its place among all of them, so more go last. */
export const DENS: readonly { x: number; z: number; many: number }[] = [{ ...DEN, many: 3 }, { x: -154, z: -632, many: 4 }];

/** Where the first pack keeps on nights without a raid, at the end of the village those who come home pass, and from which hour until which. */
export const HAUNT: Spot = { x: 15, z: 68 };
export const PROWLS = [18, 22.5] as const;

/** Where the pack of den `d` keeps at that hour. */
export function keeps(d: number, hours: number): Spot {
	const [night, hour] = [Math.floor(hours / 24), hours % 24];
	return d === 0 && night % NIGHTS !== 0 && hour >= PROWLS[0] && hour < PROWLS[1] ? HAUNT : DENS[d];
}
