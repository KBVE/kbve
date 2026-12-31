import { describe, expect, it } from 'vitest';
import { BONES, COMES, GLYPHS, Glyph, LIES, LOOSE, Ossuary, Quintain, along, proof, reach } from './proofs';
import { GROUNDS } from './proving';
import { HAMLET, ground, woods } from './valley';
import { YARD } from './yard';

const DT = 1 / 60;
const dice = (seed: number) => () => (seed = (seed * 16807) % 2147483647) / 2147483647;
const over = (w: { finished: boolean; spoiled: boolean }) => w.finished || w.spoiled;

describe('the quintain', () => {
	const bout = (seed: number, waits: number) => {
		const q = new Quintain(proof('quintain'), 12, dice(seed));
		let t = 0;
		for (; t < 90 && !over(q); t += DT) {
			q.step(DT);
			if (q.t >= waits) q.parry(COMES[q.at]);
		}
		return { q, t };
	};
	it('is beaten by whoever waits for the mace and meets it', () => {
		for (let seed = 1; seed < 30; seed++) {
			const { q, t } = bout(seed, 0.75);
			expect([q.spotless, t < 30], String(seed)).toEqual([true, true]);
		}
	});
	it('strikes whoever is too soon, and whoever stands there', () => {
		expect([bout(3, 0.5).q.spoiled, bout(3, 2).q.spoiled]).toEqual([true, true]);
	});
	it('leaves time to meet one that has turned aside', () => {
		for (let seed = 1; seed < 30; seed++) {
			const q = new Quintain(proof('quintain'), 12, dice(seed));
			let since = Infinity;
			for (let t = 0; t < 60 && !over(q); t += DT) {
				since = q.step(DT) === 'turns' ? 0 : since + DT;
				if (q.t < 0.9) continue;
				expect(since).toBeGreaterThan(0.45);
				q.parry(COMES[q.at]);
			}
		}
	});
});

describe('a glyph', () => {
	/** Someone who goes along the line so fast, in metres a second, and so far to its side. */
	const draws = (speed: number, side = 0) => {
		const g = new Glyph(proof('glyph'), 12);
		let [u, at, t] = [0, 0, 0];
		for (; t < 120 && !over(g); t += DT) {
			if (g.at !== at) [u, at] = [0, g.at];
			const p = along(g.line, u);
			g.step(DT, { x: p.x + side, y: p.y + side }, true);
			u = Math.min(reach(g.line), u + speed * DT);
		}
		return { g, t };
	};
	it('is finished by a steady hand, and burns for a slow one', () => {
		const { g, t } = draws(0.4);
		expect([g.spotless, t < 30]).toEqual([true, true]);
		expect(draws(0.08).g.spoiled).toBe(true);
	});
	it('strays with whoever leaves the line', () => {
		const g = new Glyph(proof('glyph'), 12);
		g.step(DT, g.line[0], true);
		let strays = 0;
		for (let t = 0; t < 1; t += DT) strays += Number(g.step(DT, { x: 0, y: -0.5 }, true) === 'strays');
		expect(strays).toBe(1);
	});
	it('fits its slate', () => {
		for (const g of GLYPHS) for (const p of g) expect(Math.max(Math.abs(p.x), Math.abs(p.y))).toBeLessThan(0.42);
	});
});

describe('the bones', () => {
	const lays = (seed: number, knows: boolean) => {
		const o = new Ossuary(proof('ossuary'), 12, dice(seed));
		let [t, waits] = [0, 0];
		for (; t < 120 && !over(o); t += DT) {
			o.step(DT);
			if ((waits += DT) < 1.2) continue;
			waits = 0;
			o.takes(o.pointed(LOOSE[o.loose.findIndex((b) => b && (b === o.wants) === knows)] ?? { x: 9, y: 9 }));
		}
		return { o, t };
	};
	it('are laid to rest by whoever knows them', () => {
		for (let seed = 1; seed < 30; seed++) {
			const { o, t } = lays(seed, true);
			expect([o.spotless, t < 40], String(seed)).toEqual([true, true]);
		}
	});
	it('are disturbed by whoever takes another', () => {
		expect(lays(4, false).o.spoiled).toBe(true);
	});
	it('each have a place, clear of what lies loose', () => {
		for (const b of BONES) for (const l of LOOSE) expect(Math.hypot(l.x - LIES[b].x, l.y - LIES[b].y)).toBeGreaterThan(0.28);
	});
});

describe('the proving ground', () => {
	it('is level, and clear of walls, trees, the yard and one another', () => {
		for (const { x, z } of GROUNDS) {
			for (const [a, b] of [[0.6, 0], [-0.6, 0], [0, 0.6], [0, -0.6], [1.4, 0]]) expect(Math.abs(ground({ x: x + a, z: z + b }) - ground({ x, z }))).toBeLessThan(0.16);
			expect(HAMLET.some((h) => h.walls.some((w) => Math.abs(x - w.x) < w.w / 2 + 0.8 && Math.abs(z - w.z) < w.d / 2 + 0.8))).toBe(false);
			expect(woods().every((t) => Math.hypot(t.x - x, t.z - z) > 1.3)).toBe(true);
			expect(YARD.every((g) => Math.hypot(g.x - x, g.z - z) > 2.2)).toBe(true);
			expect(GROUNDS.every((g) => (g.x === x && g.z === z) || Math.hypot(g.x - x, g.z - z) > 2)).toBe(true);
		}
	});
});
