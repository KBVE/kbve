import { describe, expect, it } from 'vitest';
import type { Claimed } from '../claims';
import type { Game } from '../game';
import { Pack, PORTRAIT } from '../pack';
import type { Prop } from '../props';
import { unhang } from './portraits';

describe('a painting two reach for', () => {
	const p = { id: '0,0,3', kind: 'painting', x: 0, y: 1, z: 0, which: 2 } as unknown as Prop;
	const make = () => {
		const asked: [string, (how: Claimed) => void][] = [];
		const stripped: string[] = [];
		const pack = new Pack();
		const game = { pack, apart: false, arbiter: { claim: (id: string, done: (how: Claimed) => void) => asked.push([id, done]) }, warren: { standing: () => true, worked: new Set(), strip: ({ id }: Prop) => stripped.push(id) } };
		return { game, take: () => unhang(game as unknown as Game, p), asked, stripped, has: () => pack.count(PORTRAIT) };
	};

	it('is had once the zone says so, and not by who was told no', () => {
		const { take, asked, stripped, has } = make();
		take();
		expect([asked[0][0], has(), stripped]).toEqual(['loot 0,0,3', 0, []]);
		asked[0][1]('made');
		expect([has(), stripped]).toEqual([1, ['0,0,3']]);
		take();
		asked[1][1]('taken');
		expect(has()).toBe(1);
	});

	it('stays on its wall while the zone cannot be asked', () => {
		const { game, take, has, stripped } = make();
		Object.assign(game, { arbiter: null, apart: true });
		take();
		expect([has(), stripped]).toEqual([0, []]);
		game.apart = false;
		take();
		expect(has()).toBe(1);
	});
});
