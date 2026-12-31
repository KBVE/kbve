import { describe, expect, it } from 'vitest';
import { Binding, DRILLS, LIGHTS, MARKS, Pell, Wisp, drill, type Drill } from './drills';

const DT = 1 / 60;
const dice = (seed: number) => () => (seed = (seed * 16807) % 2147483647) / 2147483647;

it('is a row of each of the three skills of war, that teaches a beginner and nobody for long', () => {
	for (const of of Object.keys(DRILLS) as Drill[]) {
		const a = drill(of);
		expect([a.required_level, a.inputs, a.outputs], of).toEqual([0, undefined, undefined]);
		expect(a.outgrown_level!, of).toBeLessThan(20);
	}
});

describe('a bout at the pell', () => {
	/** Someone who strikes what is lit after so long, and leaves feints alone or not. */
	const bout = (seed: number, after: number, minds = true) => {
		const p = new Pell(drill('pell'), 0, dice(seed));
		let seen = 0;
		for (let t = 0; t < 90 && !p.finished && !p.spoiled; t += DT) {
			seen = p.left > 0.99 ? 0 : seen + DT;
			if (p.step(DT)) seen = 0;
			if (seen >= after && !(p.feint && minds)) [seen] = [0, p.strike(MARKS[p.at])];
		}
		return p;
	};
	it('is won by whoever strikes what is lit in good time and lets a feint go', () => {
		for (let seed = 1; seed < 20; seed++) expect(bout(seed, 0.45).spotless).toBe(true);
	});
	it('is lost by the slow and by whoever strikes at all they see', () => {
		expect(bout(3, 2).spoiled).toBe(true);
		let lost = 0;
		for (let seed = 1; seed < 20; seed++) lost += Number(!bout(seed, 0.45, false).spotless);
		expect(lost).toBeGreaterThan(14);
	});
	it('counts a blow beside the mark as a flaw', () => {
		const p = new Pell(drill('pell'), 0, dice(2));
		expect([p.strike({ x: 0.5, y: 0.5 }), p.flaws]).toEqual(['wide', 1]);
	});
});

describe('holding a wisp', () => {
	/** A mind that follows it so fast, in metres a second. */
	const follows = (seed: number, fast: number) => {
		const w = new Wisp(drill('wisp'), 0, dice(seed));
		const p = { x: 0, y: 0 };
		for (let t = 0; t < 90 && !w.finished && !w.spoiled; t += DT) {
			const [dx, dy] = [w.at.x - p.x, w.at.y - p.y];
			const k = Math.min(1, (fast * DT) / (Math.hypot(dx, dy) || 1));
			[p.x, p.y] = [p.x + dx * k, p.y + dy * k];
			w.step(DT, p, true);
		}
		return w;
	};
	it('spends it for a mind that follows, and loses it for one that does not', () => {
		for (let seed = 1; seed < 20; seed++) expect([follows(seed, 1.4).spotless, follows(seed, 0.05).spoiled]).toEqual([true, true]);
	});
	it('stays within its ring', () => {
		const w = new Wisp(drill('wisp'), 0, dice(5));
		for (let k = 0; k < 6000; k++) {
			w.flaws = 0;
			w.step(DT, null, false);
			expect(Math.hypot(w.at.x, w.at.y)).toBeLessThan(0.6);
		}
	});
});

describe('binding the restless', () => {
	it('keeps all for whoever turns to the one that is furthest out, and loses them for whoever minds one', () => {
		for (let seed = 1; seed < 20; seed++) {
			const [b, one] = [new Binding(drill('bones'), 0, dice(seed)), new Binding(drill('bones'), 0, dice(seed))];
			let [at, since] = [0, 0];
			for (let t = 0; t < 90 && !b.finished; t += DT) {
				// It takes a moment to turn from one to another.
				if ((since += DT) > 0.5 && b.out[at] < 0.15) [at, since] = [b.out.indexOf(Math.max(...b.out)), 0];
				b.step(DT, since > 0.3 ? at : null);
				one.step(DT, 0);
			}
			expect([b.spotless, one.spotless, b.out.length]).toEqual([true, false, LIGHTS]);
		}
	});
});
