import { Vector3 } from 'three';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { Enemy, Folk, type Game } from '../game';
import { footing } from '../valley';
import type { Seen } from './track';

const updates: unknown[] = [];
vi.mock('./fellow', () => ({ Fellow: class { update = (...all: unknown[]) => void updates.push(all); } }));
const { Frights } = await import('./frights');

const SMITH = 7;
const seen = (x: number, sheathed: boolean, blows = 0) => ({ x, y: 0, z: 0, yaw: 0, sheathed, blows }) as Seen;

describe('those of the village in danger', () => {
	const make = () => {
		const foe = { at: new Vector3(), figure: { rotation: { y: 1 } }, struck: 3, step: 1, fallen: null as object | null, stow: vi.fn(), level: null as unknown, glances: true };
		(Enemy as unknown[])[SMITH] = foe;
		(Folk as unknown[])[SMITH] = {};
		const game = { astride: new Set(), eyes: [], stage: { camera: { position: new Vector3() } } } as unknown as Game;
		return { foe, frights: new Frights(game, { add: () => null! }) };
	};
	const fears = (fights: boolean) => ((Folk as unknown[])[SMITH] = { fear: { fights } });
	const near = (own: number, other: number) => (): [number, number] => [own, other];
	afterEach(() => {
		delete Enemy[SMITH];
		delete Folk[SMITH];
	});

	it('are told of by the nearest page alone, and only while they are', () => {
		const { foe, frights } = make();
		frights.run(0.1, 0, [SMITH], near(5, 9));
		expect(frights.told([SMITH])).toEqual([]);
		fears(true);
		frights.run(0.1, 0, [SMITH], near(9, 5));
		expect(frights.told([SMITH])).toEqual([]);
		frights.run(0.1, 0, [SMITH], near(5, 9));
		foe.struck++;
		expect(frights.told([SMITH])).toEqual([{ name: 'folk 0\tvillager', at: [0, 0, 0, 1, 0, 1, 1, 1, 0, 0, 0, 0] }]);
		foe.fallen = {};
		frights.run(0.1, 0, [SMITH], near(5, 9));
		expect(frights.told([SMITH])).toEqual([]);
	});

	it('go as the page that has them tells, and are let go once it no longer does', () => {
		const { foe, frights } = make();
		frights.hear(2, [{ id: 'folk 0', seen: seen(4, false), by: 'other' }]);
		frights.run(0.1, 2, [SMITH], near(9, 5));
		expect([frights.follows(SMITH), frights.moves(SMITH, 0), updates.length]).toEqual([true, 'fights', 1]);
		frights.hear(4, [{ id: 'folk 0', seen: seen(4, true), by: 'other' }]);
		expect(frights.moves(SMITH, 0)).toBe('runs');
		expect(foe.stow).toHaveBeenLastCalledWith(true);
		frights.hear(6, []);
		frights.run(0.1, 6, [SMITH], near(9, 5));
		expect([frights.follows(SMITH), frights.moves(SMITH, 0), foe.level, foe.glances]).toEqual([false, null, footing, false]);
	});

	it('are taken over with their blows counted on', () => {
		const { frights } = make();
		fears(true);
		frights.hear(2, [{ id: 'folk 0', seen: seen(4, false, 8), by: 'other' }]);
		frights.run(0.1, 2, [SMITH], near(9, 5));
		frights.hear(4, [{ id: 'folk 0', seen: seen(4, false, 8), by: null }]);
		frights.run(0.1, 4, [SMITH], near(5, 9));
		expect(frights.told([SMITH])[0].at[5]).toBe(8);
	});
});
