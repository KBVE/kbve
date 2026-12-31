import { Vector3 } from 'three';
import { createWorld } from 'bitecs';
import { expect, it } from 'vitest';
import { LOB } from './conjury';
import { Flight } from './flight';
import type { Game } from './game';

const floor = { struck: (a: Vector3, b: Vector3) => (b.y < 0 ? { at: a.clone().lerp(b, a.y / (a.y - b.y)), normal: new Vector3(0, 1, 0) } : null) };

it('falls as it goes when it is lobbed, and goes straight when it is not', () => {
	const game = { ecs: createWorld(), ground: floor, outside: false, realm: { in: false } } as unknown as Game;
	const goes = (lob: typeof LOB | null) => {
		const f = new Flight(game, 12, 30, 0.1);
		f.throws(new Vector3(0, 1.6, 0), new Vector3(0, 0.1, -1), 1, lob);
		for (let k = 0; k < 600; k++) {
			const on = f.update(1 / 60);
			if (on) return on;
		}
	};
	const [flask, bolt] = [goes(LOB)!, goes(null)!];
	expect(flask.wall).not.toBeNull();
	expect(-flask.at.z).toBeGreaterThan(5);
	expect(-flask.at.z).toBeLessThan(12);
	expect(bolt.wall).toBeNull();
	expect(bolt.at.y).toBeGreaterThan(3);
});
