import { describe, expect, it } from 'vitest';
import { KINDS, bole, rooting } from './tree';
import { over, road, stones, woods } from './valley';

describe('the feet of trees', () => {
	it('have roots that are stood on, and come down into the ground', () => {
		const tree = woods().find((t) => KINDS[t.kind].build !== 'bush' && Math.max(Math.abs(t.x), Math.abs(t.z)) < 100)!;
		const [first] = rooting(KINDS[tree.kind]);
		const [c, s] = [Math.cos(tree.yaw), Math.sin(tree.yaw)];
		const out = (k: number) => over(tree.x + (first.to.x * c + first.to.z * s) * tree.size * k, tree.z + (-first.to.x * s + first.to.z * c) * tree.size * k);
		expect(out(1)).toBeGreaterThan(0.05);
		expect(out(6)).toBe(0);
	});

	it('have stones about them, out of the road and of the trunk', () => {
		const all = stones();
		expect(all.length).toBeGreaterThan(50);
		const wide = KINDS.map(bole);
		const trunks = woods().filter((t) => KINDS[t.kind].build !== 'bush' && Math.max(Math.abs(t.x), Math.abs(t.z)) < 130);
		const wrong = all.filter((s) => Math.abs(s.x - road(s.z)) < 2 || trunks.some((t) => Math.hypot(t.x - s.x, t.z - s.z) < wide[t.kind] * t.size));
		expect(wrong).toEqual([]);
	});

	it('are walked up onto, never jumped', () => {
		const wide = KINDS.map(bole);
		const near = woods().filter((t) => KINDS[t.kind].build !== 'bush' && Math.max(Math.abs(t.x), Math.abs(t.z)) < 120);
		// A step at a walk on a slow screen, in metres.
		const STEP = 0.047;
		let worst = 0;
		for (const t of near)
			for (let a = 0; a < 6; a++) {
				const turn = (a / 6) * Math.PI;
				const [dx, dz] = [Math.cos(turn), Math.sin(turn)];
				const aside = wide[t.kind] * t.size + 0.35;
				let last = over(t.x - dx * 4 - dz * aside, t.z - dz * 4 + dx * aside);
				for (let k = STEP; k < 8; k += STEP) {
					const now = over(t.x + dx * (k - 4) - dz * aside, t.z + dz * (k - 4) + dx * aside);
					worst = Math.max(worst, Math.abs(now - last));
					last = now;
				}
			}
		expect(worst).toBeLessThan(0.05);
	});

	it('leave the open ground as it was', () => {
		expect(over(road(0), 0)).toBe(0);
	});
});
