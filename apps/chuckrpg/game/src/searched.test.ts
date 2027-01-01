import { addComponent, createWorld } from 'bitecs';
import { Vector3 } from 'three';
import { afterEach, describe, expect, it } from 'vitest';
import { belongings } from './belongings';
import { Carries, Enemy, type Game } from './game';
import { off } from './loot';
import { ARROW, BOW, Pack, isItem, own, size, slot, type Ref, type Some } from './pack';
import { looks } from './piles';
import { PRINTS } from './polaroid';
import { SHARED, type Save } from './save';
import { Skills } from './skill';
import { blocks } from './sources';
import { listed, strays } from './strays';
import { enlist, quivered, type Made } from './systems/foes';
import { lays, mend, takes, tally, type Deed, type Source } from './tally';
import { across } from './trade';
import { Warren } from './warren';
import { life } from './wear';
import { Held } from './zone.fixture';

type Look = Omit<Some, 'ref' | 'count'>;
type Drop = NonNullable<Save['drops']>[number];
const EDGE = 'sigil-of-the-edge' as Ref;
const wide = () => new Pack({ grids: { pack: { width: 40, height: 40, placed: [] } }, worn: { by_slot: {} } });
const adds = (to: Pack, { ref, count, print, wear, sigil }: Some) => void to.add(ref, count, print, wear, sigil);
const key = ({ ref, count: _, ...look }: Some) => `${ref} ${JSON.stringify(look)}`;
const sum = (all: Iterable<Some>): Record<string, number> => {
	const by: Record<string, number> = {};
	for (const some of all) by[key(some)] = (by[key(some)] ?? 0) + some.count;
	return by;
};
const borne = (pack: Pack): Some[] => pack.grid.placed.map(({ item }) => ({ ref: item.item_ref as Ref, count: item.count, ...own(item) }));

const known = (() => {
	for (const [bx, bz, { foes }] of blocks(new Warren(SHARED))) if (foes.length) return `${bx},${bz},0`;
	throw new Error('nobody is there');
})();
/** All that the dead have on them, and what none of them has. */
const HAD = [...new Set(['bandit', 'skeleton'].flatMap((kind) => Array.from({ length: 4000 }, (_, i) => belongings(kind as 'bandit', `${i}`, { arrows: 3, bow: true }).grid.placed.map(({ item }) => item.item_ref as Ref)).flat()))].sort();
const NEVER = (['torch', 'staff-of-embers', 'wolf-pelt', 'vanguard-breastplate', 'iron-sword', 'old-portrait'] as Ref[]).filter((ref) => isItem(ref) && !HAD.includes(ref));

/** What the player's own may be like, and theirs of the same kind. */
function kinds(ref: Ref): [mine: Look, theirs: Look][] {
	const mine: Look[] = [{}, ...(life(ref) ? [{ wear: 4 }] : []), ...(slot(ref) ? [{ sigil: EDGE }, { wear: 4, sigil: EDGE }] : []), ...(ref === 'old-polaroid' ? PRINTS.slice(0, 3).map((_, print) => ({ print })) : [])];
	const theirs: Look[] = [{}, ...(life(ref) ? [{ wear: 9 }] : []), ...(ref === 'old-polaroid' ? [{ print: 1 }] : [])];
	return mine.flatMap((a) => theirs.map((b): [Look, Look] => [a, b]));
}

/** One of the dead whom the zone knows, who is searched by a player with a thing of their own. */
function search(mine: Some, theirs: Some | null) {
	let pack = wide();
	adds(pack, mine);
	const zone = new Held({ [mine.ref]: mine.count });
	const from: Source = { kind: 'foe', id: known, most: theirs ? { [theirs.ref]: theirs.count } : {} };
	let drops: Drop[] = [];
	const game = { ecs: createWorld(), warren: { seed: SHARED } } as unknown as Game;
	const body = wide();
	const e = enlist(game, { who: { id: known }, foe: { kind: 'bandit', at: new Vector3(), figure: { rotation: { y: 0 } }, spoils: { get bow() { return body.count(BOW) ? {} : null; }, get arrows() { return body.count(ARROW); } }, fallen: {} }, body: {} } as unknown as Made, 'foe');
	addComponent(game.ecs, e, Carries);
	Carries[e] = body;
	if (theirs) adds(body, theirs);
	const opens = (owes: Deed[] = [], drawn = {}) => {
		tally.tells = null;
		tally.strays = () => strays({ aside: { drops } as never, lies: {} as never, pack }, body.grid.placed.length ? [body] : []);
		tally.relays = (all) => all.forEach(({ pile, some }) => drops.push({ ...some, pile, at: { x: 0, z: 0 } } as Drop));
		tally.opens({ pack, skills: new Skills() }, owes, drawn);
	};
	opens();
	// What the bags begin with is there throughout.
	const first = sum(looks(pack).values());
	first[key(mine)] -= mine.count;
	body.pile = tally.calls();
	const { pile } = body;
	const at = { x: 0, z: 0 };
	const does = (act: () => void) => takes(from, act, '', pile);
	const taken: Record<string, number> = {};
	const hears = () => {
		for (const deed of tally.owes()) {
			if (deed.seq > (zone.acks.get(deed.page) ?? 0) && deed.kind === 'moved') for (const [ref, n] of deed.changes) taken[ref] = (taken[ref] ?? 0) + n;
			expect(zone.weighs(deed), JSON.stringify(deed)).toBeNull();
		}
		for (const ref in taken) expect(taken[ref], 'as much as they had').toBeLessThanOrEqual(from.most[ref] ?? 0);
	};
	const saves = () => {
		tally.tidies();
		const lies = [BOW, ARROW].includes(mine.ref) ? quivered(game, e) : off({ kind: 'foe', id: known }, pile, borne(body));
		return JSON.stringify({ kept: pack.kept, drawn: tally.drawn, drops: [...drops, ...lies.flatMap(({ count, ...one }) => Array.from({ length: count }, () => ({ ...one, at })))] });
	};
	/** Another page, by a save. The body is gone, and what was on it lies there. */
	const loads = () => {
		const save = saves();
		const owes = tally.owes();
		const was = JSON.parse(save) as { kept: Pack['kept']; drawn: object; drops: Drop[] };
		body.grid.placed.length = 0;
		drops = was.drops;
		const { kept, over } = mend(was.kept, {}, zone.sheet, owes, [], {}, () => listed(drops));
		pack = new Pack(kept);
		pack.thrown.push(...over);
		opens(owes, was.drawn);
	};
	const alike = (some: Some) => (of: Some) => key({ ...of, count: 0 }) === key({ ...some, count: 0 });
	const of = (drop: Drop): Some => ({ ref: drop.ref, count: drop.count ?? 1, ...own(drop as Some) });
	/** Takes up to so many of what is like it off the body, or from where it lies. */
	const has = (some: Some) => {
		let left = some.count;
		const laid = body.grid.placed.find(({ item }) => alike(some)({ ref: item.item_ref as Ref, count: 0, ...own(item) }));
		if (laid) {
			const n = Math.min(left, laid.item.count);
			return does(() => {
				adds(pack, { ...some, count: n });
				if (!(laid.item.count -= n)) body.scrap(laid);
			});
		}
		for (const drop of drops.filter((d) => alike(some)(of(d)))) {
			if (!left--) return;
			takes(drop.from ? from : null, () => adds(pack, of(drop)), '', drop.pile);
			drops.splice(drops.indexOf(drop), 1);
		}
	};
	return {
		zone,
		puts: (count = mine.count) => does(() => {
			const [laid] = pack.grid.placed;
			adds(body, { ...mine, count });
			if (!(laid.item.count -= count)) pack.scrap(laid);
		}),
		swaps: () => {
			const laid = pack.grid.placed.splice(0, 1)[0];
			pack.hand = { item: laid.item, turned: false };
			const [w, h] = size(mine.ref);
			does(() => across(pack, body, w >> 1, h >> 1));
			pack.shut();
		},
		has,
		all: () => {
			for (const some of [...borne(body), ...drops.map(of)]) has(some);
		},
		hears,
		loads,
		had: () => Object.fromEntries(Object.entries(sum(looks(pack).values())).map(([of, n]) => [of, n - (first[of] ?? 0)] as const).filter(([, n]) => n)),
		lies: () => sum([...borne(body), ...drops.map(of)]),
	};
}

afterEach(() => {
	tally.tells = null;
	tally.strays = () => [];
	tally.relays = () => {};
	Carries.length = Enemy.length = 0;
});

describe('what is put on one of the dead', () => {
	const orders = ['the player’s first', 'theirs first', 'both at once'] as const;
	const loads = ['never', 'after it is put there', 'after the first is taken'] as const;
	const all = orders.flatMap((order) => loads.map((when) => [order, when] as const));

	it('may be any of what they have themselves', () => {
		expect(HAD).toEqual(expect.arrayContaining([ARROW, BOW, 'coin', 'old-polaroid']));
		expect(HAD.length).toBeGreaterThan(20);
		expect(NEVER.length).toBeGreaterThan(2);
	});

	it.each(all)('is had back as it was, and so is theirs: %s, with a load %s', (order, when) => {
		for (const ref of [...HAD, ...NEVER])
			for (const [a, b] of kinds(ref)) {
				const [mine, theirs]: Some[] = [{ ref, count: 1, ...a }, { ref, count: 1, ...b }];
				const has = NEVER.includes(ref) ? null : theirs;
				const why = `${key(mine)} on ${has && key(has)}`;
				const it = search(mine, has);
				it.puts();
				if (when === 'after it is put there') (it.hears(), it.loads());
				if (order === 'both at once') it.all();
				else it.has(order === 'theirs first' && has ? theirs : mine);
				if (when === 'after the first is taken') (it.hears(), it.loads());
				it.all();
				it.hears();
				expect(it.had(), why).toEqual(sum([mine, ...(has ? [has] : [])]));
				expect(it.lies(), why).toEqual({});
				expect(it.zone.have, why).toEqual({ [ref]: has ? 2 : 1 });
				expect([...it.zone.piles], why).toEqual([]);
			}
	});

	it.each(loads)('is as many as it was where only some of a pile is put there and taken, with a load %s', (when) => {
		for (const ref of [ARROW, 'coin'] as Ref[])
			for (const [puts, takes] of [[4, 2], [6, 6], [3, 5], [6, 9]]) {
				const it = search({ ref, count: 6 }, { ref, count: 5 });
				it.puts(puts);
				if (when === 'after it is put there') (it.hears(), it.loads());
				it.has({ ref, count: takes });
				if (when === 'after the first is taken') (it.hears(), it.loads());
				it.all();
				it.hears();
				expect([it.had(), it.lies(), it.zone.have], `${ref} ${puts} ${takes}`).toEqual([sum([{ ref, count: 11 }]), {}, { [ref]: 11 }]);
			}
	});

	it('is told once where something else is done meanwhile', () => {
		const pack = wide();
		pack.add(BOW, 1, undefined, 4);
		tally.strays = () => [];
		tally.opens({ pack, skills: new Skills() });
		tally.tells = () => {};
		const pile = tally.calls();
		takes({ kind: 'foe', id: known, most: {} }, () => {
			lays(() => pack.scrap(pack.grid.placed[0]));
			adds(pack, { ref: BOW, count: 1, wear: 9 });
		}, '', pile);
		expect(tally.owes().map(({ kind, changes, lain, again }) => [kind, changes, lain, again])).toEqual([['laid', [[BOW, -1]], undefined, undefined], ['found', [[BOW, 1]], undefined, undefined]]);
	});

	it.each([true, false])('is the one that was put there last where it is put in the place of another of its kind (heard: %s)', (heard) => {
		for (const [a, b] of kinds(BOW)) {
			const [mine, theirs]: Some[] = [{ ref: BOW, count: 1, ...a }, { ref: BOW, count: 1, ...b }];
			const it = search(mine, theirs);
			it.swaps();
			expect([it.had(), it.lies()]).toEqual([sum([theirs]), sum([mine])]);
			if (heard) it.hears();
			it.loads();
			expect([it.had(), it.lies()], `${key(mine)} for ${key(theirs)}`).toEqual([sum([theirs]), sum([mine])]);
			it.all();
			it.hears();
			expect([it.had(), it.zone.have]).toEqual([sum([mine, theirs]), { [BOW]: 2 }]);
		}
	});
});

describe('what is laid and taken in turn, and one laying of it refused', () => {
	const SWORD = 'bronze-sword' as Ref;
	const [A, B, C]: Some[] = [{ ref: SWORD, count: 1, sigil: EDGE }, { ref: SWORD, count: 1, wear: 4 }, { ref: SWORD, count: 1, wear: 9 }];
	const ways = [A, B, C, null].flatMap((dead) => [[A, B], [B, A]].flatMap((two) => two.flatMap((again) => [0, 1, 2].flatMap((no) => [1, 2, 9].flatMap((at) => [true, false].map((back) => ({ dead, two, again, no, at, back })))))));

	it('leaves each there once or with the player once', () => {
		for (const { dead, two, again, no, at, back } of ways) {
			const why = `${dead ? `on one of the dead with ${key(dead)}` : 'about'}: ${two.map(key)}, ${key(again)} taken${back ? ' and laid' : ''}, laying ${no} refused, ${at} heard at a time`;
			const pack = wide();
			for (const some of two) adds(pack, some);
			const zone = new Held({ [SWORD]: 2 });
			const from: Source = { kind: 'foe', id: known, most: { [SWORD]: 1 } };
			const body = wide();
			const drops: Drop[] = [];
			if (dead) adds(body, dead);
			tally.tells = null;
			tally.strays = () => strays({ aside: { drops } as never, lies: {} as never, pack }, [body]);
			tally.relays = (all) => all.forEach(({ pile, some }) => drops.push({ ...some, pile, at: { x: 0, z: 0 } } as Drop));
			tally.opens({ pack, skills: new Skills() });
			const wire: Deed[] = [];
			tally.tells = (deed) => void wire.push(deed);
			zone.acks.set(tally.told![0], tally.told![1]);
			for (const own of zone.meets()) tally.hears(own);
			const pile = (body.pile = tally.calls());
			const does = (act: () => void) => takes(dead ? from : null, act, '', pile);
			const finds = (of: Pack, some: Some) => of.grid.placed.find(({ item }) => key({ ref: item.item_ref as Ref, count: 1, ...own(item) }) === key(some))!;
			const lies = (some: Some) => (dead ? adds(body, some) : void drops.push({ ...some, pile, at: { x: 0, z: 0 } } as Drop));
			const puts = (some: Some) => (dead ? does : (act: () => void) => lays(act, pile))(() => (pack.scrap(finds(pack, some)), lies(some)));
			for (const some of two) puts(some);
			does(() => {
				if (dead) body.scrap(finds(body, again));
				else drops.splice(drops.findIndex((d) => (d.sigil ?? '') === (again.sigil ?? '')), 1);
				adds(pack, again);
			});
			if (back) puts(again);
			tally.hurries();
			let nth = 0;
			const weighs = zone.weighs.bind(zone);
			zone.weighs = (deed) => (deed.kind === 'laid' && nth++ === no ? (zone.acks.set(deed.page, deed.seq), 'no') : weighs(deed));
			while (wire.length) for (const own of zone.answers(wire.splice(0, at))) tally.hears(own);
			tally.hurries();
			while (wire.length) for (const own of zone.answers(wire.splice(0, at))) tally.hears(own);
			const has = [...looks(pack).values()].filter(({ ref }) => ref === SWORD);
			const about = drops.map((d): Some => ({ ref: d.ref, count: d.count ?? 1, ...own(d as Some) }));
			const there = [...borne(body), ...about];
			expect(sum([...has, ...there]), why).toEqual(sum([A, B, ...(dead ? [dead] : [])]));
			expect(sum([...about, ...tally.parted(pile, borne(body)).filter((one) => one.pile).map(({ pile: _, ...one }) => one)]), why).toEqual(sum([...zone.piles.values()].flat()));
			expect(zone.have[SWORD] ?? 0, why).toBe(has.reduce((n, some) => n + some.count, 0));
			tally.tells = null;
		}
	});
});
