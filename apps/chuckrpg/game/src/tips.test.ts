import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Arrows } from './arrows';
import { ARROW, BOW, Pack, SWORD, tippedOf, type Ref } from './pack';
import { surface } from './psx';
import { Venom } from './spells/venom-bolt';
import { TIPS, quiver, tip as puts, tips as goes } from './tips';

const [POISON, WAX, ORE]: Ref[] = ['fly-agaric', 'natural-beeswax', 'crystal-ore'];
const { arrows: SHOTS, blows: BLOWS } = TIPS[POISON]!;
const start = () => {
	const game = { pack: new Pack(), tipped: quiver() };
	game.pack.add(POISON, 3);
	game.pack.add(WAX, 3);
	game.pack.add(ORE, 1);
	return game;
};

type Has = ReturnType<typeof start>;
const [tip, tips] = [(game: Has, ref = POISON) => puts(game, ref), (game: Has, ref = POISON) => goes(game, ref)];
const blade = (pack: Pack) => tippedOf(pack.worn.by_slot[SWORD]);

describe('what is put on blades and arrows', () => {
	it('goes on the blade in hand, once until some of it is gone', () => {
		const game = start();
		expect(tips(game)).toBe('blade');
		tip(game);
		expect([blade(game.pack)?.left, game.pack.count(POISON), tips(game)]).toEqual([BLOWS, 2, null]);
		tip(game);
		expect(game.pack.count(POISON)).toBe(2);
		game.pack.tips('poison', BLOWS - 1);
		expect(tips(game)).toBe('blade');
		game.pack.tips('poison', 0);
		expect(blade(game.pack)).toBeNull();
	});

	it('stays on the blade while it is put away and in a save', () => {
		const game = start();
		tip(game);
		const again = new Pack(JSON.parse(JSON.stringify(game.pack.kept)));
		expect(blade(again)).toEqual({ of: 'poison', left: BLOWS });
	});

	it('goes on arrows while the bow is in hand, and on no more than there are', () => {
		const game = start();
		game.pack.worn.by_slot[SWORD] = { item_ref: BOW, count: 1, wear: 0, tier: 0 };
		expect(tips(game)).toBeNull();
		game.pack.add(ARROW, 4);
		tip(game);
		expect(game.tipped.arrows).toBe(4);
		game.pack.add(ARROW, 40);
		tip(game);
		expect([game.tipped.arrows, game.pack.count(POISON)]).toEqual([SHOTS, 1]);
	});

	it('puts wax for burning in place of poison, and poison in place of that', () => {
		const game = start();
		tip(game);
		expect(tips(game, WAX)).toBe('blade');
		tip(game, WAX);
		expect(blade(game.pack)?.of).toBe('fire');
		game.pack.worn.by_slot[SWORD] = { item_ref: BOW, count: 1, wear: 0, tier: 0 };
		game.pack.add(ARROW, 20);
		for (const [ref, of] of [[WAX, 'fire'], [POISON, 'poison'], [ORE, 'frost']] as const) {
			tip(game, ref);
			expect(game.tipped).toEqual({ of, arrows: TIPS[ref]!.arrows });
		}
		expect(quiver(JSON.parse(JSON.stringify(game.tipped)))).toEqual(game.tipped);
	});

	it('is on an arrow until it hits something', () => {
		const arrows = new Arrows(surface({}), { ground: () => 0, struck: () => null } as never, () => 1);
		const a = arrows.loose(new Vector3(0, 1, 0), new Vector3(0, 1, 5), 1, null, 'fire');
		const met: unknown[] = [];
		const meets = (of: typeof a, _: Vector3, to: Vector3) => {
			met.push(of.tipped);
			return to.z > 1 ? { at: to.clone(), held: { holds: () => true } } : null;
		};
		for (let i = 0; i < 20; i++) arrows.update(1 / 60, meets, null);
		expect([met.every(Boolean), a.held !== null, a.tipped]).toEqual([true, true, null]);
	});

	it('takes six points in all', () => {
		const ill = new Venom<string>();
		ill.add(1, 'wolf');
		let hurts = 0;
		for (let i = 0; i < 100; i++) hurts += ill.update(0.5, () => true).length;
		expect(hurts).toBe(6);
	});
});
