import { describe, expect, it } from 'vitest';
import { Pack, SWORD, own, sigilOf, slot } from './pack';
import { itemdb } from './rows';
import { BREAKS, Holding, Reading, SPOILS, binds, boundOn, isSigil, lends, takes } from './sigil';

const SIGILS = Object.keys(itemdb).filter((r) => r.startsWith('sigil-of-'));

describe('sigils', () => {
	it('are nine, each worn by nothing itself but bound to what is', () => {
		expect(SIGILS.length).toBe(9);
		for (const s of SIGILS) {
			expect(isSigil(s)).toBe(true);
			expect(slot(s)).toBeUndefined();
			expect(['main_hand', 'chest', 'head']).toContain(boundOn(s));
			expect(lends(s, 'attack') + lends(s, 'armor') + lends(s, 'mana')).toBeGreaterThan(0);
		}
	});
	it('add what they give to what is worn, once each, and stay on it through the pack and off it', () => {
		const p = new Pack();
		p.add('chain-mail');
		p.wear(p.grid.placed[0]);
		const was = p.total('armor');
		expect(p.marks('head', 'sigil-of-the-magus')).toBe(false);
		expect(p.marks('chest', 'sigil-of-the-bulwark')).toBe(true);
		expect(p.marks('chest', 'sigil-of-the-ward')).toBe(false);
		expect(p.total('armor')).toBe(was + 4);
		p.bare('chest');
		expect(p.total('armor')).toBe(0);
		const { item } = p.grid.placed[0];
		expect([sigilOf(item), own(item).sigil]).toEqual(['sigil-of-the-bulwark', 'sigil-of-the-bulwark']);
		const kept = JSON.parse(JSON.stringify(item));
		expect(sigilOf(kept)).toBe('sigil-of-the-bulwark');
		p.throw();
		const other = new Pack();
		other.add('chain-mail', 1, undefined, 3, 'sigil-of-the-bulwark');
		expect(sigilOf(other.grid.placed[0].item)).toBe('sigil-of-the-bulwark');
	});
	it('make a sword cut deeper', () => {
		const p = new Pack();
		p.add('iron-sword');
		if (!p.sword) p.wear(p.grid.placed.find((l) => l.item.item_ref === 'iron-sword')!);
		const was = p.edge;
		expect(p.marks(SWORD, 'sigil-of-crossed-blades')).toBe(true);
		expect(p.edge).toBeCloseTo(was + 0.6);
	});
	it('take as their rows say, more by a steady hand, and surely by one that never slipped', () => {
		const a = binds('sigil-of-the-edge');
		expect(takes(a, 0, false)).toBeCloseTo(0.7);
		expect(takes(a, 0.8, false)).toBeGreaterThan(0.7);
		expect(takes(a, 0.8, true)).toBe(1);
	});
});

describe('binding', () => {
	const a = binds('sigil-of-the-ward');
	it('is done spotless by holding against the light, and never by holding still', () => {
		const good = new Holding(a, 0, 3);
		for (let k = 0; k < 1200 && !good.finished; k++) {
			const [x, y] = good.strays();
			good.step(1 / 60, [-x, -y]);
		}
		expect(good.spotless).toBe(true);
		const still = new Holding(a, 0, 3);
		for (let k = 0; k < 600; k++) still.step(1 / 60, [0, 0]);
		expect(still.spotless).toBe(false);
		expect(still.slips).toBeGreaterThan(0);
	});
	it('is easier over its level', () => expect(new Holding(a, 1).mark).toBeGreaterThan(new Holding(a, 0).mark));
});

describe('breaking gear down', () => {
	it('is known', () => expect(BREAKS.outputs![0].item_ref).toBe('rune-ash'));
	it('wants the marks in the order they were shown', () => {
		const r = new Reading('rare', 0);
		expect(r.strike(...r.marks[r.order[0]])).toBe(null);
		const seen: number[] = [];
		while (r.shows) {
			if (r.lit !== null && seen[seen.length - 1] !== r.lit) seen.push(r.lit);
			r.step(0.02);
		}
		expect(seen).toEqual([...r.order]);
		for (const k of r.order) expect(r.strike(...r.marks[k])).toBe(true);
		expect(r.spotless).toBe(true);
	});
	it('begins again at a wrong one and is spoilt by the third', () => {
		const r = new Reading('common', 0);
		for (let k = 0; k < SPOILS; k++) {
			r.step(9);
			expect(r.strike(...r.marks[r.order[1]])).toBe(false);
		}
		expect(r.spoilt).toBe(true);
	});
});
