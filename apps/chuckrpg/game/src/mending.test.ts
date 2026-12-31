import { describe, expect, it } from 'vitest';
import { DEEP, EDGE, MENDS, Planishing, Whetting, mendOf, mended, mending, worth, type Mend } from './mending';
import { Pack, SWORD, type Ref } from './pack';
import { itemdb } from './rows';
import { Skills } from './skill';
import { Menu, fixes, mends, tattered } from './tatters';
import type { Game } from './game';
import { life } from './wear';

const REFS = Object.keys(itemdb) as Ref[];
const DT = 1 / 60;
const dice = (seed: number) => () => (seed = (seed * 16807) % 2147483647) / 2147483647;

describe('what is made good', () => {
	it('is all that wears, each by one trade', () => {
		for (const ref of REFS) if (life(ref)) expect(mendOf(ref), ref).not.toBeNull();
		expect((['iron-sword', 'felling-axe', 'recurve-bow', 'ash-staff', 'wooden-shield', 'kite-shield', 'iron-shield', 'chain-mail', 'vanguard-helm', 'leather-vest', 'ranger-hood', 'red-dress', 'pack'] as const).map(mendOf)).toEqual(['whet', 'whet', 'dress', 'dress', 'dress', 'planish', 'planish', 'planish', 'planish', 'sew', 'sew', 'darn', 'sew']);
		expect(mendOf('apple')).toBeNull();
		for (const how of Object.keys(MENDS) as Mend[]) expect(mending(how).inputs!.length, how).toBe(1);
	});
	it('is as new for work without a flaw, and less so for each', () => {
		expect([0, 1, 2].map((f) => mended(100, f))).toEqual([0, 20, 40]);
		expect([worth('iron-sword', 5), worth('iron-sword', 300)]).toEqual([false, true]);
	});
	it('spends what it takes, and nothing is made good that is no longer there', () => {
		const pack = new Pack();
		const game = { pack, skills: new Skills() } as unknown as Game;
		const sword = pack.worn.by_slot[SWORD];
		sword.wear = 400;
		expect(tattered(game, ['whet'])).toEqual([sword]);
		expect(tattered(game, ['sew', 'dress', 'planish'])).toEqual([]);
		let began = 0;
		const menu = new Menu(game, 'smithing', '', '', () => mends(game, ['whet'], () => void began++));
		expect([menu.choose(1) !== null, began]).toEqual([true, 0]);
		pack.add('stone', 2);
		expect([menu.choose(1), began]).toEqual([null, 1]);
		fixes(game, mending('whet'), 'whet', sword, { flaws: 3, spoiled: true, spotless: false });
		expect([sword.wear, pack.count('stone')]).toEqual([400, 1]);
		fixes(game, mending('whet'), 'whet', { ...sword }, { flaws: 0, spoiled: false, spotless: true });
		expect(pack.count('stone')).toBe(1);
		fixes(game, mending('whet'), 'whet', sword, { flaws: 0, spoiled: false, spotless: true });
		expect([sword.wear, pack.count('stone'), game.skills.xp.smithing! > 0]).toEqual([0, 0, true]);
	});
});

describe('grinding an edge', () => {
	const grinds = (seed: number, holdsOn: (w: Whetting) => { at: number | null; holds: boolean }, treads: (w: Whetting) => boolean) => {
		const w = new Whetting(mending('whet'), 0, dice(seed));
		let [t, since] = [0, 1];
		for (; t < 60 && !w.finished && !w.spoiled; t += DT) {
			since += DT;
			if (since > 0.25 && treads(w)) [since] = [0, w.tread()];
			const { at, holds } = holdsOn(w);
			w.step(DT, at, holds);
		}
		return { w, t };
	};
	it('is keen for whoever keeps the stone turning and the blade moving', () => {
		for (let seed = 1; seed < 15; seed++) {
			let t = 0;
			const { w, t: took } = grinds(seed, (w) => {
				t += DT;
				// Along what is still dull, a little on each place.
				const left = w.dull.map((d, k) => ({ d, k })).filter(({ d }) => d > 0);
				const k = left[Math.floor(t / 0.3) % left.length]?.k ?? 0;
				return { at: w.hot[k] < 0.75 ? (k + 0.5) / EDGE : null, holds: true };
			}, (w) => w.spin < 0.55);
			expect([w.spotless, took < 25]).toEqual([true, true]);
		}
	});
	it('burns for whoever stays on one place, and does nothing on a stone that stands', () => {
		const burnt = grinds(3, (w) => ({ at: 0.5, holds: w.flaws === 0 || Math.max(...w.hot) < 0.3 || w.hot[4] < 1 }), (w) => w.spin < 0.55);
		expect(burnt.w.flaws).toBeGreaterThan(0);
		const still = new Whetting(mending('whet'), 0, dice(3));
		for (let k = 0; k < 120; k++) still.step(DT, null, false);
		expect([still.step(DT, 0.5, true), still.done < 0.5]).toEqual(['slow', true]);
	});
	it('skids off a stone that is driven too hard', () => {
		const w = new Whetting(mending('whet'), 0, dice(3));
		for (let k = 0; k < 6; k++) w.tread();
		expect([w.step(DT, 0.5, true), w.flaws, w.step(DT, 0.5, true)]).toEqual(['skids', 1, 'idle']);
	});
});

describe('beating out dents', () => {
	const beats = (seed: number, by: number) => {
		const p = new Planishing(mending('planish'), 0, dice(seed));
		for (let n = 0; n < 60 && !p.finished && !p.spoiled; n++) {
			const d = p.dents.find((d) => d.deep)!;
			while (p.lift < Planishing.wants(d.deep) + by) p.raise(DT);
			p.fall(d.x, d.y);
		}
		return p;
	};
	it('takes each out by a blow as hard as it is deep', () => {
		for (let seed = 1; seed < 20; seed++) expect(beats(seed, 0).spotless).toBe(true);
	});
	it('makes another by a blow too hard, and is spoiled by three', () => {
		expect(beats(4, 0.16).spoiled).toBe(true);
	});
	it('has dents of every depth, none on another', () => {
		const deeps = new Set<number>();
		for (let seed = 1; seed < 20; seed++) {
			const { dents } = new Planishing(mending('planish'), 0, dice(seed));
			dents.forEach((d, i) => {
				deeps.add(d.deep);
				expect(Math.max(Math.abs(d.x), Math.abs(d.y))).toBeLessThan(0.85);
				for (const e of dents.slice(i + 1)) expect(Math.hypot(d.x - e.x, d.y - e.y)).toBeGreaterThan(0.25);
			});
		}
		expect(deeps.size).toBe(DEEP);
	});
});
