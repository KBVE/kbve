import { describe, expect, it } from 'vitest';
import { Boons, lasting } from './boons';
import { Life } from './health';
import { kind, type Ref } from './pack';
import { itemdb } from './rows';
import { VENOM } from './spider';

const DT = 1 / 60;
const runs = (b: Boons, life: Life, seconds: number) => {
	const gone = [];
	for (let t = 0; t < seconds; t += DT) gone.push(...b.fades(DT, life));
	return gone;
};

describe('what is drunk and eaten', () => {
	it('sharpens the sword for a while, and no more for a second one', () => {
		const [b, life] = [new Boons(), new Life()];
		expect(b.edge).toBe(1);
		expect(b.take('rage-draught', life)).toBe(true);
		const keen = b.edge;
		expect(keen).toBeGreaterThan(1.2);
		expect([b.helps('rage-draught'), b.take('rage-draught', life), b.edge]).toEqual([false, false, keen]);
		expect(runs(b, life, 41)).toEqual(['sharpened']);
		expect(b.edge).toBe(1);
	});

	it('is worth something by its own row, whatever sharpens or hardens', () => {
		const strong = (Object.keys(itemdb) as Ref[]).flatMap((ref) => lasting(ref).filter((l) => l.of !== 'regen').map((l) => [ref, l.much] as const));
		expect(strong.map(([ref]) => ref)).toEqual(expect.arrayContaining(['rage-draught', 'iron-skin-potion']));
		for (const [ref, much] of strong) expect([ref, much > 0 && much < 1]).toEqual([ref, true]);
	});

	it('hardens the skin against harm', () => {
		const [b, life] = [new Boons(), new Life()];
		b.take('iron-skin-potion', life);
		const was = life.now;
		life.hurt(20);
		expect(was - life.now).toBe(13);
	});

	it('gives back health as time goes', () => {
		const [b, life] = [new Boons(), new Life()];
		life.now = 10;
		b.take('grilled-salmon', life);
		runs(b, life, 30);
		expect(life.now).toBe(10 + kind('grilled-salmon').food!.regen_per_second! * kind('grilled-salmon').food!.regen_duration!);
	});

	it('sickens whoever eats meat raw, but does not kill them, until it passes or an antidote is had', () => {
		const [b, life] = [new Boons(), new Life()];
		expect(b.helps('antidote')).toBe(false);
		life.now = 3;
		b.take('raw-beef', life);
		runs(b, life, 15);
		expect([life.now, b.ails.size, b.helps('antidote')]).toEqual([1, 1, true]);
		expect([b.take('antidote', life), b.ails.size]).toEqual([true, 0]);
		b.take('meat', life);
		runs(b, life, 26);
		expect(b.ails.size).toBe(0);
	});

	it.each([24, 30, 60, 75, 120, 144])('takes or gives the whole of its text at %i frames a second, and no more', (fps) => {
		const whole = (start: number, begins: (b: Boons, life: Life) => void) => {
			const [b, life] = [new Boons(), new Life()];
			life.now = start;
			begins(b, life);
			for (let t = 0; t < 40; t += 1 / fps) b.fades(1 / fps, life);
			return life.now - start;
		};
		expect(whole(30, (b) => b.ails.set('venom', { ...VENOM }))).toBe(-3);
		expect(whole(30, (b, life) => b.take('meat', life))).toBe(-10);
		for (const ref of Object.keys(itemdb) as Ref[])
			for (const { of, much, long } of lasting(ref)) if (of === 'regen' && long < 40) expect([ref, whole(1, (b, life) => b.take(ref, life))]).toEqual([ref, Math.min(new Life().most - 1, Math.round(much * long))]);
	});

	it('is over with death', () => {
		const [b, life] = [new Boons(), new Life()];
		b.take('rage-draught', life);
		life.dead = 0;
		b.fades(DT, life);
		expect(b.edge).toBe(1);
	});
});
