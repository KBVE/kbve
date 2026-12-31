import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { SEAMS, type Beast, type Deed, type Who } from './beast';
import { beast } from './bones.fixture';
import { npcdb } from './rows';

/** Runs it with `others` about, calling `each` every frame. */
function run(b: Beast, seconds: number, others: () => [Who, Vector3][], each: (deeds: Deed[]) => boolean | void = () => {}): Deed[] {
	const all: Deed[] = [];
	for (let i = 0; i < seconds * 60; i++) {
		const deeds = b.update(1 / 60, new Map(others()));
		all.push(...deeds);
		if (each(deeds)) break;
	}
	return all;
}
const up = (b: Beast, at: Vector3) => run(b, 20, () => [['player', at]], () => b.does === 'hunt');
const limb = (b: Beast, name: string) => b.limbs.find((l) => l.name === name)!;

describe('the beast', () => {
	it('lies still until someone comes near or strikes it, then rises and roars before it hunts', () => {
		const b = beast();
		run(b, 30, () => [['player', new Vector3(0, 0, 10)]]);
		expect([b.does, b.awake]).toEqual(['sleep', false]);
		const did = new Set<string>();
		run(b, 12, () => [['player', new Vector3(0, 0, 7)]], () => void did.add(b.does));
		expect([...did].slice(0, 3)).toEqual(['rise', 'roar', 'hunt']);

		const struck = beast();
		struck.hit(new Vector3(0, 0, -1));
		run(struck, 0.1, () => []);
		expect(struck.does).toBe('rise');
	});

	it('warns before it charges, hits each in its way once, and is stunned by the wall', () => {
		const b = beast();
		const at = new Vector3(0, 0, 7);
		up(b, at);
		let braced = 0;
		const deeds = run(b, 12, () => [['player', at]], () => {
			if (b.does === 'brace') braced += 1 / 60;
			return b.does === 'reel';
		});
		expect(braced).toBeGreaterThan(0.9);
		const hits = deeds.filter((d) => 'how' in d);
		expect(hits.map((d) => [d.on, d.how])).toEqual([['player', 'charge']]);
		expect(hits[0].way.z).toBeGreaterThan(0.7);
		expect(deeds.filter((d) => 'crash' in d).length).toBe(1);
		const before = b.at.clone();
		run(b, 1.5, () => [['player', at]]);
		expect(b.at.distanceTo(before)).toBeLessThan(0.01);
	});

	it('charges the player from behind their allies', () => {
		const b = beast();
		const [at, ally] = [new Vector3(0, 0, 7), new Vector3(0.5, 0, 3)];
		up(b, at);
		const deeds = run(b, 10, () => [['player', at], [4, ally]], () => b.does === 'reel');
		expect(deeds.flatMap((d) => ('how' in d && d.how === 'charge' ? [d.on] : [])).sort()).toEqual([4, 'player']);
	});

	it('misses one who steps aside from a charge', () => {
		const b = beast();
		const at = new Vector3(0, 0, 7);
		up(b, at);
		const deeds = run(b, 4, () => [['player', at]], () => {
			if (b.does === 'charge') at.x = Math.min(3.2, at.x + 3.2 / 60);
			return b.does === 'reel' || b.does === 'hunt' && at.x > 1;
		});
		expect(deeds.some((d) => 'how' in d)).toBe(false);
	});

	it('tosses who is before it, and sweeps its tail at who is behind, while it has one', () => {
		const hows = (z: number, change: (b: Beast) => void = () => {}) => {
			const b = beast();
			up(b, new Vector3(0, 0, 3));
			change(b);
			return run(b, 2.5, () => [['player', new Vector3(0.1, 0, z)]]).flatMap((d) => ('how' in d ? [d.how] : []))[0];
		};
		expect(hows(2.8)).toBe('toss');
		expect(hows(-2.6)).toBe('sweep');
		expect(hows(-2.6, (b) => b.lose(SEAMS.at('tail', 0.4)))).toBeUndefined();
	});

	it('never leaves its hall, nose or tail', () => {
		const b = beast();
		const at = new Vector3();
		let most = 0;
		let s = 0;
		run(b, 90, () => {
			s += 1 / 60;
			at.set(Math.sin(s * 0.7) * 10.3, 0, Math.cos(s * 0.43) * 10.3);
			return [['player', at]];
		}, () => {
			for (const k of [2.4, -2.3]) {
				const p = b.at.clone().addScaledVector(b.ahead, k);
				most = Math.max(most, Math.abs(p.x), Math.abs(p.z));
			}
		});
		expect(most).toBeLessThan(10.8);
	});

	it('loses its horns and tail standing, but its head and legs only once it is down', () => {
		const b = beast();
		up(b, new Vector3(0, 0, 3));
		expect(b.cut(limb(b, 'head'), 8)).toBe('limp');
		expect(b.cut(limb(b, 'horn_l'), 1)).toBe('holds');
		expect(b.cut(limb(b, 'horn_l'), 2)).toBe('off');
		b.lose(SEAMS.at('horn_l', 0.1));
		expect(limb(b, 'horn_l')).toBeUndefined();
		expect(limb(b, 'horn_r')).toBeDefined();
		while (!b.fallen) b.cut(limb(b, 'chest'), 2);
		expect([b.does, b.left, b.awake]).toEqual(['die', 0, false]);
		expect(b.cut(limb(b, 'head'), 1)).toBe('off');
		b.lose(SEAMS.at('head', 0.5));
		expect(b.limbs.some((l) => /head|horn/.test(l.name))).toBe(false);
	});

	it('goes down on its knees when a leg gives, and gets up with it whole', () => {
		const b = beast();
		up(b, new Vector3(0, 0, 3));
		const arm = limb(b, 'arm_l');
		expect(b.cut(arm, arm.most)).toBe('limp');
		expect([b.does, arm.hurt]).toEqual(['kneel', 0]);
		run(b, 8, () => [['player', new Vector3(0, 0, 3)]], () => b.does !== 'kneel');
		expect(b.does).toBe('hunt');
	});

	it('lies down again when left alone, whole but for what it lost, and stays down for good once beaten', () => {
		const b = beast();
		up(b, new Vector3(0, 0, 3));
		b.cut(limb(b, 'chest'), 3);
		b.lose(SEAMS.at('whip', 0.1));
		expect(b.left).toBeLessThan(1);
		run(b, 40, () => []);
		expect([b.does, b.left]).toEqual(['sleep', 1]);
		expect(limb(b, 'whip')).toBeUndefined();

		while (!b.fallen) b.cut(limb(b, 'chest'), 2);
		const again = beast();
		again.resume(b.leave());
		run(again, 5, () => [['player', new Vector3(0, 0, 3)]]);
		expect([again.does, again.gone]).toEqual(['die', b.gone]);
	});

	it('pushes others out of its bones, and is met at its side', () => {
		const b = beast();
		up(b, new Vector3(0, 0, 7));
		for (const x of [0.1, -0.3]) {
			const at = { x: b.at.x + x, y: 0, z: b.at.z };
			b.shoulder(at, 0.3);
			expect(Math.hypot(at.x - b.at.x, at.z - b.at.z)).toBeGreaterThan(0.5);
		}
		const near = b.near(new Vector3(b.at.x + 4, 0, b.at.z));
		expect(near.distanceTo(b.at)).toBeLessThan(0.9);
		expect(near.x - b.at.x).toBeGreaterThan(0.4);
	});

	it('is stepped over where it lies low, but not while it stands', () => {
		const b = beast();
		const [chest, tail] = [limb(b, 'chest'), limb(b, 'tail')];
		for (const l of [chest, tail]) l.a.y = l.b.y = 0.5;
		expect(b.bars).toEqual(b.limbs);
		b.fallen = true;
		expect(b.bars).toContain(chest);
		expect(b.bars).not.toContain(tail);
	});

	it('takes a good fight to beat', () => {
		// Three parts a swing, the one aimed at taking twice the others.
		const swings = npcdb['bone-triceratops'].stats.hp / (4 * 2);
		expect(swings).toBeGreaterThan(10);
		expect(swings).toBeLessThan(25);
	});
});
