import { describe, expect, it } from 'vitest';
import { recipes } from './craft';
import { kind } from './pack';
import { action, actions, type Done } from './skill';
import { BOLTED, BUILT, Bolting, JOINTS, LENGTHS, Sawing, Shaving, TURNS, Tillering, limbs, way } from './woodwork';

const DT = 1 / 60;
const of = (ref: string) => action('carpentry', ref as Done);
const dice = (seed: number) => () => (seed = (seed * 16807) % 2147483647) / 2147483647;

describe('a carpenter', () => {
	it('has every row of the profession to make at the bench, by a saw, a drawknife or a tiller', () => {
		const all = recipes('carpentry', 'workbench');
		expect(all).toHaveLength(actions('carpentry').filter((a) => a.outputs).length);
		expect(all[0].required_level).toBe(0);
		expect(new Set(all.map(way))).toEqual(new Set(['saw', 'shave', 'tiller']));
		for (const ref of BUILT) expect(kind(ref).name, ref).toBeTruthy();
	});
	it('carves the shaft every staff is made on, which a smith fits and an enchanter sets a crystal in', () => {
		const staffs = actions('enchanting').filter((a) => a.ref.startsWith('set-'));
		expect(staffs.map((a) => a.outputs![0].item_ref).sort()).toEqual(['ash-staff', 'ember-staff', 'rime-staff', 'wardens-staff']);
		const fitted = recipes('smithing', 'anvil').flatMap((a) => a.outputs!.map((o) => o.item_ref));
		for (const a of staffs)
			for (const { item_ref } of a.inputs!.slice(0, 2)) expect(BUILT.has(item_ref) || fitted.includes(item_ref), item_ref).toBe(true);
	});
});

describe('an engineer', () => {
	const made = [...recipes('leatherworking', 'workbench'), ...recipes('smithing', 'anvil'), ...recipes('carpentry', 'workbench')].flatMap((a) => a.outputs!.map((o) => o.item_ref));
	it('bolts each part of a wall together with iron or with bronze, of what other trades make', () => {
		const by = new Map([...new Set(BOLTED.map((a) => a.outputs![0].item_ref))].map((ref) => [ref, BOLTED.filter((a) => a.outputs![0].item_ref === ref)]));
		expect([...by].map(([ref, all]) => [ref, all[0].required_level])).toEqual([['palisade-section', 0], ['spiked-barricade', 2], ['palisade-gate', 4], ['watch-platform', 7]]);
		for (const all of by.values()) {
			const [bolts, rest] = [true, false].map((is) => all.map((a) => a.inputs!.filter((i) => i.item_ref.endsWith('-bolts') === is)));
			expect(bolts.map(([b]) => b.item_ref).sort()).toEqual(['bronze-bolts', 'iron-bolts']);
			expect([rest[0], bolts[0][0].quantity]).toEqual([rest[1], bolts[1][0].quantity]);
			expect(rest[0].map((i) => i.item_ref)).toEqual(['plank', 'rope']);
			for (const { item_ref } of all.flatMap((a) => a.inputs!)) expect(made).toContain(item_ref);
			expect(all.map(way)).toEqual(['bolt', 'bolt']);
		}
	});
	it('draws a frame together by turning opposite bolts, and pulls it apart by going round', () => {
		for (const a of BOLTED)
			for (let seed = 1; seed < 20; seed++) {
				const careful = new Bolting(a, a.required_level, dice(seed));
				for (let n = 0; n < 60 && !careful.finished; n++) {
					const { lean } = careful;
					const open = careful.shut.map((s, k) => (s < 3 ? careful.way(k).x * lean.x + careful.way(k).y * lean.y : -Infinity));
					careful.press(open.indexOf(Math.max(...open)));
				}
				expect(careful.spotless, `${a.ref} ${seed}`).toBe(true);
				const hasty = new Bolting(a, a.required_level, dice(seed));
				for (let k = 0; k < hasty.claws; k++) for (let n = hasty.shut[k]; n < 3; n++) hasty.press(k);
				expect(hasty.flaws, `${a.ref} ${seed}`).toBeGreaterThan(0);
			}
		expect(['build-spiked-barricade', 'build-palisade-gate', 'build-watch-platform'].map((ref) => new Bolting(BOLTED.find((a) => a.ref === ref)!, 9).claws)).toEqual([4, 5, 6]);
	});
});

describe('sawing', () => {
	const saws = (ref: string, level: number, seed: number, leans: (s: Sawing) => number) => {
		const s = new Sawing(of(ref), level, dice(seed));
		let t = 0;
		for (; t < 60 && !s.finished && !s.spoiled; t += DT) if (s.step(DT, leans(s), true) === 'strays') s.step(DT, 0, false);
		return { s, t };
	};
	it('is straight for whoever leans it back to its line, on every board', () => {
		for (const a of actions('carpentry').filter((a) => way(a) === 'saw'))
			for (let seed = 1; seed < 20; seed++) {
				const { s, t } = saws(a.ref, a.required_level, seed, (s) => -s.off * 6);
				expect([s.spotless, t < 12], a.ref).toEqual([true, true]);
			}
	});
	it('strays for whoever leaves it be, and is spoiled by that on hard wood', () => {
		let spoiled = 0;
		for (let seed = 1; seed < 40; seed++) {
			const { s } = saws('build-table', 22, seed, () => 0);
			expect(s.flaws).toBeGreaterThan(0);
			if (s.spoiled) spoiled++;
		}
		expect(spoiled).toBeGreaterThan(10);
		expect(new Sawing(of('build-table'), 22).grain).toHaveLength(TURNS);
	});
	it('stands still until the button is let go after it strayed', () => {
		const s = new Sawing(of('saw-planks'), 0, dice(3));
		while (s.step(DT, 1, true) !== 'strays');
		const { cut } = s;
		expect([s.step(DT, 0, true), s.cut === cut, s.step(DT, 0, false), s.step(DT, 0, true)]).toEqual(['idle', true, 'idle', 'saws']);
	});
});

describe('shaving', () => {
	/** Goes over each part, along its grain or against it. */
	const shaves = (level: number, seed: number, along: 1 | -1) => {
		const s = new Shaving(of('carve-staff-shaft'), level, dice(seed));
		for (let n = 0; n < 200 && !s.finished && !s.spoiled; n++) {
			const part = s.left.findIndex((l) => l > 0);
			const ends = [(part + 0.1) / LENGTHS, (part + 0.9) / LENGTHS];
			if (s.grain[part] * along < 0) ends.reverse();
			s.step(null, false);
			for (let k = 0; k <= 12; k++) s.step(ends[0] + ((ends[1] - ends[0]) * k) / 12, true);
		}
		return s;
	};
	it('is smooth along the grain and splits against it', () => {
		for (let seed = 1; seed < 20; seed++) expect([shaves(6, seed, 1).spotless, shaves(6, seed, -1).spoiled]).toEqual([true, true]);
	});
	it('takes one long stroke over parts whose grain runs the same way', () => {
		const s = new Shaving(of('shave-arrows'), 1, () => 0.9);
		s.step(0, true);
		for (let k = 1; k <= 200; k++) s.step(k / 200, true);
		expect([s.flaws, s.left]).toEqual([0, Array(LENGTHS).fill(1)]);
	});
	it('has the grain turn somewhere along most staves', () => {
		const turns = Array.from({ length: 30 }, (_, k) => new Set(new Shaving(of('carve-staff-shaft'), 6, dice(k + 1)).grain).size);
		expect(turns.filter((n) => n === 2).length).toBeGreaterThan(20);
	});
});

describe('tillering', () => {
	it('is done once each part that bends too little has been scraped, and no more', () => {
		for (let seed = 1; seed < 40; seed++) {
			const t = new Tillering(of('tiller-recurve-bow'), 10, dice(seed));
			expect(t.done).toBe(0);
			for (let n = 0; n < 60 && !t.finished; n++) {
				const { bends } = t;
				t.scrape(bends.indexOf(Math.min(...bends)));
			}
			expect([t.spotless, Math.min(...t.bends) > 0.7]).toEqual([true, true]);
		}
	});
	it('is spoiled by scraping what bends already', () => {
		const t = new Tillering(of('tiller-recurve-bow'), 10, () => 0);
		const good = t.bends.indexOf(Math.max(...t.bends));
		expect([t.scrape(good), t.scrape(good), t.scrape(good), t.spoiled]).toEqual(['weak', 'weak', 'weak', true]);
	});
	it('bends both limbs alike when they are right', () => {
		const [l, r] = limbs(Array(JOINTS * 2).fill(1), 0.5, 0.2);
		l.forEach(([x, y], k) => {
			expect(x).toBeCloseTo(-r[k][0], 9);
			expect(y).toBeCloseTo(r[k][1], 9);
		});
		expect(limbs([1, 1, 0.4, 1, 1, 1], 0.5, 0.2)[0][2][1]).toBeLessThan(l[2][1]);
	});
});
