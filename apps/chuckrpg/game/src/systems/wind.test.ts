import { Vector2 } from 'three';
import { describe, expect, it } from 'vitest';
import { heavens } from '../day';
import source from '../day.ts?raw';
import { blows, wind } from './wind';

describe('the wind', () => {
	it('is never less than still nor more than a gale', () => {
		const out = Array.from({ length: 2000 }, (_, i) => blows(i * 0.05).strength).filter((s) => s < 0 || s > 1);
		expect(out).toEqual([]);
	});

	it('turns slowly, so clouds never jerk round', () => {
		const turns = Array.from({ length: 2000 }, (_, i) => Math.abs(blows((i + 1) * 0.05).way - blows(i * 0.05).way));
		expect(Math.max(...turns)).toBeLessThan(0.05);
	});

	it('carries the air the way it blows, and tells the shaders so', () => {
		const game = { hours: 9, wind: { way: new Vector2(), strength: 0, blows: new Vector2(), drift: new Vector2() } };
		const step = wind(game);
		for (let i = 0; i < 60; i++) step(1 / 60, i / 60);
		const { way } = blows(9);
		expect(game.wind.drift.length()).toBeGreaterThan(0.7);
		expect(game.wind.drift.clone().normalize().dot(new Vector2(Math.cos(way), Math.sin(way)))).toBeCloseTo(1, 5);
		expect(heavens.uDrift.value.equals(game.wind.drift)).toBe(true);
	});

	it('carries the clouds and the gusts the same way', () => {
		const reads = [...source.matchAll(/([+-])=?\s*(?:vec3\()?uDrift/g)].map((m) => m[1]);
		expect(reads.length).toBeGreaterThanOrEqual(5);
		expect(new Set(reads)).toEqual(new Set(['-']));
	});
});
