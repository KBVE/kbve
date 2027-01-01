import { beforeAll, describe, expect, it } from 'vitest';
import { dice } from '../dungeon';
import { LIES } from '../loot';
import type { Pack, Ref, Some } from '../pack';
import { DEAD, Page, World, both, key, sum, type Has } from './two.fixture';

const [SWORD, BOW, ARROW, COIN, JACKET, PHOTO, EDGE] = ['iron-sword', 'recurve-bow', 'arrow', 'coin', 'red-jacket', 'old-polaroid', 'sigil-of-the-edge'] as Ref[];
const one = (ref: Ref, is: Omit<Some, 'ref' | 'count'> = {}, count = 1): Some => ({ ref, count, ...is });
const [MINE, THEIRS, WORN] = [one(SWORD, { sigil: EDGE }), one(SWORD), one(SWORD, { wear: 4 })];

let mods: Awaited<ReturnType<typeof both>>;
// All modules are loaded twice, which takes a busy runner more than the 10 s a hook has.
beforeAll(async () => void (mods = await both()), 180_000);

let last = 0;
/** One of the dead with this on them, whom the zone knows or does not, and two players there. */
function meet(on: Some[], known: boolean, a: Has, b: Has) {
	const id = known ? `0,0,${++last}` : `raid ${++last} 0`;
	DEAD.on.set(id, on);
	if (known) {
		const most = Object.fromEntries(on.map(({ ref, count }) => [ref, count]));
		if (a.bow) Object.assign(most, { [BOW]: 1 });
		if (a.arrows) most[ARROW] = a.arrows;
		DEAD.most.set(id, most);
	}
	const world = new World(id);
	const pages = [new Page(mods[0], world, a), new Page(mods[1], world, b)] as const;
	return { world, pages, settles: () => settles(pages) };
}
/** All that was told is heard, until there is nothing more to tell. */
function settles(pages: readonly Page[]): void {
	for (let i = 0; i < 6; i++) {
		for (const page of pages) page.tells();
		for (const page of pages) page.hears();
		if (i === 2) for (const page of pages) page.saves();
	}
}
const has = (all: Record<string, number>, some: Some): number => all[key(some)] ?? 0;
const counts = (page: Page, pack: Pack | null) => (pack ? sum(page.on(pack)) : null);
const together = (a: Record<string, number>, b: Record<string, number>) => Object.fromEntries([...new Set([...Object.keys(a), ...Object.keys(b)])].sort().map((k) => [k, (a[k] ?? 0) + (b[k] ?? 0)]));
/** What there is too many or too few of. */
const over = (are: Record<string, number>, should: Record<string, number>): string => [...new Set([...Object.keys(are), ...Object.keys(should)])].map((k) => [k, (are[k] ?? 0) - (should[k] ?? 0)] as const).flatMap(([k, n]) => (n ? `${k}: ${n}` : [])).join();
/** The zone's books of an account are what is in the pack. */
function books(page: Page): void {
	if (!page.account) return;
	const by: Record<string, number> = {};
	for (const { ref, count } of page.on(page.pack)) by[ref] = (by[ref] ?? 0) + count;
	expect(page.zone.have).toEqual(by);
}

const whom = [
	['two accounts, one of the dungeon’s', true, true, true],
	['two accounts, one of a raid', false, true, true],
	['a guest and an account, one of the dungeon’s', true, false, true],
	['a guest and an account, one of a raid', false, false, true],
	['two guests', true, false, false],
] as const;

describe.each(whom)('what two players put on one of the dead: %s', (_, known, first, second) => {
	const swords = (on: Some[], a: Some[] = [WORN], b: Some[] = [MINE]) => meet(on, known, { account: first, has: a }, { account: second, has: b });

	it.each([true, false])('stays there while another puts their own on and takes it back (the dead has one: %s)', (dead) => {
		const { pages: [a, b], settles, world } = swords(dead ? [THEIRS] : []);
		b.puts(MINE);
		settles();
		a.puts(WORN);
		settles();
		a.gets(WORN);
		settles();
		expect(counts(b, b.body)).toEqual(sum([MINE, ...(dead ? [THEIRS] : [])]));
		expect(counts(a, a.body)).toEqual(sum(dead ? [THEIRS] : []));
		expect(world.taken[SWORD] ?? 0).toBe(0);
		b.gets(MINE);
		settles();
		expect([a.mine, b.mine]).toEqual([sum([WORN]), sum([MINE])]);
		[a, b].forEach(books);
	});

	it.each([[MINE, WORN], [WORN, MINE], [THEIRS, THEIRS]])('has the dead one’s go and not the player’s where another takes that (%j, %j)', (mine, other) => {
		const { pages: [a, b], settles } = swords([THEIRS], [other], [mine]);
		b.puts(mine);
		settles();
		a.gets(THEIRS);
		settles();
		expect([counts(a, a.body), counts(b, b.body)]).toEqual([{}, sum([mine])]);
		b.gets(mine);
		settles();
		expect([a.mine, b.mine]).toEqual([sum([other, THEIRS]), sum([mine])]);
		[a, b].forEach(books);
	});

	it.each([[MINE, WORN], [WORN, MINE]])('is with whoever put it there where both took the dead one’s at once (%j, %j)', (mine, other) => {
		for (const quick of [0, 1])
			for (const back of [true, false]) {
				const { pages, settles, world } = swords([one(SWORD, { wear: 1 })], [other], [mine]);
				const [a, b] = pages;
				b.puts(mine);
				a.puts(other);
				settles();
				if (back) b.gets(mine);
				for (const page of pages) page.gets(one(SWORD, { wear: 1 }));
				pages[quick].tells();
				settles();
				for (const page of pages) if (page.body?.count(SWORD)) page.all();
				settles();
				expect(sum([one(SWORD, { wear: 1 }), mine, other])).toEqual(together(a.mine, b.mine));
				expect(has(b.mine, mine), 'mine').toBe(1);
				expect(has(a.mine, other), 'the other’s').toBe(1);
				expect(world.taken[SWORD]).toBe(1);
				pages.forEach(books);
			}
	});

	it('goes with the player who took it back as another had the dead one’s, unheard', () => {
		const { pages: [a, b], settles } = swords([THEIRS]);
		b.puts(MINE);
		settles();
		a.gets(THEIRS);
		a.tells();
		b.gets(MINE);
		settles();
		expect([a.mine, b.mine]).toEqual([sum([WORN, THEIRS]), sum([MINE])]);
		expect(counts(b, b.body)).toEqual({});
		[a, b].forEach(books);
	});

	it('is there again after a load in between', () => {
		const { pages: [a, b], settles } = swords([THEIRS]);
		b.puts(MINE);
		settles();
		a.puts(WORN);
		a.gets(WORN);
		settles();
		if (b.account) b.loads();
		if (b.account) settles();
		a.gets(THEIRS);
		settles();
		expect([a.mine, b.mine]).toEqual([sum([WORN, THEIRS]), sum([MINE])]);
		[a, b].forEach(books);
	});

	it('lies there where the player goes far off, and where another gets the body up', () => {
		for (const way of ['leaves', 'raises'] as const) {
			const { pages: [a, b], settles } = swords([THEIRS, one(JACKET)], [WORN], [MINE, one(COIN, {}, 5)]);
			b.puts(MINE);
			b.puts(one(COIN, {}, 3));
			settles();
			if (way === 'leaves') b.leaves();
			else a.raises();
			settles();
			expect(b.mine).toEqual(sum([MINE, one(COIN, {}, 5)]));
			expect(sum(b.lies)).toEqual(sum([MINE, one(COIN, {}, 3)]));
			for (const item of [...b.lies]) b.picks(item);
			settles();
			expect([counts(b, b.pack), b.lies]).toEqual([sum([MINE, one(COIN, {}, 5)]), []]);
			books(b);
		}
	});

	it('is not lost by a save as the body gets up, nor by a load then', () => {
		for (const loads of second ? [false, true] : [false]) {
			const { pages: [, b], settles } = swords([one(COIN)], [WORN], [one(JACKET, { sigil: EDGE }), MINE]);
			b.puts(one(JACKET, { sigil: EDGE }));
			b.puts(MINE);
			settles();
			b.raises();
			b.saves();
			settles();
			if (loads) b.loads();
			else b.stands(true);
			settles();
			expect(has(b.mine, one(JACKET, { sigil: EDGE }))).toBe(1);
			expect(has(b.mine, MINE)).toBe(1);
			for (const item of [...b.lies]) b.picks(item);
			settles();
			books(b);
		}
	});
});

describe.each(whom.filter(([, known, , second]) => known && second))('what was taken off the dead and laid down before it was refused: %s', (_, known, first, second) => {
	const refused = (own: Some, goes: 'stays' | 'runs out') => {
		const m = meet([THEIRS], known, { account: first, has: [] }, { account: second, has: [own] });
		const [a, b] = m.pages;
		a.gets(THEIRS);
		b.gets(THEIRS);
		b.lets(THEIRS);
		a.tells();
		if (goes === 'runs out') b.game.drops.clock.now += LIES;
		m.settles();
		// What ran out of time is gone with the next frame, and that is told.
		b.game.drops.update(0, { x: 90, y: 0, z: 90 });
		m.settles();
		m.pages.forEach(books);
		const swords = (all: readonly Some[]) => sum(all.filter(({ ref }) => ref === SWORD).map(({ ref, count, wear }) => one(ref, { wear }, count)));
		expect(a.mine).toEqual(sum([THEIRS]));
		return { pack: swords(b.on(b.pack)), lies: swords(b.lies), piles: swords([...b.zone.piles.values()].flat()) };
	};

	it.each(['stays', 'runs out'] as const)('leaves the player their own, which is unlike it (it %s)', (goes) => {
		expect(refused(WORN, goes)).toEqual({ pack: sum([WORN]), lies: {}, piles: {} });
	});

	it('leaves one sword where the player had one just like it, be it the one on the ground', () => {
		expect(refused(THEIRS, 'stays')).toEqual({ pack: {}, lies: sum([THEIRS]), piles: sum([THEIRS]) });
	});
});

describe.each(whom)('an archer whose bow had no room in their bag: %s', (_, known, first, second) => {
	const archer = () => meet([one(COIN, {}, 2)], known, { account: first, has: [one(BOW, { sigil: EDGE }), one(ARROW, {}, 2)], bow: true, arrows: 6 }, { account: second, has: [one(BOW, { wear: 3 })], bow: true, arrows: 6 });
	const strung = (page: Page) => [has(page.mine, one(BOW)), has(page.mine, one(ARROW))];
	const picks = ({ pages, settles }: ReturnType<typeof meet>) => {
		for (const page of pages) {
			for (const item of [...page.lies]) page.picks(item);
			settles();
		}
	};

	it.each([0, 1])('leaves one bow and one set of arrows between two who both raise them at once (%s first)', (quick) => {
		const m = archer();
		for (const page of m.pages) page.raises();
		m.pages[quick].tells();
		m.settles();
		picks(m);
		for (const page of m.pages) page.stands(true);
		picks(m);
		const [a, b] = m.pages;
		expect(together(a.mine, b.mine)).toEqual(sum([one(BOW, { sigil: EDGE }), one(BOW, { wear: 3 }), one(BOW), one(ARROW, {}, 8), one(COIN, {}, 2)]));
		expect([has(a.mine, one(BOW, { sigil: EDGE })), has(b.mine, one(BOW, { wear: 3 }))]).toEqual([1, 1]);
		m.pages.forEach(books);
	});

	it('has what sank away before it was known to be another’s be that, and not one like it that the player had', () => {
		const m = meet([one(COIN, {}, 2)], known, { account: first, has: [], bow: true, arrows: 6 }, { account: second, has: [one(BOW), one(ARROW, {}, 2)], bow: true, arrows: 6 });
		const [a, b] = m.pages;
		for (const page of m.pages) page.raises();
		a.tells();
		b.game.drops.clock.now += LIES;
		m.settles();
		// Whose character the zone keeps hears of it as they take it up.
		b.game.drops.update(0, { x: 90, y: 0, z: 90 });
		picks(m);
		expect([strung(a), strung(b), b.lies]).toEqual([[1, 6], [1, 2], []]);
		m.pages.forEach(books);
	});

	it.each([[true, false], [false, true], [true, true]])('leaves one bow and one set of arrows where they were looked at before one of them raises them (%s, %s)', (one0, one1) => {
		for (const quick of [0, 1]) {
			const m = archer();
			m.pages.forEach((page, i) => [one0, one1][i] && page.looks());
			m.settles();
			m.pages[quick].raises();
			m.settles();
			picks(m);
			const [a, b] = m.pages;
			expect(strung(a).map((n, i) => n + strung(b)[i])).toEqual([1, 8]);
			m.pages.forEach(books);
		}
	});

	it.each(['hears of it', 'has looked, and hears of it'])('has nothing more to give to one who %s, but what that one put there', (how) => {
		const m = archer();
		const [a, b] = m.pages;
		if (how.startsWith('has')) {
			b.looks();
			b.puts(one(BOW, { wear: 3 }));
			m.settles();
		}
		a.raises();
		m.settles();
		picks(m);
		expect([strung(a), strung(b), has(b.mine, one(BOW, { wear: 3 }))]).toEqual([[1, 8], [0, 0], 1]);
		m.pages.forEach(books);
	});

	it('leaves them once where one of the dead gets the body up for both', () => {
		// Whose characters the zone keeps are told apart as they take them up.
		for (const quick of [0, 1]) {
			const m = archer();
			for (const page of m.pages) page.roused();
			m.pages[quick].tells();
			m.settles();
			picks(m);
			const [a, b] = m.pages;
			expect(strung(a).map((n, i) => n + strung(b)[i])).toEqual([1, 8]);
			m.pages.forEach(books);
		}
	});
});

describe.each(whom)('what was the first dead one’s and is on another by the time it is known to be gone: %s', (_, known, first, second) => {
	it.each([true, false].flatMap((open) => [true, false].flatMap((own) => [true, false].map((wolf) => [open, own, wolf] as const))))('goes from there, and nothing else does (the bag open: %s, one like it there: %s, a wolf: %s)', (open, own, wolf) => {
		const { pages: [a, b], settles, world } = meet([THEIRS], known, { account: first, has: [] }, { account: second, has: [MINE] });
		const { m, game } = b;
		const id = `raid ${++last} 0`;
		DEAD.on.set(id, own ? [THEIRS, one(COIN)] : [one(COIN)]);
		const other = b.lays(id);
		a.gets(THEIRS);
		a.tells();
		b.gets(THEIRS);
		m.search(game, { e: other, foe: m.Enemy[other] } as never);
		if (wolf) delete m.Enemy[other];
		const bag = game.menu!.with!;
		bag.pack.pile ??= m.tally.calls();
		for (const some of [MINE, THEIRS]) m.lays(() => b.hands(b.pack, bag.pack, some), bag.pack.pile);
		bag.after!();
		if (!open) m.toggle(game);
		settles();
		expect(sum(b.on(b.pack), b.on(bag.pack))).toEqual(sum([MINE, one(COIN), ...(own ? [THEIRS] : [])]));
		expect(sum(m.theirs(bag.pack))).toEqual(sum([one(COIN), ...(own ? [THEIRS] : [])]));
		expect([world.taken[SWORD], a.mine]).toEqual([1, sum([THEIRS])]);
		if (game.menu) m.toggle(game);
		settles();
		books(b);
	});
});

describe.each([false, true].flatMap((known) => [false, true].flatMap((first) => [false, true].map((second) => [known, first, second] as const))))('a take that was on its way as the line went (the zone knows the dead one: %s, accounts: %s, %s)', (known, first, second) => {
	const arrows = (n: number) => one(ARROW, {}, n);
	const at = (n: number) => meet([arrows(n)], known, { account: first, has: [] }, { account: second, has: [] });

	it('is had once where the zone had heard it and the answer was lost', () => {
		const { pages: [a, b], settles, world } = at(3);
		b.gets(arrows(3));
		b.tells();
		b.parts();
		b.comes();
		settles();
		a.looks();
		expect([has(b.mine, arrows(1)), counts(a, a.body), world.taken[ARROW]]).toEqual([3, {}, 3]);
		books(b);
	});
});

describe.each(whom.filter(([, known, , second]) => known && second))('what a save remembers of one of the dead: %s', (_, known, first) => {
	const [bow, arrows] = [one(BOW), (n: number) => one(ARROW, {}, n)];
	const at = () => meet([bow, arrows(3)], known, { account: first, has: [] }, { account: true, has: [] });
	const taken = ({ taken }: World) => [taken[BOW] ?? 0, taken[ARROW] ?? 0];
	const had = (page: Page) => [has(page.mine, bow), has(page.mine, arrows(1))];

	it.each([0, 1])('is no more than what is gone from one who was laid out anew since, so that two do not have the same (%i first)', (quick) => {
		const { pages, settles, world } = at();
		const [a, b] = pages;
		b.gets(bow);
		b.gets(arrows(3));
		settles();
		world.relaid();
		settles();
		b.loads();
		for (const page of pages) page.finds(true);
		settles();
		for (const page of pages) page.gets(bow);
		pages[quick].tells();
		settles();
		a.gets(arrows(1));
		settles();
		b.gets(arrows(2));
		settles();
		expect(taken(world)).toEqual([1, 3]);
		expect(had(a).map((n, i) => n + had(b)[i])).toEqual([2, 6]);
		pages.forEach(books);
	});

	it.each([true, false])('is all that was taken from one who was not laid out anew (heard before the load: %s)', (heard) => {
		const { pages: [a, b], settles, world } = at();
		b.gets(bow);
		b.gets(arrows(1));
		if (heard) settles();
		b.loads();
		b.finds(false);
		for (const item of [...b.lies]) b.picks(item);
		settles();
		expect(had(b)).toEqual([1, 3]);
		expect(taken(world)).toEqual([1, 3]);
		a.looks();
		expect(counts(a, a.body)).toEqual({});
		[a, b].forEach(books);
	});

	it.each([true, false])('is had once where it is taken again before what is owed was told (told at once after: %s)', (soon) => {
		const { pages: [a, b], settles, world } = meet([bow], known, { account: first, has: [] }, { account: true, has: [] });
		b.gets(bow);
		b.loads();
		b.finds(true);
		if (soon) b.tells();
		b.gets(bow);
		settles();
		a.looks();
		expect([world.taken[BOW], had(b)[0], counts(a, a.body)]).toEqual([1, 1, {}]);
		[a, b].forEach(books);
	});
});

describe.each(whom)('a bag that is open as the body goes: %s', (_, known, first, second) => {
	const ways = ['stays', 'another gets it up', 'one of the dead gets it up', 'the player is far off'] as const;

	it.each(ways.flatMap((way) => [true, false].map((held) => [way, held] as const)))('has the player keep what they would put in it (%s, in the hand by then: %s)', (way, held) => {
		const { pages: [a, b], settles } = meet([one(COIN)], known, { account: first, has: [] }, { account: second, has: [MINE] });
		const { m, game } = b;
		m.search(game, { e: b.e, foe: m.Enemy[b.e] } as never);
		const { width, height } = game.stage.canvas;
		const at = m.layout(width, height, b.pack.grid, game.menu!.with!.pack.grid);
		const clicks = ({ x, y }: { x: number; y: number }, col: number) => {
			if (game.menu) Object.assign(game.menu, { x: x + (col + 0.5) * m.CELL, y: y + m.CELL / 2 });
			if (game.menu) m.click(game);
		};
		const lifts = () => clicks(at.grid, 0);
		if (held) {
			lifts();
			expect(b.pack.hand?.item.item_ref).toBe(SWORD);
		}
		if (way === 'another gets it up') a.raises();
		if (way === 'one of the dead gets it up') b.roused();
		if (way === 'the player is far off') b.leaves();
		settles();
		const open = !!game.menu;
		if (!held) lifts();
		clicks(at.other, 4);
		if (way === 'stays') expect(counts(b, b.body)).toEqual(sum([one(COIN), MINE]));
		if (game.menu) m.toggle(game);
		settles();
		b.saves();
		settles();
		if (second) b.loads();
		settles();
		expect(has(b.mine, MINE)).toBe(1);
		expect(b.pack.hand).toBeNull();
		expect(open).toBe(way === 'stays');
		if (!open) expect(counts(b, b.pack)).toEqual(sum([MINE]));
		for (const item of [...b.lies]) b.picks(item);
		settles();
		books(b);
	});

	it('leaves the bow and arrows there was no room for to fall as one of the dead gets the body up', () => {
		const { pages: [, b], settles } = meet([one(COIN)], known, { account: first, has: [] }, { account: second, has: [], bow: true, arrows: 6 });
		b.m.search(b.game, { e: b.e, foe: b.m.Enemy[b.e] } as never);
		b.roused();
		settles();
		expect(sum(b.lies)).toEqual(sum([one(BOW), one(ARROW, {}, 6)]));
	});
});

describe('one player alone', () => {
	it.each(whom.slice(0, 4))('searches, skins and raises as before: %s', (_, known, _first, account) => {
		const { pages: [, b], settles, world } = meet([THEIRS, one(COIN, {}, 5), one(JACKET), one(ARROW, {}, 4), one(BOW)], known, { account: false, has: [], bow: true, arrows: 4 }, { account, has: [MINE, one(COIN, {}, 3)], bow: true, arrows: 4 });
		b.gets(one(COIN, {}, 2));
		b.puts(one(COIN, {}, 3));
		settles();
		expect([world.taken, counts(b, b.body)]).toEqual([{ [COIN]: 2 }, sum([THEIRS, one(COIN, {}, 6), one(JACKET), one(ARROW, {}, 4), one(BOW)])]);
		b.gets(one(COIN, {}, 4));
		settles();
		expect(world.taken).toEqual({ [COIN]: 3 });
		b.puts(MINE);
		b.raises();
		settles();
		b.stands(true);
		for (const item of [...b.lies]) b.picks(item);
		settles();
		expect(counts(b, b.pack)).toEqual(sum([MINE, THEIRS, one(COIN, {}, 8), one(JACKET), one(ARROW, {}, 4), one(BOW)]));
		expect(world.taken).toEqual({ [COIN]: 5, [SWORD]: 1, [JACKET]: 1, [BOW]: 1, [ARROW]: 4 });
		books(b);
	});
});

describe('beside an older page', () => {
	it.each(whom)('which counts all that is on the body, the player keeps their own: %s', (_, known, _first, account) => {
		for (const dead of [true, false]) {
			const { pages: [, b], settles, world } = meet(dead ? [THEIRS] : [], known, { account: false, has: [] }, { account, has: [MINE] });
			b.puts(MINE);
			settles();
			world.taken[SWORD] = 1;
			settles();
			b.lines.push(`fate\t${world.id}\t1\t0\t\t${SWORD}:1`);
			settles();
			expect(counts(b, b.body)).toEqual(sum([MINE]));
			b.gets(MINE);
			settles();
			expect(b.mine).toEqual(sum([MINE]));
			books(b);
		}
	});
});

describe.each(whom)('a line that goes and comes back: %s', (_, known, first, second) => {
	const arrows = (n: number) => one(ARROW, {}, n);
	const at = (on: Some[], has: Some[] = []) => meet(on, known, { account: first, has: [] }, { account: second, has });

	it.each([1, 3])('leaves on the dead one what the zone has there, and what the player put there (%i times)', (times) => {
		const { pages: [a, b], settles, world } = at([arrows(3), THEIRS], [MINE]);
		b.looks();
		b.puts(MINE);
		settles();
		a.gets(arrows(1));
		a.gets(THEIRS);
		settles();
		for (let i = 0; i < times; i++) {
			b.parts();
			b.comes();
			settles();
			expect([counts(b, b.body), world.taken[ARROW]]).toEqual([sum([arrows(2), MINE]), 1]);
		}
		b.gets(arrows(2));
		b.gets(MINE);
		settles();
		expect([a.mine, b.mine, world.taken]).toEqual([sum([arrows(1), THEIRS]), sum([arrows(2), MINE]), { [ARROW]: 3, [SWORD]: 1 }]);
		[a, b].forEach(books);
	});

	it.each(['lies there', 'is gone'])('leaves the player what they put there where they took one like it of the dead one’s, and the body %s', (where) => {
		const { pages: [, b], settles } = at([THEIRS], [MINE]);
		b.puts(MINE);
		settles();
		b.gets(THEIRS);
		settles();
		if (where === 'is gone') b.leaves();
		settles();
		b.parts();
		b.comes();
		settles();
		expect(b.mine).toEqual(sum([MINE, THEIRS]));
		if (where === 'is gone') for (const item of [...b.lies]) b.picks(item);
		else b.gets(MINE);
		settles();
		expect(counts(b, b.pack)).toEqual(sum([MINE, THEIRS]));
		books(b);
	});

	it('has gone from there what another took meanwhile', () => {
		const { pages: [a, b], settles } = at([arrows(3)]);
		b.gets(arrows(1));
		settles();
		b.parts();
		a.gets(arrows(1));
		a.tells();
		b.comes();
		settles();
		expect(counts(b, b.body)).toEqual(sum([arrows(1)]));
		expect([a.mine, b.mine]).toEqual([sum([arrows(1)]), sum([arrows(1)])]);
		[a, b].forEach(books);
	});

	it('tells again of what was taken just before, so that nobody else has the same', () => {
		const { pages: [a, b], settles, world } = at([THEIRS, arrows(3)]);
		b.gets(THEIRS);
		b.gets(arrows(2));
		b.parts();
		b.comes();
		settles();
		expect(world.taken).toEqual({ [SWORD]: 1, [ARROW]: 2 });
		a.looks();
		expect(counts(a, a.body)).toEqual(sum([arrows(1)]));
		expect(b.mine).toEqual(sum([THEIRS, arrows(2)]));
		[a, b].forEach(books);
	});

	it.each(['lies there', 'has got up'])('has each thing be with one of them where another took of it before that was told again, and the body %s', (where) => {
		const { pages: [a, b], settles, world } = at([arrows(3)]);
		b.gets(arrows(3));
		if (where === 'has got up') b.roused();
		b.parts();
		a.gets(arrows(1));
		a.tells();
		b.comes();
		settles();
		// A deed is refused as a whole.
		const had = known && second ? 0 : has(b.mine, arrows(1));
		expect([has(a.mine, arrows(1)), has(b.mine, arrows(1)), world.taken[ARROW]]).toEqual([1, had, 1 + had]);
		[a, b].forEach(books);
	});

	it.each(['as the line goes', 'as it comes back'])('shuts the bag %s, and is told of what is taken from then on', (when) => {
		const { pages: [a, b], settles, world } = at([THEIRS]);
		const opens = () => b.m.search(b.game, { e: b.e, foe: b.m.Enemy[b.e] } as never);
		if (when === 'as the line goes') opens();
		b.parts();
		expect(b.game.menu).toBe(null);
		if (when !== 'as the line goes') opens();
		b.parts();
		expect(!!b.game.menu, 'a try that fails shuts nothing').toBe(when !== 'as the line goes');
		b.comes();
		expect(b.game.menu).toBe(null);
		b.gets(THEIRS);
		settles();
		a.looks();
		expect([world.taken, counts(a, a.body), b.mine]).toEqual([{ [SWORD]: 1 }, {}, sum([THEIRS])]);
		[a, b].forEach(books);
	});

	it('shuts the bag of a body the zone no longer has', () => {
		const { pages: [, b], settles, world } = at([THEIRS], [MINE]);
		b.puts(MINE);
		settles();
		b.parts();
		b.m.search(b.game, { e: b.e, foe: b.m.Enemy[b.e] } as never);
		b.comes(`fate\t${world.id}\t0\t0\t\t`);
		expect([b.game.menu, b.there, sum(b.lies)]).toEqual([null, false, sum([MINE])]);
	});
});

describe('whatever two do at one of the dead', () => {
	const ON: Some[] = [THEIRS, one(ARROW, {}, 5), one(COIN, {}, 6), one(JACKET), one(PHOTO, { print: 3 })];
	const HAS: Some[][] = [
		[MINE, THEIRS, one(ARROW, {}, 3), one(PHOTO, { print: 1 }), one(JACKET, { wear: 2 })],
		[WORN, THEIRS, one(ARROW, {}, 2), one(PHOTO, { print: 2 }), one(COIN, {}, 4)],
	];

	it.each(whom)('is there once, and each has their own: %s', (_, known, first, second) => {
		for (let seed = 1; seed <= 400; seed++) {
			const roll = dice(seed * 7919 + 1);
			const any = <T>(of: readonly T[]): T => of[roll(of.length)];
			const did: string[] = [];
			const m = meet(ON, known, { account: first, has: HAS[0], bow: true, arrows: 5 }, { account: second, has: HAS[1], bow: true, arrows: 5 });
			const others = m.pages.map((page, i) => {
				const id = `raid ${++last} ${i}`;
				DEAD.on.set(id, []);
				const e = page.lays(id);
				return { e, foe: page.m.Enemy[e] };
			});
			// Another may have the number since.
			const other = (page: Page) => {
				const { e, foe } = others[m.pages.indexOf(page)];
				return page.m.Enemy[e] === foe ? e : -1;
			};
			const some = (page: Page, pack: Pack | null): Some | null => {
				const all = pack ? page.on(pack) : [];
				if (!all.length) return null;
				const is = any(all);
				return { ...is, count: 1 + roll(is.count) };
			};
			const ways: Record<string, (page: Page) => void> = {
				put: (page) => {
					const is = page.there ? some(page, page.pack) : null;
					if (is) (did.push(key(is)), page.puts(is));
				},
				get: (page) => {
					if (page.there) page.looks();
					const is = some(page, page.body);
					if (is) (did.push(key(is)), page.gets(is));
				},
				lend: (page) => {
					const is = page.m.Enemy[other(page)] && some(page, page.pack);
					if (is) (did.push(key(is)), page.puts(is, other(page)));
				},
				fetch: (page) => {
					const is = page.m.Enemy[other(page)] && some(page, page.m.Carries[other(page)] ?? null);
					if (is) (did.push(key(is)), page.gets(is, other(page)));
				},
				all: (page) => void (page.there && !roll(3) && page.all()),
				pick: (page) => void (page.lies.length && page.picks(any(page.lies))),
				raise: (page) => void (page.there && !roll(6) && page.raises()),
				stand: (page) => page.stands(!roll(2)),
				leave: (page) => void (!roll(12) && page.leaves()),
				tell: (page) => page.tells(1 + roll(4)),
				hear: (page) => page.hears(),
				save: (page) => page.saves(),
				line: (page) => {
					// All is told and heard before the line goes.
					do (page.tells(), page.hears());
					while (page.out.length);
					page.parts();
					const other = m.pages.find((p) => p !== page)!;
					ways.get(other);
					other.tells();
					page.comes();
				},
			};
			for (let i = 0; i < 8 + (seed % 30); i++) {
				const [n, way] = [roll(2), any([...Object.keys(ways), 'put', 'get', 'get', 'tell', 'hear'])];
				did.push(`${n} ${way}`);
				ways[way](m.pages[n]);
			}
			m.settles();
			for (const page of m.pages) {
				page.stands(true);
				for (const item of [...page.lies]) page.picks(item);
				m.settles();
			}
			const why = `${seed}: ${did.join(' | ')}`;
			const [a, b] = m.pages.map((page) => page.mine);
			const gone = [...ON, one(BOW)].map((is) => ({ ...is, count: m.world.taken[is.ref] ?? 0 }));
			for (const is of gone) expect(is.count, why).toBeLessThanOrEqual([...ON, one(BOW)].find((s) => s.ref === is.ref)!.count);
			expect(over(together(a, b), sum([...HAS.flat(), ...gone])), why).toBe('');
			m.pages.forEach((page, i) => {
				for (const is of HAS[i]) expect(has(page.mine, is), `${why}: ${key(is)}`).toBeGreaterThanOrEqual(is.count);
				books(page);
			});
		}
	});
});
