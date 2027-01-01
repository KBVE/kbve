import { readFileSync } from 'node:fs';
import { describe, expect, it, vi } from 'vitest';
import type { Game } from '../game';
import { Life } from '../health';
import { CELL, act, click, drop, halve, lay, layout, lit, over, shows, toggle } from '../menu';
import { ARROW, Pack, STARTS, SWORD, own, type Ref, type Some } from '../pack';
import { looks } from '../piles';
import { keep } from '../save';
import { Skills } from '../skill';
import { PAGE, Tally, totals, type Deed, type Sheet } from '../tally';
import { Barter, DOES, STANDS, lays, read, told } from './barter';
import { pile } from './teller';

vi.mock('../talk', () => ({ chat: { typing: null } }));

const DT = 1 / 60;
const has = (pack: Pack): Record<string, number> => Object.fromEntries([...totals(pack)].filter(([, n]) => n).sort());
/** Every pile the player has loose or on the table, as the wire has it. */
const piles = (pack: Pack): string[] => [pack, ...(pack.offered ? [pack.offered] : [])].flatMap((p) => p.grid.placed.map(({ item }) => pile({ ref: item.item_ref as Ref, count: item.count, ...own(item) }))).sort();
const sword: Some = { ref: STARTS, count: 1, wear: 9, sigil: 'sigil-of-the-edge' };

/** A player with an open line, and the zone as far as this side of a trade goes. */
function make() {
	const pack = new Pack();
	pack.add('coin', 40);
	pack.add('potion', 2);
	pack.holds([{ item_ref: STARTS, count: 1, wear: 9, tier: 0, sigil: 'sigil-of-the-edge' } as never]);
	const life = new Life();
	const game = { pack, life, menu: null, map: null, book: null, awake: true, realm: { in: false }, keys: new Set(['KeyW']), aims: {}, hands: {}, blocking: true, photo: null, stage: { canvas: { width: 640, height: 480 } } } as unknown as Game;
	const tally = new Tally();
	tally.opens({ pack, skills: new Skills() });
	const deeds: Deed[] = [];
	tally.tells = (deed) => deeds.push(deed);
	const sent: [does: number, player: number, items: string, table: number][] = [];
	let line = '';
	const zone = { trade: (...all: [number, number, string, number]) => (sent.push(all), new Uint8Array(1)), table: () => line };
	const barter = new Barter(game, zone, () => {}, tally, (id) => ({ 7: 'Bo', 8: 'Cy' })[id], () => true);
	const at = () => layout(640, 480, pack.grid, game.menu!.with!.pack.grid, undefined, game.menu!.with!.table!.mine.grid);
	const to = (g: { x: number; y: number }, x: number, y: number) => Object.assign(game.menu!, { x: g.x + (x + 0.5) * CELL, y: g.y + (y + 0.5) * CELL });
	const on = (g: 'grid' | 'worn' | 'other', of: Pack, ref: Ref) => {
		const laid = of.grid.placed.find((p) => p.item.item_ref === ref)!;
		to(at()[g], laid.x, laid.y);
	};
	const o = {
		barter, deeds, game, pack, sent, tally, at, to,
		table: () => game.menu!.with!.table!,
		mine: (ref: Ref) => on('grid', pack, ref),
		offered: (ref: Ref) => on('worn', pack.offered!, ref),
		theirs: (ref: Ref) => on('other', game.menu!.with!.pack, ref),
		/** The zone tells how the table is. */
		hears(stands: keyof typeof STANDS, more: { player?: number; table?: number; agreed?: boolean; they?: boolean; mine?: string; theirs?: string } = {}) {
			const { player = 7, table = 0, agreed = false, they = false, mine = '', theirs = '' } = more;
			line = [STANDS[stands], player, table, Number(agreed), Number(they), mine, theirs].join('\t');
			barter.hears();
		},
		frame(dt = DT) {
			if (game.menu?.with?.table) game.menu.with.table.seen();
			tally.tick(dt);
			barter.run(dt);
			barter.tells();
		},
		/** What was sent since. */
		said: () => sent.splice(0),
		/** The zone tells of all the player has. */
		sheet(have: Record<string, number>, deals?: Sheet['deals']) {
			const wrong = tally.hears({ page: PAGE, ack: 0, refused: [], kept: 0, kept_ms: 1, sheet: { have, skills: {}, ...(deals && { deals }) } });
			barter.settles();
			return wrong;
		},
		opens() {
			barter.ask(7, 'Bo');
			o.hears('asked');
			o.hears('open', { table: 1 });
			o.frame();
			o.said();
			pack.news.length = 0;
		},
		/** What the player offers and what is offered for it, a table on which both could agree. */
		offers(refs: Ref[], theirs = '', table = 2) {
			for (const ref of refs) {
				o.mine(ref);
				act(game);
			}
			o.frame();
			const mine = o.said().at(-1)?.[2] ?? '';
			o.hears('open', { table, mine, theirs });
			o.frame(4);
			return mine;
		},
	};
	return o;
}

describe('asking to trade', () => {
	it('is by the numbers of the wire', () => {
		const proto = readFileSync(new URL('../../../../../schemas/proto/kbve/chuckrpg/v1/zone.proto', import.meta.url), 'utf8');
		const of = (name: string) => Object.fromEntries([...new RegExp(`enum ${name} \\{([^}]*)\\}`).exec(proto)![1].matchAll(/^\s*([A-Z_]+) = (\d+);/gm)].map(([, k, n]) => [k.replace(/^ZONE_TRADE_DOES_|^ZONE_TABLE_STANDS_/, '').toLowerCase(), Number(n)]));
		expect(of('ZoneTradeDoes')).toEqual({ unspecified: 0, ...DOES });
		expect(of('ZoneTableStands')).toEqual({ unspecified: 0, ...STANDS });
	});

	it('opens for the one who asked once the other says yes, and is told of once', () => {
		const { barter, game, hears, said } = make();
		barter.ask(7, 'Bo');
		barter.ask(8, 'Cy');
		expect(said()).toEqual([[DOES.ask, 7, '', 0]]);
		hears('asked');
		expect([barter.asks, barter.asked?.name, game.menu]).toEqual([null, 'Bo', null]);
		hears('open', { table: 1 });
		expect([game.menu!.with!.name, barter.asked, game.keys.size, game.blocking]).toEqual(['Bo', null, 0, false]);
	});

	it('is shown to the one who is asked for twenty seconds, and stops nothing', () => {
		const { barter, frame, game, hears, said } = make();
		hears('asked');
		expect([barter.asks?.name, game.menu]).toEqual(['Bo', null]);
		frame(19);
		expect(barter.accepts()).toBe(true);
		frame(2);
		expect([barter.asks, barter.accepts(), said()]).toEqual([null, false, [[DOES.accept, 7, '', 0]]]);
	});

	it('of one who asks already is a yes', () => {
		const { barter, hears, said } = make();
		hears('asked');
		barter.ask(7, 'Bo');
		expect(said()).toEqual([[DOES.accept, 7, '', 0]]);
	});

	it('that comes to nothing is told to who asked, and not to who was asked', () => {
		const { barter, hears, pack } = make();
		barter.ask(7, 'Bo');
		pack.news.length = 0;
		hears('ended');
		expect([pack.news, barter.asked]).toEqual([['Bo is not trading now'], null]);
		pack.news.length = 0;
		hears('asked');
		hears('ended');
		expect([pack.news, barter.asks]).toEqual([[], null]);
	});

	it('is answered with leaving where the player is dead or away by then', () => {
		for (const no of [(g: Game) => (g.awake = false), (g: Game) => (g.life.dead = 0 as never)]) {
			const { barter, game, hears, pack, said } = make();
			const had = has(pack);
			barter.ask(7, 'Bo');
			no(game);
			hears('open', { table: 1 });
			hears('open', { table: 2 });
			expect([game.menu, said().map(([does]) => does), has(pack)]).toEqual([null, [DOES.ask, DOES.leave], had]);
		}
	});
});

describe('the table', () => {
	it('lies within the narrowest picture, with both offers beside each other', () => {
		const { at, opens } = make();
		opens();
		const { agree, grid, h, other, w, worn, x, y } = at();
		expect([x > 0, y > 0, x + w < 640, y + h < 480, other.y === worn.y, grid.y > worn.y + 5 * CELL]).toEqual([true, true, true, true, true, true]);
		expect([agree!.y > other.y + 5 * CELL, agree!.y + agree!.h < y + h]).toEqual([true, true]);
	});

	it('takes what is dragged or clicked across and gives it back, and tells all of it each time', () => {
		const o = make();
		const had = has(o.pack);
		o.opens();
		o.mine(STARTS);
		const from = { x: o.game.menu!.x, y: o.game.menu!.y };
		click(o.game);
		o.to(o.at().worn, 4, 2);
		expect(over(o.game)).toEqual({ offer: [4.5, 2.5] });
		drop(o.game, from);
		o.frame();
		expect(o.said()).toEqual([[DOES.offer, 7, pile(sword), 0]]);
		o.mine('potion');
		act(o.game);
		o.frame();
		expect(o.said()).toEqual([[DOES.offer, 7, `${pile(sword)};potion:2:0::`, 0]]);
		expect([has(o.pack), o.pack.count('potion')]).toEqual([had, 0]);
		o.offered(STARTS);
		expect(lit(o.game)).toMatch(/^offer /);
		click(o.game);
		o.to(o.at().worn, 8, 3);
		click(o.game);
		o.frame();
		expect(o.said(), 'only lies elsewhere').toEqual([]);
		o.offered(STARTS);
		act(o.game);
		o.frame();
		expect(o.said()).toEqual([[DOES.offer, 7, 'potion:2:0::', 0]]);
		toggle(o.game);
		expect([has(o.pack), o.pack.offered, o.deeds, piles(o.pack)]).toEqual([had, null, [], piles(make().pack)]);
	});

	it('is told of once for all that is laid out of the hand while the button is held, and nobody agrees until then', () => {
		const o = make();
		const had = has(o.pack);
		o.opens();
		o.mine('coin');
		click(o.game);
		o.to(o.at().worn, 0, 0);
		o.game.menu!.lays = true;
		for (let i = 0; i < 10; i++) {
			expect(lay(o.game)).toBe(true);
			o.frame();
		}
		expect([o.said(), o.table().can]).toEqual([[], false]);
		o.game.menu!.lays = false;
		o.frame();
		expect(o.said()).toEqual([[DOES.offer, 7, 'coin:10:0::', 0]]);
		o.frame();
		o.table().agrees();
		expect(o.said()).toEqual([]);
		o.hears('open', { table: 2, mine: 'coin:10:0::' });
		o.frame();
		o.table().agrees();
		expect([o.said(), has(o.pack), o.pack.hand?.item.count, o.deeds]).toEqual([[[DOES.agree, 7, '', 2]], had, 30, []]);
		o.hears('done', { mine: 'coin:10:0::' });
		o.sheet({ ...had, coin: 30 });
		expect([has(o.pack).coin, o.deeds]).toEqual([30, []]);
	});

	it('lets nobody touch what the other offers', () => {
		const o = make();
		o.opens();
		o.hears('open', { table: 2, theirs: 'coin:5:0::' });
		const had = has(o.pack);
		o.theirs('coin');
		expect(shows(o.game)).toBe('look');
		click(o.game);
		halve(o.game);
		act(o.game);
		expect([o.pack.hand, has(o.pack)]).toEqual([null, had]);
		o.mine('potion');
		click(o.game);
		o.theirs('coin');
		expect(shows(o.game)).toBe('no');
		click(o.game);
		expect(lay(o.game)).toBe(false);
		expect([o.pack.hand?.item.item_ref, has(o.pack)]).toEqual(['potion', had]);
	});

	it('has what was done before told before an offer', () => {
		const o = make();
		o.opens();
		o.tally.deed('found', '', () => o.pack.add('apple'));
		const order: string[] = [];
		o.tally.tells = () => order.push('deed');
		o.mine('apple');
		act(o.game);
		o.barter.run(DT);
		o.barter.tells();
		expect([o.deeds.length + order.length, o.said().length]).toEqual([1, 1]);
	});

	it('is kept in a save with all the player has, once', () => {
		const o = make();
		const had = piles(o.pack);
		o.opens();
		o.offers([STARTS, 'coin']);
		o.mine('potion');
		click(o.game);
		const none = new Proxy({}, { get: () => () => ({}) });
		const game = Object.assign(o.game, { feet: {}, me: {}, lairs: [], warren: { start: {}, keep: () => ({}) }, outside: true, seed: 1, energy: {}, mana: {}, quick: [], tipped: { arrows: 0 }, skills: { xp: {} }, found: [], walked: {}, trod: {}, pins: {}, lies: { dungeon: { dropped: [] }, valley: { dropped: [] } }, keeps: [], none });
		const { kept, over: left } = keep(game);
		expect([piles(new Pack(kept)), left]).toEqual([had, undefined]);
		expect(o.pack.offered!.grid.placed).toHaveLength(2);
	});

	it('marks what the other has changed, and nobody agrees to it for a moment', () => {
		const o = make();
		o.opens();
		const mine = o.offers(['potion'], `${pile(sword)};coin:5:0::`);
		o.table().agrees();
		expect(o.said()).toEqual([[DOES.agree, 7, '', 2]]);
		o.hears('open', { table: 2, mine, theirs: `${pile(sword)};coin:5:0::`, agreed: true });
		expect([o.table().agreed, o.table().fresh.size]).toEqual([true, 0]);
		o.hears('open', { table: 3, mine, theirs: `coin:5:0::;${pile({ ...sword, wear: 50 })}` });
		o.frame();
		expect([o.table().agreed, o.table().can, [...o.table().fresh].map((l) => l.item.wear), o.table().notice?.text]).toEqual([false, false, [50], 'Bo has changed the offer']);
		o.table().agrees();
		expect(o.said()).toEqual([]);
		o.frame(1.1);
		o.table().agrees();
		expect(o.said()).toEqual([[DOES.agree, 7, '', 3]]);
		o.frame(3);
		expect([o.table().fresh.size, o.table().notice]).toEqual([0, null]);
	});

	it('is agreed to as it was drawn, not as it has become since', () => {
		const o = make();
		o.opens();
		const mine = o.offers(['potion'], 'coin:5:0::');
		// The player's own offer is as it was, so only the number is another.
		o.hears('open', { table: 3, mine, theirs: 'coin:5:0::' });
		o.barter.run(DT);
		o.table().agrees();
		expect(o.said()).toEqual([[DOES.agree, 7, '', 2]]);
	});

	it('has a button to agree by, which is a click on it alone', () => {
		const o = make();
		o.opens();
		o.offers(['potion'], 'coin:5:0::');
		Object.assign(o.game.menu!, { x: o.at().agree!.x + 3, y: o.at().agree!.y + 3 });
		expect([over(o.game), lit(o.game), shows(o.game)]).toEqual(['agree', 'agree', 'click']);
		expect(click(o.game)).toBeUndefined();
		expect(o.said()).toEqual([[DOES.agree, 7, '', 2]]);
	});

	it('cannot be agreed to while the zone has another offer of the player', () => {
		const o = make();
		o.opens();
		o.offers(['potion'], 'coin:5:0::');
		o.mine(STARTS);
		act(o.game);
		o.frame();
		o.table().agrees();
		expect(o.said().map(([does]) => does)).toEqual([DOES.offer]);
	});

	it('gives back what the zone will not have on it', () => {
		const o = make();
		const had = has(o.pack);
		o.opens();
		o.offers(['potion', STARTS]);
		o.hears('open', { table: 3, mine: 'potion:2:0::' });
		for (let i = 0; i < 4; i++) o.frame(1);
		expect([o.pack.offered!.count('potion'), o.pack.offered!.count(STARTS), o.pack.count(STARTS), has(o.pack)]).toEqual([2, 0, 1, had]);
	});
});

describe('a trade', () => {
	it('that is done has just what was given go and what came be there, once, as it is', () => {
		const o = make();
		// One just like it but for its wear stays.
		o.pack.add(STARTS, 1, undefined, 40);
		o.tally.opens({ pack: o.pack, skills: new Skills() });
		o.tally.tells = (d) => o.deeds.push(d);
		const had = has(o.pack);
		o.opens();
		const bow = 'recurve-bow:1:12::sigil-of-the-edge';
		o.mine(STARTS);
		const mine = pile(sword);
		if (o.pack.at(...(over(o.game) as { cell: [number, number] }).cell)!.item.wear !== 9) throw new Error('another sword lies first');
		o.offers([STARTS], `${bow};old-polaroid:1:0:3:`);
		o.table().agrees();
		o.hears('done', { table: 2, mine, theirs: `${bow};old-polaroid:1:0:3:` });
		expect([o.game.menu, has(o.pack)]).toEqual([null, had]);
		o.pack.news.length = 0;
		const now = { ...had, [STARTS]: had[STARTS] - 1, 'recurve-bow': 1, 'old-polaroid': 1 };
		expect(o.sheet(now)).toBe(true);
		expect([has(o.pack), o.pack.offered, o.pack.news]).toEqual([Object.fromEntries(Object.entries(now).sort()), null, ['The trade is done']]);
		expect(piles(o.pack)).toEqual([bow, 'coin:40:0::', `${STARTS}:1:40::`, 'old-polaroid:1:0:3:', 'potion:2:0::'].sort());
		expect(o.sheet(now)).toBe(false);
		o.tally.hurries();
		expect([has(o.pack)['recurve-bow'], o.deeds]).toEqual([1, []]);
	});

	it('of one thing for another of its kind is no less a trade', () => {
		const o = make();
		const had = has(o.pack);
		o.opens();
		o.offers([STARTS], `${STARTS}:1:3::`);
		o.hears('done', { mine: pile(sword), theirs: `${STARTS}:1:3::` });
		o.sheet(had);
		expect(piles(o.pack)).toEqual(['coin:40:0::', `${STARTS}:1:3::`, 'potion:2:0::']);
	});

	it('that was struck as the player took it all back is as the zone has it', () => {
		const o = make();
		const had = has(o.pack);
		o.opens();
		const mine = o.offers(['coin', STARTS], `${ARROW}:5:0::`);
		o.table().agrees();
		toggle(o.game);
		expect(has(o.pack)).toEqual(had);
		o.hears('done', { mine, theirs: `${ARROW}:5:0::` });
		const { coin, ...rest } = had;
		const now = { ...rest, [STARTS]: had[STARTS] - 1, [ARROW]: 5 };
		o.sheet(now);
		expect([has(o.pack), coin, o.pack.worn.by_slot[SWORD].item_ref, o.deeds]).toEqual([Object.fromEntries(Object.entries(now).sort()), 40, STARTS, []]);
	});

	it('that ends leaves all as it was, and says so', () => {
		const o = make();
		const had = piles(o.pack);
		o.opens();
		o.offers(['coin', STARTS], 'apple:1:0::');
		o.hears('ended');
		expect([o.game.menu, piles(o.pack), o.pack.offered, o.said(), o.pack.news]).toEqual([null, had, null, [], ['The trade with Bo is off: nothing changed hands']]);
	});

	it('is left by whatever shuts the window, with all put back and what the hand holds', () => {
		const ways: Record<string, (o: ReturnType<typeof make>) => void> = {
			'the key': (o) => toggle(o.game),
			'its cross': (o) => (Object.assign(o.game.menu!, { x: o.at().shut.x + 1, y: o.at().shut.y + 1 }), click(o.game)),
			escape: (o) => (o.game.awake = false),
			death: (o) => (o.game.life.dead = 0 as never),
			'being hurt': (o) => (o.game.life.now -= 1),
			'a window that is gone': (o) => (o.game.menu = null),
		};
		for (const [way, does] of Object.entries(ways)) {
			const o = make();
			const had = piles(o.pack);
			o.opens();
			o.offers(['coin', STARTS]);
			o.mine('potion');
			click(o.game);
			does(o);
			o.frame();
			o.frame();
			if (way === 'a window that is gone') o.pack.shut();
			expect([o.game.menu, o.said(), o.pack.offered, piles(o.pack), o.pack.thrown], way).toEqual([null, [[DOES.leave, 7, '', 0]], null, had, []]);
			o.hears('open', { table: 9 });
			expect(o.game.menu, way).toBeNull();
			o.hears('ended');
			expect([o.pack.news, o.deeds], way).toEqual([['The trade with Bo is off: nothing changed hands'], []]);
		}
	});

	it('and left once it was agreed to stays aside until it is known how that ended', () => {
		const agreed = () => {
			const o = make();
			o.opens();
			o.offers([STARTS], 'apple:1:0::');
			o.table().agrees();
			o.frame();
			o.said();
			return o;
		};
		const loose = ({ pack }: ReturnType<typeof make>) => pack.grid.placed.filter(({ item }) => item.item_ref === STARTS).length;
		const aside = 'What you agreed to give Bo stays aside until it is settled';
		const left = (o: ReturnType<typeof make>) => {
			const [had, all] = [loose(o), has(o.pack)];
			toggle(o.game);
			o.frame();
			o.sheet(all);
			expect([o.said(), loose(o), o.pack.offered?.grid.placed.length, has(o.pack), o.pack.news]).toEqual([[[DOES.leave, 7, '', 0]], had, 1, all, []]);
			return had;
		};
		const off = agreed();
		const had = left(off);
		off.hears('ended');
		off.frame(9);
		expect([loose(off), off.pack.offered, off.pack.news]).toEqual([had + 1, null, ['The trade with Bo is off: nothing changed hands']]);

		const struck = agreed();
		left(struck);
		struck.frame(1);
		struck.frame(1);
		expect(struck.pack.news).toEqual([aside]);
		struck.hears('done', { table: 2, mine: pile(sword), theirs: 'apple:1:0::' });
		expect([loose(struck), struck.pack.offered?.grid.placed.length]).toEqual([had, 1]);
		const { [STARTS]: n, ...rest } = has(struck.pack);
		struck.sheet({ ...rest, ...(n > 1 && { [STARTS]: n - 1 }), apple: 1 });
		expect([loose(struck), struck.pack.offered, struck.pack.count('apple'), struck.pack.news]).toEqual([had, null, 1, [aside, 'The trade is done']]);

		const silent = agreed();
		left(silent);
		for (let i = 0; i < 6; i++) silent.frame(1);
		expect([loose(silent), silent.pack.offered?.grid.placed.length, silent.tally.dealt?.table, silent.pack.news], 'however long the zone may take').toEqual([had, 1, 2, [aside]]);
		silent.hears('done', { table: 2, mine: pile(sword), theirs: 'apple:1:0::' });
		silent.sheet({ ...rest, ...(n > 1 && { [STARTS]: n - 1 }), apple: 1 });
		expect(piles(silent.pack)).toEqual(piles(struck.pack));

		const lost = agreed();
		left(lost);
		lost.tally.tells = null;
		lost.barter.parts();
		lost.frame(9);
		expect([loose(lost), lost.pack.offered?.grid.placed.length, lost.pack.news]).toEqual([had, 1, [aside]]);
		lost.tally.tells = () => {};
		lost.sheet(has(lost.pack));
		expect([loose(lost), lost.pack.offered, lost.tally.dealt]).toEqual([had + 1, null, null]);
	});

	const back: Record<string, (o: ReturnType<typeof make>) => void> = {
		'the pack': (o) => act(o.game),
		'the hand': (o) => void click(o.game),
		'what is worn': (o) => (click(o.game), o.pack.clickWorn(SWORD)),
	};
	const goes: Record<string, (o: ReturnType<typeof make>) => void> = {
		'the line goes': (o) => ((o.tally.tells = null), o.barter.parts()),
		'they leave': (o) => (toggle(o.game), o.frame()),
		'they leave and the line goes': (o) => (toggle(o.game), o.frame(), (o.tally.tells = null), o.barter.parts()),
	};
	it.each(Object.keys(back).flatMap((to) => Object.keys(goes).map((way) => [to, way])))('and taken back into %s after the yes is aside once %s, and the like of it free', (to, way) => {
		for (const struck of [true, false]) {
			const o = make();
			const { pack } = o;
			const plain = () => [...looks(pack).values()].filter(({ ref, sigil }) => ref === STARTS && !sigil).reduce((n, { count }) => n + count, 0);
			const aside = () => (pack.offered?.grid.placed ?? []).map(({ item }) => pile({ ref: item.item_ref as Ref, count: item.count, ...own(item) }));
			const free = () => {
				const { offered } = pack;
				pack.offered = null;
				const all = [...looks(pack).values()].filter(({ ref }) => ref === STARTS).map(({ sigil }) => sigil);
				pack.offered = offered;
				return all;
			};
			const [had, all] = [plain(), has(pack)];
			o.opens();
			const laid = pack.grid.placed.find(({ item }) => pile({ ref: item.item_ref as Ref, count: 1, ...own(item) }) === pile(sword))!;
			o.to(o.at().grid, laid.x, laid.y);
			act(o.game);
			o.frame();
			o.hears('open', { table: 2, mine: pile(sword), theirs: 'apple:1:0::' });
			o.frame(4);
			o.table().agrees();
			o.frame();
			expect([o.said().at(-1)?.[0], aside()]).toEqual([DOES.agree, [pile(sword)]]);
			o.offered(STARTS);
			back[to](o);
			expect(aside()).toEqual([]);
			goes[way](o);
			for (let i = 0; i < 3; i++) o.frame(1);
			expect([aside(), free(), plain(), has(pack), pack.news]).toEqual([[pile(sword)], [undefined], had, all, ['What you agreed to give Bo stays aside until it is settled']]);
			o.tally.tells = () => {};
			const { [STARTS]: n } = all;
			if (way === 'they leave') struck ? o.hears('done', { table: 2, mine: pile(sword), theirs: 'apple:1:0::' }) : o.hears('ended');
			o.sheet(struck ? { ...all, [STARTS]: n - 1, apple: 1 } : all, struck ? [{ table: 2, gave: [{ item: STARTS, count: 1, wear: 9, sigil: 'sigil-of-the-edge' }], got: [{ item: 'apple', count: 1 }] }] : undefined);
			expect([pack.offered, plain(), has(pack)[STARTS], pack.count('apple')]).toEqual([null, had, struck ? n - 1 : n, struck ? 1 : 0]);
		}
	});

	it.each(['taken back', 'taken back and used up'])('leaves aside only what was agreed to, not what was laid there since: %s', (how) => {
		const o = make();
		o.opens();
		o.offers(['potion'], 'apple:1:0::');
		o.table().agrees();
		o.frame();
		o.offered('potion');
		act(o.game);
		o.mine('coin');
		act(o.game);
		expect([o.pack.offered!.count('potion'), o.pack.offered!.count('coin')]).toEqual([0, 40]);
		if (how !== 'taken back') while (o.pack.take('potion'));
		const all = has(o.pack);
		o.tally.tells = null;
		o.barter.parts();
		expect([o.pack.grid.placed.filter(({ item }) => item.item_ref === 'coin').map(({ item }) => item.count), o.pack.offered?.count('coin') ?? 0, o.pack.offered?.count('potion') ?? 0, has(o.pack)]).toEqual([[40], 0, how === 'taken back' ? all.potion : 0, all]);
	});

	it('that one is too new for, or that waits for a save, stays open and says so', () => {
		const o = make();
		o.opens();
		const mine = o.offers(['coin'], 'apple:1:0::');
		for (const [stands, says] of [['too_new', 'One of you is too new to give that much yet'], ['unsettled', 'The last trades are still being saved. Try again soon']] as const) {
			o.table().agrees();
			o.said();
			o.hears(stands, { table: 2, mine, theirs: 'apple:1:0::' });
			expect([o.game.menu !== null, o.table().notice]).toEqual([true, { text: says, bad: true }]);
		}
	});

	it('without room stays open, says whose room it is if that is the player’s, and can go on', () => {
		const o = make();
		const had = has(o.pack);
		o.opens();
		const mine = o.offers(['coin'], 'apple:1:0::');
		o.table().agrees();
		o.said();
		o.hears('no_room', { table: 2, mine, theirs: 'apple:1:0::' });
		expect([o.game.menu !== null, o.table().notice, has(o.pack)]).toEqual([true, { text: 'One of you cannot take all of that', bad: true }, had]);
		o.pack.grid.height = 1;
		o.pack.grid.width = 4;
		o.hears('no_room', { table: 2, mine, theirs: `${pile(sword)};${pile(sword)}` });
		expect(o.table().notice?.text).toBe('You have no room for all of that');
		o.frame(2);
		o.table().agrees();
		expect(o.said()).toEqual([]);
	});

	it('ends with the line, and is had if the next line tells that it was struck', () => {
		for (const agrees of [false, true])
			for (const done of agrees ? [true, false] : [false]) {
				const o = make();
				const had = has(o.pack);
				o.opens();
				o.offers([STARTS], 'recurve-bow:1:12::');
				if (agrees) o.table().agrees();
				o.tally.tells = null;
				o.barter.parts();
				expect([o.game.menu, o.pack.offered?.count(STARTS), has(o.pack), o.pack.news.length]).toEqual([null, agrees ? 1 : undefined, had, 1]);
				o.tally.tells = (d) => o.deeds.push(d);
				const now = done ? { ...had, [STARTS]: had[STARTS] - 1, 'recurve-bow': 1 } : had;
				const deals = done ? [{ table: 2, gave: [{ item: STARTS, count: 1, wear: 9, sigil: 'sigil-of-the-edge' }], got: [{ item: 'recurve-bow', count: 1, wear: 12 }] }] : undefined;
				o.sheet(now, deals);
				expect(o.pack.offered).toBeNull();
				o.sheet(now, deals);
				expect([has(o.pack), piles(o.pack).includes('recurve-bow:1:12::'), piles(o.pack).includes(pile(sword)), o.deeds]).toEqual([Object.fromEntries(Object.entries(now).sort()), done, !done, []]);
			}
	});
});

describe('what the other offers', () => {
	it('is read as it is written', () => {
		expect(told('')).toBeNull();
		expect(told(`2\t7\t5\t0\t1\t${pile(sword)};arrow:1:0::\t`)).toEqual({ stands: 2, player: 7, table: 5, agreed: false, they: true, mine: [pile(sword), 'arrow:1:0::'], theirs: [] });
		expect(read(pile(sword))).toEqual(sword);
		expect(pile(read('old-polaroid:1:0:0:'))).toBe('old-polaroid:1:0:0:');
	});

	it('lies where it lay, has more rows if it has to, and counts what there is no place for', () => {
		const pack = new Pack({ grids: { pack: { width: 10, height: 5, placed: [] } }, worn: { by_slot: {} } });
		expect(lays(pack, ['coin:5:0::', 'apple:1:0::']).fresh).toHaveLength(2);
		const [coin] = pack.grid.placed.filter((l) => l.item.item_ref === 'coin');
		const { fresh, more } = lays(pack, ['coin:5:0::', 'no-such-thing:1:0::']);
		expect([fresh, more, pack.grid.placed]).toEqual([[], 1, [coin]]);
		const many = lays(pack, Array.from({ length: 200 }, () => 'iron-sword:1:0::'));
		expect([pack.grid.height, many.more + many.fresh.length, many.more > 0]).toEqual([10, 200, true]);
	});
});
