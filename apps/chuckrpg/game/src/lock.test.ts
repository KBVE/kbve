import { describe, expect, it } from 'vitest';
import { SPAN } from './dungeon';
import { KEY, LOCKS, PICKS, Picking, crushed, faces, lockOf, picks, within, work } from './lock';
import { haul } from './loot';
import type { Prop } from './props';
import { itemdb } from './rows';
import { APART } from './stairs';

const DT = 1 / 60;
const chest = (k: number, level = 0, rich = false): Prop => ({ id: `${k},3,7`, kind: 'chest', x: (level * APART + 0.5) * SPAN, z: 3, rich });
const share = (level: number, lock: string | null, rich = false) => Array.from({ length: 400 }, (_, k) => lockOf(chest(k, level, rich))).filter((l) => l === lock).length / 400;

describe('the locks on chests', () => {
	it('are the same each time, simple by the first stairs and better deeper', () => {
		expect(lockOf(chest(5))).toBe(lockOf(chest(5)));
		expect(share(0, null)).toBeGreaterThan(0.45);
		expect(share(0, 'sturdy') + share(0, 'masterwork')).toBe(0);
		expect(share(3, 'sturdy')).toBeGreaterThan(share(1, 'sturdy'));
		expect(share(3, 'masterwork')).toBeGreaterThan(0.1);
		expect(share(0, null, true)).toBe(0);
		expect(share(0, 'sturdy', true)).toBe(1);
		expect(lockOf({ ...chest(5), kind: 'door' })).toBe(null);
	});
	it('keep all that is in one for whoever opens it, and only the coin for whoever breaks it', () => {
		const locked = Array.from({ length: 60 }, (_, k) => chest(k)).filter((p) => lockOf(p));
		const count = (some: { count: number }[]) => some.reduce((n, s) => n + s.count, 0);
		for (const p of locked) {
			expect(count(within(p))).toBeGreaterThan(count(haul(p)));
			expect(crushed(p).every((s) => s.ref === 'coin')).toBe(true);
		}
		expect(locked.some((p) => count(crushed(p)) < count(haul(p)))).toBe(true);
	});
	it('are on the side toward the middle of the room', () => {
		expect(faces({ ...chest(1), x: 0.4, z: 1.5 })).toEqual({ x: 1, z: 0 });
	});
	it('turn for the pick their row names and any better', () => {
		for (const lock of LOCKS) expect(picks(lock)[0].ref).toBe((work(lock) as { tool_refs?: readonly string[] }).tool_refs?.[0]);
		expect(PICKS.every((p) => p.ref in itemdb) && KEY in itemdb).toBe(true);
	});
});

/** Turns toward the pin that binds, no faster than a hand that feels for it, and lets the load go up and down in its band. */
function opens(p: Picking, most = 40, blind = false) {
	let [time, holds] = [0, true];
	for (; time < most && !p.open; time += DT) {
		if (p.load > p.band.high - 0.06) holds = false;
		if (p.load < p.band.low + 0.06) holds = true;
		const to = blind ? 0.5 : p.pins[p.set];
		p.step(DT, Math.max(-0.6 * DT, Math.min(0.6 * DT, to - p.at)), holds);
	}
	return time;
}

describe('a pick in a lock', () => {
	it('opens it without a slip for a feeling hand, in a few seconds', () => {
		for (const lock of LOCKS) {
			const p = new Picking(lock, work(lock), work(lock).required_level, picks(lock)[0]);
			expect(opens(p)).toBeLessThan(14);
			expect([p.open, p.spotless]).toEqual([true, true]);
		}
	});
	it('feels a pin only under load, and more the nearer it is', () => {
		const p = new Picking('simple', work('simple'), 0, PICKS[0]);
		p.at = p.pins[0];
		expect(p.near).toBe(0);
		for (let t = 0; t < 0.5; t += DT) p.step(DT, 0, true);
		expect(p.near).toBe(1);
		p.at += 0.12 * (p.at > 0.5 ? -1 : 1);
		expect(p.near).toBeGreaterThan(0.2);
		expect(p.near).toBeLessThan(0.8);
	});
	it('is strained by too much load, and lets the last pin fall when all of it is let go', () => {
		const p = new Picking('simple', work('simple'), 0, PICKS[0]);
		let felt = '';
		for (let t = 0; t < 2 && felt !== 'strains'; t += DT) felt = p.step(DT, 0, true);
		expect([felt, p.flaws]).toEqual(['strains', 1]);
		while (!p.set) {
			const holds = p.load < 0.5;
			p.step(DT, p.pins[0] - p.at, holds);
		}
		for (let t = 0; t < 2 && felt !== 'drops'; t += DT) felt = p.step(DT, 0, false);
		expect([felt, p.set]).toEqual(['drops', 0]);
	});
});
