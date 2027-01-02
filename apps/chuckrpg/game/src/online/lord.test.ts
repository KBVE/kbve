import { readFileSync } from 'node:fs';
import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { SEAMS, type Beast, type Deed, type Left, type Who } from '../beast';
import { beast } from '../bones.fixture';
import { npcdb } from '../rows';
import { WHOLE } from '../limbs';
import { SHARED } from '../save';
import { LORD, Lord, hallOf } from './lord';

const sim = readFileSync(new URL('../../sim/src/foe.rs', import.meta.url), 'utf8');
const HALL = '0,1,0';
const [TICK, EVERY] = [1 / 30, 2];

/** Two pages by one beast, with a zone between them that keeps its health as `sim/src/foe.rs` does. */
function pages(at: [Vector3, Vector3]) {
	const zone = { health: npcdb[LORD].stats.hp as number, gone: 0, dead: false, up: false, by: null as number | null, told: null as number[] | null };
	const all = at.map((stands, me) => {
		const lairs = new Map<string, Left>();
		const b: Beast = beast();
		const lord = new Lord(
			{ lairs, seed: SHARED },
			(_id, harm, gone, way, dazes) => {
				zone.health = Math.max(0, zone.health - harm);
				zone.dead = zone.health === 0;
				zone.gone |= gone;
				for (const [i, p] of all.entries()) {
					if (i !== me) p.lord.struck(HALL, way, dazes);
					p.lord.fated(HALL, { gone: zone.gone, health: [zone.health, ...(zone.dead ? [zone.told![0], zone.told![2], zone.told![3]] : WHOLE.slice(1))], dead: zone.dead });
				}
			},
			(_e, gone) => SEAMS.cuts.forEach((_, n) => (gone >> n) & 1 && !((b.gone >> n) & 1) && b.lose(n)),
		);
		lord.meets(HALL, b, 1);
		return { stands, lord, b, deeds: [] as Deed[] };
	});
	let tick = 0;
	const run = (seconds: number, until: () => boolean = () => false) => {
		for (const end = tick + seconds / TICK; tick < end && !until(); tick++) {
			for (const [me, p] of all.entries()) {
				const other = all[1 - me];
				const far = (a: Vector3, b: Vector3) => Math.hypot(a.x - b.x, a.z - b.z);
				p.lord.run(TICK, tick - 4, [other.stands], (at) => [far(p.stands, at), far(other.stands, at)]);
				const led = p.lord.led();
				const others = new Map<Who, Vector3>([['player', p.stands]]);
				if (!led) others.set('other 0', other.stands);
				p.deeds.push(...p.b.update(TICK, others, led));
				const [told] = p.lord.told();
				if (tick % EVERY === 0 && told && !zone.dead && (zone.by === null || zone.by === me)) {
					const rests = zone.by === me && zone.up && !told.at[4];
					[zone.by, zone.told, zone.up] = [me, told.at, !!told.at[4]];
					if (rests) {
						zone.health = npcdb[LORD].stats.hp;
						for (const q of all) q.lord.fated(HALL, { gone: zone.gone, health: [zone.health], dead: false });
					}
				}
				if (!told && zone.by === me) zone.by = null;
			}
			if (tick % EVERY || !zone.told) continue;
			const [x, y, z, yaw, pitch, blows, step] = zone.told;
			const seen = { x, y, z, yaw, pitch, blows, step, air: false, riding: false, guarding: false, sheathed: false, shots: 0, drawn: 0, act: 0, acts: 0, hurts: 0, dead: false, below: true, string: 0, tugs: false, spell: 0, minion: false, whole: true };
			all.forEach((p, me) => p.lord.hear(tick, zone.dead ? [] : [{ id: `beast ${HALL}`, seen, by: zone.by === null ? null : zone.by === me ? 'own' : 'other' }]));
		}
	};
	return { all, run, zone };
}
const limb = (b: Beast, name: string) => b.limbs.find((l) => l.name === name)!;

describe('the beast all share', () => {
	it('has the health and cuts the zone counts by', () => {
		const is = (name: string) => sim.match(new RegExp(`const ${name}: &?\\w+ = ([^;]+);`))![1];
		expect(sim).toContain(`use crate::rows::${LORD.replaceAll('-', '_').toUpperCase()}_HP as BEAST_HP;`);
		expect(is('BEAST')).toBe(`"${LORD}"`);
		expect(is('BEAST_CUTS')).toBe(`(1 << ${SEAMS.cuts.length}) - 1`);
		expect(Number(is('BEAST_LOOSE').replaceAll('_', ''))).toBe(SEAMS.cuts.reduce((all, c, n) => (/horn|tail|whip/.test(c.limb) ? all | (1 << n) : all), 0));
		expect([hallOf('beast 0,1,0'), hallOf('0,1,0'), hallOf('wolf 1')]).toEqual(['0,1,0', null, null]);
	});

	it('is moved by one page, and does the same where the other has it', () => {
		const { all: [a, b], run } = pages([new Vector3(0, 0, 6), new Vector3(3, 0, 8)]);
		const did = [new Set<string>(), new Set<string>()];
		run(25, () => {
			did[0].add(a.b.does);
			did[1].add(b.b.does);
			return false;
		});
		expect(Number(a.lord.led() === null) + Number(b.lord.led() === null)).toBe(1);
		expect([...did[1]].sort()).toEqual([...did[0]].sort());
		expect([...did[0]]).toEqual(expect.arrayContaining(['rise', 'roar', 'hunt']));
		expect(a.b.at.distanceTo(b.b.at)).toBeLessThan(1.5);
	});

	it('strikes a player on the page of that player, and nobody else there', () => {
		const { all: [a, b], run } = pages([new Vector3(0, 0, 6), new Vector3(0, 0, 9)]);
		run(40);
		const on = (deeds: Deed[]) => new Set(deeds.flatMap((d) => ('on' in d ? [d.on] : [])));
		const leader = a.lord.led() === null ? a : b;
		const other = leader === a ? b : a;
		expect([...on(other.deeds)].every((who) => who === 'player')).toBe(true);
		expect(on(leader.deeds).size + on(other.deeds).size).toBeGreaterThan(0);
	});

	it('is hurt by the blows of both, goes down on its knees for either and is dead for both at once', () => {
		const { all: [a, b], run, zone } = pages([new Vector3(0, 0, 6), new Vector3(3, 0, 8)]);
		run(20, () => a.b.does === 'hunt' && b.b.does === 'hunt');
		const [leads, follows] = a.lord.led() === null ? [a, b] : [b, a];
		follows.b.cut(limb(follows.b, 'horn_l'), 5);
		follows.b.lose(1);
		expect(leads.b.gone).toBe(follows.b.gone);
		expect(leads.b.gone).not.toBe(0);
		expect(leads.b.health).toBeCloseTo(follows.b.health, 5);
		follows.b.cut(limb(follows.b, 'shin_l'), 9);
		expect(leads.b.does).toBe('kneel');
		run(0.6);
		expect(follows.b.does).toBe('kneel');
		for (let i = 0; i < 60 && !zone.dead; i++) (i % 2 ? a : b).b.cut(limb((i % 2 ? a : b).b, 'chest'), 2);
		expect([a.b.fallen, b.b.fallen, a.b.does, b.b.does]).toEqual([true, true, 'die', 'die']);
		run(6);
		expect([a.b.does, b.b.does, a.lord.era, b.lord.era]).toEqual(['die', 'die', 0, 0]);
	});

	it('is whole again on both pages once it has rested, and does not wake for old blows', () => {
		const { all: [a, b], run, zone } = pages([new Vector3(0, 0, 6), new Vector3(3, 0, 8)]);
		run(20, () => a.b.does === 'hunt' && b.b.does === 'hunt');
		for (const p of [a, b]) p.b.cut(limb(p.b, 'chest'), 5);
		expect(zone.health).toBe(70);
		for (const p of [a, b]) p.stands.set(0, 0, 40);
		// Nobody is in the hall, though the pages go on.
		for (const p of [a, b]) p.b.at.set(0, 0, 0);
		const quiet = [a, b].map((p) => p.b.update.bind(p.b));
		[a, b].forEach((p, i) => (p.b.update = (dt, _others, led) => quiet[i](dt, new Map(), led)));
		run(45);
		expect([a.b.does, b.b.does, a.b.left, b.b.left, zone.health]).toEqual(['sleep', 'sleep', 1, 1, 110]);
	});

	it('goes on from where it was when its page is lost in the middle of a sweep', () => {
		const lord = beast();
		const led = { x: 0, z: 0, yaw: 1, speed: 0, began: 7, step: 5 };
		for (let t = 0; t < 0.6; t += TICK) lord.update(TICK, new Map(), led);
		expect(lord.does).toBe('sweep');
		const was = lord.yaw;
		lord.update(TICK, new Map());
		expect(Math.abs(lord.yaw - was)).toBeLessThan(0.3);
	});

	it('is not gone back on by the page that gives it up', () => {
		const { all: [a, b], run } = pages([new Vector3(0, 0, 6), new Vector3(3, 0, 8)]);
		run(20, () => a.b.does === 'hunt' && b.b.does === 'hunt');
		const [leads, follows] = a.lord.led() === null ? [a, b] : [b, a];
		run(3);
		leads.stands.set(9, 0, -10);
		follows.stands.copy(leads.b.at).add(new Vector3(0, 0, 1));
		let [least, most] = [Infinity, leads.b.began];
		run(6, () => {
			least = Math.min(least, leads.b.began - most);
			most = Math.max(most, leads.b.began);
			return false;
		});
		expect(least).toBeGreaterThanOrEqual(0);
		expect(follows.lord.led()).toBeNull();
	});

	it('leaves the beasts of a dungeon of the player alone as they were', () => {
		const lairs = new Map<string, Left>([[HALL, { yaw: 0, gone: 0, health: 0, dead: true }]]);
		const lord = new Lord({ lairs, seed: SHARED + 1 }, () => {}, () => {});
		lord.anew();
		lord.fated(HALL, { gone: 0, health: [40], dead: false });
		expect(lairs.get(HALL)?.dead).toBe(true);
	});

	it('is let go of for the one the zone has when a page joins', () => {
		const lairs = new Map<string, Left>([[HALL, { yaw: 0, gone: 0, health: 0, dead: true }]]);
		const lord = new Lord({ lairs, seed: SHARED }, () => {}, () => {});
		lord.anew();
		expect([lairs.size, lord.era]).toEqual([0, 1]);
		lord.fated(HALL, { gone: 2, health: [40], dead: false });
		expect(lairs.get(HALL)).toEqual({ at: undefined, yaw: 0, gone: 2, health: 40, dead: false });
		lord.forgotten(HALL);
		expect(lairs.size).toBe(0);
	});
});
