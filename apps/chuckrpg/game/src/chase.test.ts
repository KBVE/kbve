import { expect, it, vi } from 'vitest';

type P = { x: number; z: number };
type Box = P & { w: number; d: number };
const made = vi.hoisted(() => ({ boxes: [] as { x: number; z: number; w: number; d: number }[] }));
/** Keeps a place `r` off the boxes. */
const out = vi.hoisted(() => (at: { x: number; z: number }, r: number) => {
	for (let n = 0; n < 3; n++)
		for (const b of made.boxes) {
			const [cx, cz] = [Math.max(b.x - b.w / 2, Math.min(b.x + b.w / 2, at.x)), Math.max(b.z - b.d / 2, Math.min(b.z + b.d / 2, at.z))];
			const [dx, dz] = [at.x - cx, at.z - cz];
			const far = Math.hypot(dx, dz);
			if (far >= r) continue;
			if (far > 1e-9) {
				[at.x, at.z] = [cx + (dx / far) * r, cz + (dz / far) * r];
				continue;
			}
			const [pu, pv] = [b.w / 2 + r - Math.abs(at.x - b.x), b.d / 2 + r - Math.abs(at.z - b.z)];
			if (pu < pv) at.x += Math.sign(at.x - b.x || 1) * pu;
			else at.z += Math.sign(at.z - b.z || 1) * pv;
		}
});
vi.mock('./horse', async (real) => ({
	...(await real<typeof import('./horse')>()),
	unhoused: () => {},
	clear: (a: P, b: P) => {
		const n = Math.ceil(Math.hypot(b.x - a.x, b.z - a.z) / 0.25);
		for (let i = 1; i <= n; i++) {
			const p = { x: a.x + ((b.x - a.x) * i) / n, z: a.z + ((b.z - a.z) * i) / n };
			const q = { ...p };
			out(q, 0.85);
			if (Math.hypot(q.x - p.x, q.z - p.z) > 1e-6) return false;
		}
		return true;
	},
	seekPath: function* () { return null; },
}));
vi.mock('./slope', async (real) => ({
	...(await real<typeof import('./slope')>()),
	fastest: () => Infinity,
	tread: (at: P, yaw: number, far: number) => (([at.x, at.z] = [at.x + Math.sin(yaw) * far, at.z + Math.cos(yaw) * far]), true),
}));
vi.mock('./valley', async (real) => {
	const valley = await real<typeof import('./valley')>();
	return { ...valley, built: out, footing: { ...valley.footing, collide: out } };
});

import { Chase } from './chase';
import { GIRTH, type Horse } from './horse';
import { mounted, ride } from './ride';
import { turns } from './search';

const box = (x0: number, x1: number, z0: number, z1: number): Box => ({ x: (x0 + x1) / 2, z: (z0 + z1) / 2, w: x1 - x0, d: z1 - z0 });
/** A yard `w` wide and `d` deep whose shut end is toward +z. */
const yard = (w: number, d: number) => [box(-w / 2 - 1, -w / 2, -d, 0), box(w / 2, w / 2 + 1, -d, 0), box(-w / 2 - 1, w / 2 + 1, 0, 1)];
const lane = (w: number, d: number) => [box(-w / 2 - 6, -w / 2, -d / 2, d / 2), box(w / 2, w / 2 + 6, -d / 2, d / 2)];

it.each<[string, Box[], P, P]>([
	['a house', [box(-12, 9, -4, 4)], { x: 0.5, z: -8 }, { x: 0, z: 12 }],
	['a narrow yard', yard(2.6, 8), { x: 0, z: -2 }, { x: 0, z: 10 }],
	['a yard', yard(4, 10), { x: 0, z: -3 }, { x: 2, z: 12 }],
	['a lane', lane(2.6, 16), { x: 0, z: 0 }, { x: 14, z: 1 }],
	['a corner', [box(-10, 0, 0, 1), box(-1, 0, -10, 0), box(-10, -9, -4, 0)], { x: -3, z: -3 }, { x: 6, z: 6 }],
])('has a rider come round %s to one who waits beyond it, though no way there is found', (_, boxes, start, goal) => {
	made.boxes = boxes;
	const lead = { x: goal.x, z: goal.z + 3.2, yaw: 0 } as Horse;
	const by = { ...mounted(0), speed: 0 };
	for (const rate of [30, 60])
		for (const own of [0, 1]) {
			const chase = new Chase();
			const h = { ...start, own, yaw: 0 } as Horse;
			const r = mounted(0);
			let took = 0;
			for (; took < 20; took += 1 / rate) {
				turns.frame();
				ride(r, 1 / rate, chase.reins(h, r, lead, by, 1 / rate));
				h.yaw = r.yaw;
				h.x += (Math.sin(r.yaw) * r.speed) / rate;
				h.z += (Math.cos(r.yaw) * r.speed) / rate;
				out(h, GIRTH);
				const to = chase.place(h, lead, by);
				if (Math.hypot(to.x - h.x, to.z - h.z) < 2.5) break;
			}
			expect(took, `seconds at ${rate} frames, rider ${own}`).toBeLessThan(12);
		}
});

it('has a rider stand, and not ride off, where the player can not be come to at all', () => {
	const goal = { x: 0, z: 0 };
	made.boxes = [box(-6, 6, 4, 5), box(-6, 6, -5, -4), box(-6, -5, -5, 5), box(5, 6, -5, 5)];
	const lead = { ...goal, z: goal.z + 3.2, yaw: 0 } as Horse;
	const by = { ...mounted(0), speed: 0 };
	for (const own of [0, 1])
		for (const start of [{ x: 0, z: -14 }, { x: 16, z: 3 }]) {
			const chase = new Chase();
			const h = { ...start, own, yaw: 0 } as Horse;
			const r = mounted(0);
			let [most, late] = [0, 0];
			for (let t = 0; t < 60; t += 1 / 30) {
				turns.frame();
				const was = { x: h.x, z: h.z };
				ride(r, 1 / 30, chase.reins(h, r, lead, by, 1 / 30));
				h.yaw = r.yaw;
				h.x += (Math.sin(r.yaw) * r.speed) / 30;
				h.z += (Math.cos(r.yaw) * r.speed) / 30;
				out(h, GIRTH);
				most = Math.max(most, Math.hypot(h.x, h.z) - Math.hypot(start.x, start.z));
				if (t > 50) late += Math.hypot(h.x - was.x, h.z - was.z);
			}
			expect(most, 'metres farther off than it began').toBeLessThan(16);
			expect(late, 'metres it still goes after 50 s').toBeLessThan(2);
		}
});
