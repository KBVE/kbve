import { describe, expect, it } from 'vitest';
import { DARK, Life, written } from './health';
import { professiondb } from './rows';
import { Skills, needs, type Skill } from './skill';
import { roomier } from './traits';

describe('health', () => {
	it('is the wayfarer\'s, and goes no lower than nothing', () => {
		const life = new Life();
		expect(life.now).toBe(45);
		expect(life.hurt(5)).toBe(true);
		expect(life.now).toBe(40);
		life.hurt(999);
		expect([life.now, life.dead]).toEqual([0, 0]);
		expect(life.hurt(5)).toBe(false);
	});

	it('heals only what is missing, and has room for more in armor', () => {
		const life = new Life();
		expect(life.heal(15)).toBe(false);
		life.hurt(20);
		expect([life.heal(15), life.now]).toEqual([true, 40]);
		expect([life.heal(15), life.now]).toEqual([true, 45]);
		life.bolster(5);
		expect([life.heal(15), life.now]).toEqual([true, 50]);
		life.bolster(0);
		expect([life.now, life.most]).toEqual([45, 45]);
	});

	it('comes back once, whole, and is spared for a moment', () => {
		const life = new Life();
		life.hurt(45);
		let back = 0;
		for (let t = 0; t < DARK + 0.5; t += 1 / 60) back += Number(life.update(1 / 60));
		expect([back, life.now, life.dead]).toEqual([1, 45, null]);
		expect(life.hurt(5)).toBe(false);
		for (let i = 0; i < 120; i++) life.update(1 / 60);
		expect(life.hurt(5)).toBe(true);
	});
});

describe('health out of a save', () => {
	/** Someone with every profession at level 50, with `worn` more by their things, as a save has them. */
	const from = (health: number, worn = 0) => {
		const skills = new Skills(Object.fromEntries((Object.keys(professiondb) as Skill[]).map((s) => [s, needs(s, 50)])));
		const life = new Life();
		life.bolster(worn + roomier(skills, 'strength'));
		life.resumes(health, worn);
		return life;
	};
	/** Leaves and comes back, by the save or by what the zone was told, which has it as a 32-bit float. */
	const back = (life: Life, worn = 0) => {
		const kept: number = JSON.parse(JSON.stringify(written(life)));
		expect(Math.fround(kept)).toBeCloseTo(kept, 4);
		expect(from(Math.fround(kept), worn).now).toBeCloseTo(from(kept, worn).now, 4);
		return from(kept, worn);
	};

	it('is full now if it was full before there were traits, with what is worn', () => {
		expect([from(45).now, from(45).most]).toEqual([75, 75]);
		expect([from(50, 5).now, from(50, 5).most]).toEqual([80, 80]);
	});

	it('is no more than it was for who was hurt then', () => {
		for (const hurt of [1, 12, 44, 44.6]) expect(from(hurt).now).toBe(hurt);
		expect(from(45, 5).now, 'with room for 50').toBe(45);
	});

	it('is not mended by leaving and coming back twice, whatever it is and whatever is put on or off', () => {
		for (const worn of [0, 5, 10])
			for (let hurt = 0.5; hurt < 75 + worn; hurt += 0.5) {
				const life = from(45 + worn, worn);
				life.now = hurt;
				const once = back(life, worn);
				const twice = back(once, worn);
				expect(once.now).toBeLessThanOrEqual(hurt);
				expect(once.now).toBeGreaterThan(hurt - 0.02);
				expect(Math.ceil(once.now), 'as it is shown').toBe(Math.ceil(hurt));
				expect(twice.now).toBe(once.now);
				for (const other of [0, 5, 10]) expect(back(life, other).now).toBeLessThanOrEqual(hurt);
			}
	});

	it('stays full, and stays hurt once an old full one is hurt to just what was full', () => {
		const life = back(back(from(45)));
		expect(life.now).toBe(75);
		life.hurt(30);
		expect(Math.ceil(back(back(life)).now)).toBe(45);
	});

	it('is never written as a whole number but for the dead', () => {
		for (const now of [1, 44, 44.999999999, 45, 45.0000001, 60, 75]) expect(Number.isInteger(Math.fround(written({ now, most: 75 }))), `${now}`).toBe(false);
		expect(written({ now: 0, most: 75 })).toBe(0);
	});
});
