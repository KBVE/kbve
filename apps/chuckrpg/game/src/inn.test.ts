import { readFileSync } from 'node:fs';
import { Vector3 } from 'three';
import { expect, it } from 'vitest';
import { FOLK, INN, Walk, apart, post, through, task } from './folk';
import { GIRTH } from './foe';
import { furnished, goods } from './household';
import PLANS from './houses.json';
import { Tapers, glows } from './inn';
import { HAMLET, floor, footing, founded, type Stand } from './valley';

founded(INN, furnished(JSON.parse(readFileSync(new URL(`./stands/${HAMLET[INN].house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[HAMLET[INN].house as keyof typeof PLANS])));
const keeper = FOLK.find((v) => v.id === 'night innkeeper')!;

it('every candle of the inn burns all night and none by day', () => {
	const tapers = new Tapers();
	expect(tapers.all.length).toBe(18);
	expect(tapers.all.filter((t) => t.by).length).toBe(10);
	for (const hours of [12, 20, 24 * 3 + 2, 24 * 5 + 21]) {
		tapers.settle(hours);
		expect(tapers.all.every((t) => t.lit === glows(hours))).toBe(true);
	}
	expect([12, 20, 26, 45].map(glows)).toEqual([false, true, true, true]);
});

it('the innkeeper walks to each candle in reach and lights it before dark, and puts all out before her night is over', () => {
	for (const [from, until] of [[18.4, 19.6], [5, 6]]) {
		const tapers = new Tapers();
		tapers.settle(from - 0.1);
		let hours = from;
		expect(task(keeper, hours)).toBe('work');
		const at = { x: post(keeper, hours).x, z: post(keeper, hours).z };
		let y = floor(INN) + 0.02;
		for (let due = tapers.due(hours); due; due = tapers.due(hours)) {
			const by = due.by!;
			const walk = new Walk(through(INN, at, by));
			for (let on = walk.step(at, y, 0); on; on = walk.step(at, y, 1 / 30)) {
				expect(on.through).toBe(false);
				[at.x, at.z] = [at.x + (on.x * 1.9) / 30, at.z + (on.z * 1.9) / 30];
				footing.collide(at, GIRTH, y);
				y = footing.ground(at, GIRTH, y);
				hours += 1 / 30 / 60;
			}
			// Not on a stool.
			expect(Math.abs(y - floor(INN))).toBeLessThan(0.1);
			expect(apart(at, due.at)).toBeLessThan(1.3);
			const was = due.lit;
			while (due.lit === was) {
				tapers.tend(1 / 30, hours);
				hours += 1 / 30 / 60;
			}
		}
		while (tapers.all.some((t) => t.lit !== glows(hours))) {
			tapers.follow(1 / 30, hours);
			hours += 1 / 30 / 60;
		}
		expect(hours).toBeLessThan(until);
	}
});

it('the nearest candles light the room, and none comes or goes at once as one walks through it', () => {
	const tapers = new Tapers();
	tapers.settle(20);
	const [a, b] = [tapers.all[0].at, tapers.all[7].at];
	let was = new Map<Vector3, number>();
	for (let t = 0; t <= 1; t += 0.005) {
		const now = new Map(tapers.shine(a.clone().lerp(b, t)).map((g) => [g.at, g.lit]));
		expect(now.size).toBe(3);
		if (was.size) for (const at of new Set([...was.keys(), ...now.keys()])) expect(Math.abs((now.get(at) ?? 0) - (was.get(at) ?? 0))).toBeLessThan(0.15);
		was = now;
	}
	tapers.settle(12);
	expect(tapers.shine(a)).toEqual([]);
});
