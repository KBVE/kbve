import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { CELL } from './dungeon';
import { GIRTH } from './foe';
import { Fray, type Fighter, type Player } from './fray';
import { PORTRAIT, Pack, printed } from './pack';
import { Warren } from './warren';
import { Ways } from './ways';

const DT = 1 / 60;
const gap = (a: { x: number; z: number }, b: { x: number; z: number }) => Math.hypot(a.x - b.x, a.z - b.z);

class Walker implements Fighter {
	figure = { rotation: { y: 0 } };
	hits = 0;
	by = null;
	armed = true;
	reach = 1.1;
	blows = 3;
	stopped = 0;
	constructor(
		readonly at: Vector3,
		readonly scouts: boolean,
	) {}
	walk(way: Vector3 | null, pace: number): void {
		if (way) this.at.addScaledVector(way, pace * DT);
	}
	face(): void {}
	raise(): void {}
}

describe('a portrait', () => {
	it('is gone from its wall for good, whole, and keeps its face in the pack', () => {
		const warren = new Warren(7);
		const p = Array.from({ length: 49 }, (_, i) => warren.block((i % 7) - 3, Math.floor(i / 7) - 3).props).flat().find((q) => q.kind === 'painting')!;
		let broke = 0;
		warren.broke = () => broke++;
		warren.strip(p);
		expect([warren.standing(p), broke]).toEqual([false, 0]);
		const later = new Warren(7);
		later.restore(JSON.parse(JSON.stringify(warren.keep())), warren.start);
		expect(later.standing(p)).toBe(false);

		const pack = new Pack();
		expect(pack.add(PORTRAIT, 1, 9)).toBe(0);
		expect(printed(pack.part(PORTRAIT)!)).toBe(9);
		expect(pack.part(PORTRAIT)).toBeNull();
	});
});

describe('the way ahead', () => {
	const hall = (open: (x: number, z: number) => boolean) => new Ways({ open, props: () => [], swung: () => 0 });

	it('goes straight on, round a corner, and not back past whoever it is ahead of', () => {
		// Up a passage along -z that turns to +x.
		const ways = hall((x, z) => (x === 0 && z >= -3 && z <= 4) || (z === -3 && x >= 0 && x < 8));
		const middle = (x: number, z: number) => ({ x: (x + 0.5) * CELL, z: (z + 0.5) * CELL });
		const far = middle(0, 1);
		ways.update(DT, far);
		const on = ways.ahead(far, 0, 7)!;
		expect(on.z).toBeLessThan(far.z - 5.5);
		expect(Math.abs(on.x - far.x)).toBeLessThan(0.7);
		const near = middle(0, -2);
		ways.update(1, near);
		const round = ways.ahead(near, 0, 7)!;
		expect(round.x).toBeGreaterThan(near.x + 2);
		expect(round.z).toBeLessThan(near.z - 1);
		const end = middle(7, -3);
		ways.update(1, end);
		expect(ways.ahead(end, -Math.PI / 2, 7)).toBeNull();
	});

	it('does not go over an edge', () => {
		const ways = new Ways({ open: () => true, props: () => [], swung: () => 0, bed: (_, z) => (z < -1 ? 1.7 : 0) });
		const at = { x: 0.2, z: 0.2 };
		ways.update(DT, at);
		expect(ways.ahead(at, 0, 7)?.z ?? 0).toBeGreaterThan(-CELL);
	});

	it('is walked by a scout through a real level, doors and all, before the player gets there', () => {
		for (const seed of [3, 7, 21]) {
			const warren = new Warren(seed);
			const ways = new Ways(warren);
			const { start } = warren;
			const player: Player = { at: new Vector3(start.x, 0, start.z), yaw: warren.outlook, dead: false };
			const scout = new Walker(player.at.clone().add(new Vector3(0.5, 0, 0.5)), true);
			const fray = new Fray(() => 'ally', { sees: () => false, way: (who, dt, a, b) => ways.way(who, dt, a, b, true), ahead: (at, yaw, most) => ways.ahead(at, yaw, most) });
			let before = 0;
			let frames = 0;
			const leads = {};
			for (let i = 0; i < 60 * 12; i++) {
				// The player keeps going to where the scout waits.
				const on = ways.way(leads, DT, player.at, scout.at, true);
				if (on && gap(player.at, scout.at) > 3) player.at.addScaledVector(on, 2.4 * DT);
				player.yaw = Math.atan2(player.at.x - scout.at.x, player.at.z - scout.at.z);
				ways.update(DT, player.at);
				fray.update(DT, new Map([[0, scout]]), player);
				const door = ways.door(scout, scout.at);
				if (door) warren.push(door, scout.at);
				warren.footing.collide(scout.at, GIRTH, 0);
				warren.footing.collide(player.at, GIRTH, 0);
				if (i > 120) [before, frames] = [before + gap(scout.at, player.at), frames + 1];
			}
			expect(before / frames).toBeGreaterThan(2.4);
			expect(gap(player.at, start)).toBeGreaterThan(6);
		}
	});
});

describe('a scout', () => {
	it('keeps ahead as the player walks and turns, while others keep to their places behind', () => {
		const player: Player = { at: new Vector3(), yaw: 0, dead: false };
		const all = [new Walker(new Vector3(1, 0, 2), false), new Walker(new Vector3(-1, 0, 2), true)];
		const ways = new Ways({ open: () => true, props: () => [], swung: () => 0 });
		const fray = new Fray(() => 'ally', { sees: () => false, way: (who, dt, a, b) => ways.way(who, dt, a, b, true), free: () => true, ahead: (at, yaw, most) => ways.ahead(at, yaw, most) });
		const bodies = new Map(all.map((b, i) => [i, b] as const));
		const walk = (seconds: number, way: Vector3) => {
			for (let i = 0; i < seconds * 60; i++) {
				player.at.addScaledVector(way, 2.4 * DT);
				ways.update(DT, player.at);
				fray.update(DT, bodies, player);
			}
		};
		const ahead = (b: Walker, way: Vector3) => b.at.clone().sub(player.at).dot(way);
		for (const way of [new Vector3(0, 0, -1), new Vector3(1, 0, 0), new Vector3(0, 0, 1)]) {
			walk(6, way);
			expect(ahead(all[1], way)).toBeGreaterThan(3.5);
			expect(ahead(all[0], way)).toBeLessThan(0);
			walk(2, new Vector3());
			const there = all[1].at.clone();
			walk(2, new Vector3());
			expect(all[1].at.distanceTo(there)).toBeLessThan(0.5);
		}
	});
});
