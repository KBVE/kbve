import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { BACK, Felling, GROWS, bends, felling, growing, grown, logs, picked, sided, snaps, strokes, topples } from './felling';
import { KINDS } from './tree';
import { carved, reaches, type Foot } from './trunk';

const face = (f: Felling) => {
	while (!f.notched) {
		const above = f.high <= f.low;
		f.strike('face', f.lip(above) * (above ? 1 : -1));
	}
};
const rocked = (f: Felling) => {
	for (let k = 0; k < 2000 && f.rocks < 0.95; k++) f.rock(0.01);
};

describe('felling a tree', () => {
	it('opens a notch from above and below by turns, then falls to the cut behind it', () => {
		const f = new Felling(3);
		expect(f.strike('face', f.lip(true))).toBe('chips');
		expect(f.strike('face', -f.lip(false))).toBe('chips');
		face(f);
		expect([f.high, f.low]).toEqual([3, 3]);
		expect(f.strike('back', BACK)).toBe('cuts');
		rocked(f);
		expect(f.strike('back', BACK)).toBe('cuts');
		expect(f.strike('back', BACK)).toBe('falls');
		expect(f.spotless).toBe(true);
		expect(f.twists(1)).toBe(0);
	});

	it('sticks when cut twice from one side, and leaves a scar where it goes wide', () => {
		const f = new Felling(3);
		f.strike('face', f.lip(true));
		expect(f.strike('face', f.lip(true))).toBe('sticks');
		expect(f.strike('face', 0.5)).toBe('wide');
		expect(f.strike('aside', 0, 1.4)).toBe('wide');
		expect(f.scars).toHaveLength(2);
		expect(f.flaws).toBe(3);
		face(f);
		expect(f.strike('face', 0.05)).toBe('deep');
		expect(f.spotless).toBe(false);
	});

	it('is not cut from behind before it is notched, nor while it leans back on the axe', () => {
		const f = new Felling(2);
		expect(f.strike('back', BACK)).toBe('wide');
		face(f);
		f.strike('back', BACK);
		for (let k = 0; k < 2000 && f.rocks > -0.9; k++) f.rock(0.01);
		expect(f.strike('back', BACK)).toBe('pinched');
		expect(f.down).toBe(false);
	});

	it('forgives a master more than a beginner', () => {
		const [first, last] = [new Felling(2, 0), new Felling(2, 1)];
		expect(last.near).toBeGreaterThan(first.near);
		expect(last.opens).toBeLessThan(first.opens);
		expect(snaps(1).high - snaps(1).low).toBeGreaterThan(snaps(0).high - snaps(0).low);
	});

	it('takes more strokes and gives more logs the thicker it is, fewer for each flaw and never none', () => {
		const oak = felling({ kind: KINDS.findIndex((k) => k.build === 'spreading') });
		expect(felling({ kind: KINDS.findIndex((k) => k.build === 'upright') }).ref).toBe('fell-elm');
		for (const kind of KINDS.keys()) if (KINDS[kind].ash) expect(felling({ kind }).outputs![0].item_ref).toBe('ash-log');
		expect(KINDS.filter((k) => k.ash)).toHaveLength(3);
		expect(strokes(oak, 0.7)).toBeGreaterThan(strokes(oak, 0.15));
		expect(logs(oak, 0.7, 0)).toBe(6);
		expect(logs(oak, 0.2, 0)).toBeLessThan(6);
		expect(logs(oak, 0.7, 2)).toBe(4);
		expect(logs(oak, 0.2, 50)).toBe(1);
	});

	it('knows the side it falls to from the one behind', () => {
		expect(sided(1, 0, 0.5, 0.1)).toBe('face');
		expect(sided(1, 0, -0.5, 0.1)).toBe('back');
		expect(sided(1, 0, 0, 0.5)).toBe('aside');
	});

	it('comes down faster and faster, and lies still', () => {
		let [at, pace, t] = [0.02, 0, 0];
		for (; t < 20 && (at < 1.5 || pace); t += 1 / 60) {
			const was = topples(at, pace, 1.5, 1 / 60);
			[at, pace] = [was.at, was.landed && Math.abs(was.pace) < 0.08 ? 0 : was.pace];
			expect(at).toBeLessThanOrEqual(1.5);
		}
		expect(t).toBeGreaterThan(1);
		expect(t).toBeLessThan(7);
	});

	it('gives a twig that snaps clean only in its band', () => {
		const band = snaps(0);
		expect(picked(0.3, band)).toBe('springs');
		expect(picked(0.7, band)).toBe('snaps');
		expect(picked(0.95, band)).toBe('tears');
		expect(bends(0.5, 0.1) - 0.5).toBeGreaterThan(bends(0, 0.1));
	});

	it('is kept for as long as it has yet to grow', () => {
		const all = grown({ '1.0,2.0': 30.2, '3.0,4.0': 1e9, '5.0,6.0': -1 });
		expect([...all]).toEqual([['1.0,2.0', 30.2], ['3.0,4.0', GROWS]]);
		expect(growing(all)).toEqual({ '1.0,2.0': 31, '3.0,4.0': GROWS });
		expect(grown(undefined).size).toBe(0);
	});
});

describe('a trunk that is cut', () => {
	const r = 0.4;
	const rings: Foot['rings'] = [-0.5, 0.8, 1.6, 2.4].map((y) =>
		Array.from({ length: 13 }, (_, k) => {
			const a = (k / 12) * Math.PI * 2;
			const normal = new Vector3(Math.cos(a), 0, Math.sin(a));
			return { at: normal.clone().multiplyScalar(r).setY(y), normal, lie: [k, y] as [number, number], grain: [0, 0, 0] as [number, number, number] };
		}),
	);
	const foot: Foot = { rings, middle: new Vector3(0, 0.82, 0), r };
	const cut = (f: Felling) => carved(foot, new Vector3(1, 0, 0), 0.82, f);
	const most = (g: { getAttribute(n: string): { array: ArrayLike<number> } }, axis: number, keep: (x: number, y: number) => boolean) => {
		const at = g.getAttribute('position').array;
		let far = -Infinity;
		for (let i = 0; i < at.length; i += 3) if (keep(at[i], at[i + 1])) far = Math.max(far, at[i + axis]);
		return far;
	};

	it('is bark all round until it is struck, but for the line scored where the cut goes', () => {
		const { low, high } = cut(new Felling(3));
		expect(low.bark.getAttribute('position').count).toBeGreaterThan(5 * low.wood.getAttribute('position').count);
		expect(high.wood.getAttribute('position').count).toBe(0);
	});

	it('opens on the side it falls to, deepest at the heart of the cut, and thinly behind', () => {
		const f = new Felling(3);
		face(f);
		f.strike('back', BACK);
		expect(reaches(f, r, 0).ahead).toBeCloseTo(r * 0.3);
		expect(reaches(f, r, 0.1).ahead).toBeGreaterThan(reaches(f, r, 0).ahead);
		expect(reaches(f, r, 0.4).ahead).toBe(Infinity);
		expect(reaches(f, r, BACK).behind).toBeLessThan(r);
		expect(reaches(f, r, 0.2).behind).toBe(Infinity);
		expect(most(cut(f).low.wood, 0, (_, y) => Math.abs(y - 0.82) < 0.012)).toBeLessThan(r * 0.55);
	});

	it('has an end of bare wood on the stump and on what fell, once it is down', () => {
		const f = new Felling(2);
		face(f);
		f.strike('back', BACK);
		rocked(f);
		f.strike('back', BACK);
		const { low, high } = cut(f);
		for (const part of [low, high]) {
			expect(part.wood.getAttribute('position').count).toBeGreaterThan(300);
			expect([...part.bark.getAttribute('position').array].every(Number.isFinite)).toBe(true);
		}
		expect(most(low.bark, 1, () => true)).toBeLessThan(0.9);
	});
});
