import { describe, expect, it } from 'vitest';
import { RINGS, THINS, apart, bands, blade, spare } from './blades';
import { spots } from './brush';

describe('blades of grass', () => {
	it('have every corner in use, and end in one tip', () => {
		for (const { bends } of RINGS) {
			const { corner, index } = blade(bends);
			expect(new Set(index).size).toBe(corner.length / 3);
			expect(index.length / 3).toBe(bends * 2 - 1);
			expect(corner.slice(-3)).toEqual([0, 1, 0]);
		}
	});

	it('are handed from ring to ring with none between them left', () => {
		RINGS.forEach(({ from, every }, i) => {
			if (!i) return;
			expect(from).toBe(RINGS[i - 1].to);
			expect([1, 2]).toContain(every / RINGS[i - 1].every);
		});
		// Those between the blades of the next grid are gone before that grid begins.
		THINS.slice(0, -1).forEach(([, gone], kind) => expect(gone).toBeLessThanOrEqual(RINGS.find((r) => r.every > 2 ** kind)!.from));
	});

	it('are each on a spot their ring draws, wherever whoever looks stands and however far a blade strays from its spot', () => {
		const EACH = apart(1);
		RINGS.forEach(({ from, to, every }) => {
			const [each, past] = [apart(every), spare(every)];
			const cuts = bands(from, to, past);
			const drawn = new Set([...(from ? [] : spots(each, 0, cuts[0]).flat()), ...cuts.slice(1).flatMap((end, b) => spots(each, cuts[b], end).flat())].map(([x, z]) => `${x},${z}`));
			for (const [cx, cz] of [[0.01, 0.02], [0.073, 0.149], [5.31, -2.27], [-0.6, 0.59]]) {
				const [bx, bz] = [Math.floor(cx / each), Math.floor(cz / each)];
				const half = Math.ceil((to + 1) / each);
				for (let z = -half; z <= half; z++)
					for (let x = -half; x <= half; x++) {
						const [sx, sz] = [(bx + x) * every, (bz + z) * every];
						const bits = (sx | sz) & 7;
						const kind = bits & 1 ? 0 : bits & 2 ? 1 : bits & 4 ? 2 : 3;
						for (const [jx, jz] of [[0, 0], [1, 0], [0, 1], [1, 1], [0.5, 0.5]]) {
							const far = Math.hypot((sx + jx * 2 ** kind) * EACH - cx, (sz + jz * 2 ** kind) * EACH - cz);
							if (far >= from && far < to) expect(drawn.has(`${x},${z}`), `${from}-${to} at ${far.toFixed(2)}`).toBe(true);
						}
					}
			}
		});
	});
});
