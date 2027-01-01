import { expect, it } from 'vitest';
import { course } from './ails';
import { spelldb, statusdb } from './rows';
import { blast } from './sorcery';
import { HOLDS } from './spells/holy-shield';
import { STAYS } from './spells/summon-minion';

it('a condition runs by its row, a minute of the world being a second', () => {
	expect(course('poison')).toEqual({ every: 6, long: 36 });
	expect(course('bleed')).toEqual({ every: 2, long: 10 });
	expect(course('burning')).toEqual({ every: 3, long: 12 });
	expect(statusdb.poison.ticks * statusdb.poison.hurt_tenths_per_level).toBe(60);
});

it('a spell and the condition it lays run as long as each other', () => {
	expect(spelldb.ignite.duration_ms / 1000).toBe(course('burning').long);
	expect(spelldb['venom-bolt'].duration_ms / 60_000).toBe(course('poison').long);
});

it('a ward and a golem stay for the hours of their rows', () => {
	expect([HOLDS, STAYS]).toEqual([240, 900]);
});

it('a whole fireball, and what its rows leave of the others, are as they were weighed', () => {
	const { worth, splash, burns } = blast(1);
	expect([worth, burns]).toEqual([3, 4]);
	expect(splash).toBeCloseTo(1);
	expect(spelldb.fireball.splash).toEqual({ radius: 1.8, share: 0.3333333, burn_share: 0.5 });
	expect(spelldb.fireball.range / (spelldb.fireball.duration_ms / 1000)).toBe(15);
	expect(spelldb['lightning-bolt'].storm).toEqual({ bolts: 14, aimed: 0.4, per_body: 2 });
	expect(spelldb['lightning-bolt'].splash).toEqual({ radius: 1.7, edge: 0.3 });
	expect(spelldb['bone-spear'].pierce).toEqual({ bodies: 3, keeps: 0.65 });
	expect(spelldb['corpse-burst'].splash).toEqual({ edge: 0.4 });
	expect([spelldb.whirlwind.every_ms, spelldb['ice-shard'].rehold_ms]).toEqual([1000, 5000]);
});
