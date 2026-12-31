import { Mesh, MeshBasicMaterial, Texture, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { BURNT, Stubs, bits, candle, tall } from './candle';
import { CELL } from './dungeon';
import { eyed } from './eyed';
import { Shards } from './shards';
import { Chambers } from './chambers';
import { PROPS } from './props';
import { Warren } from './warren';
import { Wreck, batter } from './wreck';

const look = new MeshBasicMaterial();
const level = { collide: () => {}, ground: () => 0 };

describe('a candle', () => {
	it('stands on its foot with its flame at the origin, however far it has burnt', () => {
		for (const long of BURNT) {
			const g = candle(long);
			g.computeBoundingBox();
			const { min, max } = g.boundingBox!;
			expect(min.y).toBeCloseTo(-tall(long), 5);
			expect(max.y).toBeLessThan(0.01);
			expect(Math.max(max.x, max.z, -min.x, -min.z)).toBeLessThan(0.09);
			expect([...g.getAttribute('position').array, ...g.getAttribute('normal').array].every(Number.isFinite)).toBe(true);
		}
	});

	it('burns on tables, shelves and altars, can be struck there, and falls in bits with what it stands on', () => {
		const seen: Record<string, number> = { table: 0, shelf: 0, altar: 0, desk: 0 };
		for (let seed = 0; seed < 12; seed++) {
			const warren = new Warren(seed);
			const chambers = new Chambers(warren, look, look);
			const wreck = new Wreck(warren.footing, look);
			const game = { warren, chambers, wreck, shards: new Shards(new Texture()) };
			chambers.update(warren.start, Infinity);
			const all = warren.near(warren.start).flatMap(({ bx, bz }) => warren.block(bx, bz).props);
			const sticks = all.filter((p) => p.kind === 'candle');
			expect(chambers.candles().length).toBe(sticks.length);
			expect(new Set(all.map((p) => p.id)).size).toBe(all.length);
			const loose = new Set<string>();
			for (const c of sticks) {
				const base = all.find((p) => p.id === c.on)!;
				seen[base.kind]++;
				const shown = chambers.drawn(c)[0].getWorldPosition(new Vector3());
				expect(Math.hypot(shown.x - c.x, shown.z - c.z)).toBeLessThan(1e-6);
				expect(chambers.candles().some(({ at }) => at.distanceTo(shown) < 0.05)).toBe(true);
				// From where the room is, at its own height.
				const out = new Vector3((Math.floor(base.x / CELL) + 0.5) * CELL - base.x, 0, (Math.floor(base.z / CELL) + 0.5) * CELL - base.z);
				if (Math.abs(out.x) > Math.abs(out.z)) out.z = 0;
				else out.x = 0;
				const middle = new Vector3(c.x, c.y! + 0.12, c.z);
				const eye = middle.clone().add(out.setLength(1.2)).setY(1.62);
				if (eyed(eye, middle.clone().sub(eye).normalize(), warren, []) === c) loose.add(base.kind);
				const before = wreck.stubs.pieces.length;
				const least = Math.min(48, before + 3);
				// Some of what they stand on never breaks.
				const whole = !PROPS[base.kind].blows;
				batter(game, whole ? c : base, middle, out.clone().normalize().negate());
				while (warren.standing(base) && !whole) batter(game, base, middle, out.clone().normalize().negate());
				expect(warren.standing(c)).toBe(false);
				expect(wreck.stubs.pieces.length).toBeGreaterThanOrEqual(least);
				expect(chambers.candles().some(({ at }) => at.distanceTo(shown) < 0.05)).toBe(false);
			}
			for (const p of sticks.map((c) => all.find((q) => q.id === c.on)!.kind)) expect(loose.has(p)).toBe(true);
		}
		expect(Math.min(seen.table, seen.shelf, seen.altar)).toBeGreaterThan(5);
	});

	it('breaks into bits that fall, lie and sink away', () => {
		for (const long of BURNT) {
			expect(bits(long).length).toBe(3);
			const stubs = new Stubs(level, look);
			stubs.scatter(bits(long), new Vector3(1, PROPS.table.h, 2), new Vector3(0, 0, -1));
			expect(Math.min(...stubs.pieces.map((p) => p.at.y))).toBeGreaterThan(PROPS.table.h);
			for (let i = 0; i < 60 * 5; i++) stubs.update(1 / 60);
			for (const p of stubs.pieces) {
				expect(p.state).toBe('lying');
				expect(p.at.y).toBeLessThan(0.07);
			}
			expect(stubs.group.children.every((m) => m instanceof Mesh)).toBe(true);
			for (let i = 0; i < 60 * 25; i++) stubs.update(1 / 60);
			expect([stubs.pieces.length, stubs.group.children.length]).toEqual([0, 0]);
		}
	});
});
