import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { INN, door } from './folk';
import { HOME, LATEST, MANY, NEAR, NIGHTS, ROAD, SETS_OUT, SQUARE, UNSEEN, bound, chance, due, musters, raid, raids } from './raid';
import { Haunts } from './haunts';
import { road } from './valley';

const sim = readFileSync(new URL('../sim/src/raid.rs', import.meta.url), 'utf8');

it('the zone has the road through the village as the game does', () => {
	const table = sim.match(/ROAD: [^=]+ = \[([\s\S]*?)\n\];/)![1].match(/-?[\d.]+/g)!.map(Number);
	expect(table.length).toBe(ROAD.length * 2);
	ROAD.forEach(({ x, z }, i) => {
		expect(table[i * 2]).toBeCloseTo(x, 1);
		expect(table[i * 2 + 1]).toBe(z);
	});
	expect(Math.abs(door(INN).outside.z - SQUARE)).toBeLessThan(1);
	expect(sim).toContain(`const HOME: f64 = ${HOME[0].toFixed(1)}`);
	expect(sim).toContain(`SETS_OUT: [f64; 2] = [${SETS_OUT.join(', ')}]`);
	expect(sim).toContain(`const LATEST: f64 = ${LATEST.toFixed(1)}`);
	expect(sim).toContain(`const NIGHTS: u64 = ${NIGHTS};`);
	expect(sim).toContain(`const MANY: [usize; 3] = [${MANY},`);
	expect(sim).toContain(`const NEAR: f32 = ${NEAR.toFixed(1)}`);
	expect(sim).toContain(`const UNSEEN: f32 = ${UNSEEN.toFixed(1)}`);
});

it('a raider goes along the road to the square by night, and away by day', () => {
	for (const [hour, from, to] of [[20, SQUARE - 60, SQUARE], [2, SQUARE + 60, SQUARE], [5, SQUARE - 20, SQUARE - 90], [5, SQUARE + 20, SQUARE + 90]]) {
		let at = { x: road(from) + 2, z: from };
		for (let i = 0; i < 40; i++) at = bound(at, hour + 24) ?? at;
		expect(Math.hypot(at.x - road(to), at.z - to), `${hour} from ${from}`).toBeLessThan(3);
	}
});

it('a raider lives nowhere in the dungeon, and is in no save', () => {
	expect([raids('raid 0 2'), raids('0,1,2'), raid('raid 4 2')]).toEqual([true, false, '4']);
	const haunts = new Haunts({ near: () => [], block: () => null! });
	const who = { id: 'raid 0 2', kind: 'bandit' as const, at: { x: 0, z: 0 }, yaw: 0, gone: 0 };
	haunts.leave(who, true);
	haunts.leave(who, false);
	haunts.fall(who.id);
	expect(haunts.keep([{ who, dead: false }, { who, dead: true }])).toEqual({ dead: [], changed: [] });
});

it('a raid sets out every other evening, from the end of the road that is out of sight', () => {
	for (const night of [0, 1, 2, 3]) {
		const begins = SETS_OUT[0] + chance(night) * (SETS_OUT[1] - SETS_OUT[0]);
		expect(chance(night)).toBeGreaterThanOrEqual(0);
		expect(chance(night)).toBeLessThanOrEqual(1);
		expect([12, begins - 0.01, begins + 0.01, LATEST].map((h) => due(night * 24 + h))).toEqual([false, false, night % 2 === 0, false]);
	}
	const from = musters({ x: road(SQUARE + 20), z: SQUARE + 20 })!;
	expect(from.length).toBe(MANY);
	for (const { z } of from) expect(z).toBeLessThanOrEqual(ROAD[0].z);
	expect(musters({ x: road(SQUARE), z: SQUARE + NEAR + 40 })).toBeNull();
});
