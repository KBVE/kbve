import { addComponent, addEntity, createWorld } from 'bitecs';
import { Bone, Box3, BoxGeometry, Mesh, MeshBasicMaterial, Object3D, PerspectiveCamera, Scene, Texture, Vector3 } from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { GEAR, arrayed, bag } from './ally';
import { Arm, GRIPPING } from './arms';
import { Arrows } from './arrows';
import { Archer } from './bow';
import { catalogue } from './catalogue';
import { CLERK, SELLS } from './clerk';
import { crafts, learns, pays, spends, stows } from './craft';
import { dice } from './dungeon';
import { Body, Carries, Enemy, In, Side, type Game } from './game';
import { Life } from './health';
import { stationOf } from './lift';
import { Lying } from './lying';
import { cost } from './machinery';
import { CELL, act, click, drop, layout, point, toggle } from './menu';
import { Hands } from './moves';
import { ARROW, BOW, BROKEN, LIGHT, OFF, Pack, STARTS, SWORD, TORCH, kind, slot, type Ref } from './pack';
import { surface } from './psx';
import { rig } from './rig.fixture';
import { ZoneDeedKind, itemdb } from './rows';
import { saddlebag, stock as saddles } from './saddle';
import { price, shopOf, stock } from './shop';
import { SCRAPES } from './stone';
import { Skills, action, needs } from './skill';
import { lockOf } from './lock';
import { Drops, haul } from './loot';
import { SHARED, type Save } from './save';
import { Warren } from './warren';
import { seatOf, wicketOf } from './station';
import { HANDLE, SLANT, sword } from './sword';
import { DEEDS, PAGE, Tally, lays, mend, tally, totals, type Deed, type Sheet, type Where } from './tally';
import rules from '../zone/src/rules.json';
import { holds } from './sources';
import { allies, gather } from './systems/allies';
import { archery } from './systems/bow';
import { clerk } from './systems/clerk';
import { enlist } from './systems/foes';
import { loot } from './systems/loot';
import { hilt } from './systems/sword';
import { things } from './systems/things';
import { brand } from './systems/torch';
import { HAMLET } from './valley';
import { words } from './words';
import { Held } from './zone.fixture';

const DT = 1 / 60;
const { body } = await rig('character');
const empty = () => new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } });
const has = (pack: Pack): Record<string, number> => Object.fromEntries([...totals(pack)].filter(([, n]) => n).sort());
const at = (w: Where | undefined) => w && `${w.kind} ${w.id}`;
const said = ({ kind, by, changes, learnt, from, to }: Deed) => [kind, by, Object.fromEntries(changes), Object.fromEntries(learnt), ...(from || to ? [at(from), at(to)] : [])];

/** Opens the count of whoever is played, and gives what was told since. */
function counts(pack: Pack, skills = new Skills()) {
	const told: Deed[] = [];
	tally.opens({ pack, skills });
	tally.tells = (d) => told.push(d);
	return () => {
		tally.tick(1);
		return told.splice(0).map(said);
	};
}

/** A sheet as the zone would have it that takes every deed at its word. */
function applied(had: Record<string, number>, deeds: readonly Deed[]): Record<string, number> {
	const zone = new Held({ ...had });
	for (const deed of deeds) expect(zone.weighs(deed), JSON.stringify([deed, deeds])).toBeNull();
	return Object.fromEntries(Object.entries(zone.have).sort());
}

afterEach(() => {
	vi.restoreAllMocks();
	tally.tells = null;
	tally.opens({ pack: empty(), skills: new Skills() });
});

it('has the numbers of the wire', () => {
	expect(DEEDS).toEqual(Object.fromEntries(Object.entries(ZoneDeedKind).filter(([, n]) => n)));
});

describe('what was laid on the ground', () => {
	const sword = { ref: 'iron-sword' as Ref, count: 1, wear: 4, sigil: 'sigil-of-the-edge' as Ref };
	const heap = { at: [0, 0, 0] as [number, number, number], below: false, items: [sword] };
	const lain = (page: number): Deed => ({ page, seq: 1, kind: 'laid', by: '', changes: [['iron-sword', -1]], learnt: [], heap });
	const own = (page: number, of: object = {}) => ({ page, ack: 0, refused: [], kept: 0, kept_ms: 0, ...of });
	const opened = (owes: Deed[]) => {
		const [t, pack, sent]: [Tally, Pack, Deed[]] = [new Tally(), empty(), []];
		t.opens({ pack, skills: new Skills() }, owes);
		t.tells = (d) => void sent.push(d);
		return { t, pack, sent };
	};
	const like = [{ item_ref: 'iron-sword', count: 1, wear: 4, sigil: 'sigil-of-the-edge' }];

	it('by an earlier page and refused is had again once, though that is said without a sheet', () => {
		for (const has of [1, 0]) {
			const { t, pack, sent } = opened([lain(7)]);
			expect(t.hears(own(7, { ack: 1, refused: [1] }))).toBe(true);
			expect(pack.grid.placed.map(({ item }) => item)).toMatchObject(like);
			t.tick(1);
			expect(t.hears(own(PAGE, { sheet: { have: { 'iron-sword': has }, skills: {} } }))).toBe(!has);
			t.tick(1);
			expect([sent, t.owes(), pack.count('iron-sword')]).toEqual([[], [], has]);
		}
	});

	it('and refused, with the answer lost, is had again as it was', () => {
		const sheet = { have: { 'iron-sword': 1 }, skills: {}, pages: [[PAGE, 1], [7, 1]] as [number, number][] };
		for (const page of [PAGE, 7]) for (const kept of [0, 1]) {
			const { t, pack, sent } = opened([lain(page)]);
			if (page !== PAGE) t.hears(own(page, { ack: 1, kept }));
			t.hears(own(PAGE, { ...(page === PAGE && { ack: 1, kept }), sheet }));
			t.tick(1);
			expect(pack.grid.placed.map(({ item }) => item), `${page} ${kept}`).toMatchObject(like);
			expect(sent).toEqual([]);
			const { kept: { grids } } = mend(empty().kept, {}, sheet, [lain(page)]);
			expect(grids!.pack.placed.map(({ item }) => item)).toMatchObject(like);
		}
	});

	it('is passed over where this page has no row of it', () => {
		const odd = { ref: 'sword-of-tomorrow' as Ref, count: 1 };
		const { t, pack } = opened([{ ...lain(7), changes: [[odd.ref, -1]], heap: { ...heap, items: [odd, sword] } }]);
		t.hears(own(7, { ack: 1, refused: [1] }));
		t.hears(own(PAGE, { sheet: { have: { 'iron-sword': 1, [odd.ref]: 1 }, skills: {}, taken: [{ item: odd.ref, count: 1 }] } }));
		expect(pack.grid.placed.map(({ item }) => item)).toMatchObject(like);
	});
});

describe('the count', () => {
	it('tells what came and what went by itself, a few times a second', () => {
		const [t, pack, skills] = [new Tally(), empty(), new Skills({ mining: 5 })];
		pack.add('coin', 5);
		t.opens({ pack, skills });
		const told: Deed[] = [];
		t.tells = (d) => told.push(d);
		pack.add('coin', 2);
		pack.add('potion');
		skills.gain('mining', 7);
		t.tick(0.1);
		expect(told).toEqual([]);
		t.tick(0.2);
		pack.take('potion');
		t.tick(0.3);
		expect(told).toEqual([
			{ page: PAGE, seq: 1, kind: 'found', by: '', changes: [['coin', 2], ['potion', 1]], learnt: [['mining', 7]] },
			{ page: PAGE, seq: 2, kind: 'used', by: '', changes: [['potion', -1]], learnt: [] },
		]);
	});

	it('says nothing of what only changes its place, and counts the hand and what falls', () => {
		const pack = new Pack();
		pack.add('leather-vest');
		pack.add(TORCH, 2);
		const told = counts(pack);
		pack.wear(pack.grid.placed.find((l) => l.item.item_ref === 'leather-vest')!);
		pack.douse();
		pack.tidy();
		pack.click(0.5, 0.5);
		expect(pack.hand).not.toBeNull();
		expect(told()).toEqual([]);
		pack.throw();
		expect(pack.thrown.length).toBe(1);
		expect(told()).toEqual([]);
	});

	it('tells only whole experience, and keeps the rest', () => {
		const skills = new Skills();
		const told = counts(empty(), skills);
		for (let i = 0; i < 4; i++) skills.gain('enchanting', 12.5);
		skills.gain('mining', 0.5);
		expect(told()).toEqual([['found', '', {}, { enchanting: 50 }]]);
		skills.gain('mining', 0.5);
		expect(told()).toEqual([['found', '', {}, { mining: 1 }]]);
	});

	it('settles what came before a deed, and labels the deed alone', () => {
		const pack = empty();
		const told = counts(pack);
		pack.add('coin', 10);
		tally.deed('bought', 'smith', () => {
			pack.pay(3);
			pack.add('arrow');
		});
		pack.add('coin');
		expect(told()).toEqual([['found', '', { coin: 10 }, {}], ['bought', 'smith', { coin: -3, arrow: 1 }, {}], ['found', '', { coin: 1 }, {}]]);
	});

	it('is right after a deed that fails, and gives each within another its own', () => {
		const pack = empty();
		const told = counts(pack);
		expect(() =>
			tally.deed('laid', '', () => {
				pack.add('coin', 2);
				throw new Error('no');
			}),
		).toThrow('no');
		pack.add('coin');
		expect(told()).toEqual([['found', '', { coin: 2 }, {}], ['found', '', { coin: 1 }, {}]]);
		tally.deed('made', 'a', () => {
			pack.take('coin');
			lays(() => pack.take('coin'));
			tally.deed('made', 'a', () => pack.add('stone'));
			pack.add('stone');
		});
		expect(told()).toEqual([['made', 'a', { coin: -1 }, {}], ['laid', '', { coin: -1 }, {}], ['made', 'a', { stone: 2 }, {}]]);
	});

	it('does not count the pack of anyone else, nor before it is opened', () => {
		const pack = empty();
		expect(new Tally().deed('bought', 'smith', () => 3)).toBe(3);
		const told = counts(pack);
		bag(pack.kept, 'camp 0').add('coin', 3);
		empty().add('coin', 3);
		expect(told()).toEqual([]);
	});
});

describe('what is owed', () => {
	const alone = (coins = 0) => {
		const [t, pack] = [new Tally(), empty()];
		if (coins) pack.add('coin', coins);
		const skills = new Skills();
		t.opens({ pack, skills });
		return { t, pack, skills, step: () => t.tick(1) };
	};

	it('does not grow by each thing found or shot while there is no line', () => {
		const { t, pack, skills, step } = alone();
		pack.add(ARROW, 20);
		step();
		const before = has(pack);
		for (let i = 0; i < 2000; i++) {
			t.deed('laid', '', () => pack.take(ARROW));
			skills.gain('mining', 1);
			step();
			pack.add(ARROW);
			if (i % 5 === 0) pack.add('coin');
			if (i % 7 === 0) pack.take('coin');
			step();
		}
		const owes = t.owes();
		expect(owes.length).toBeLessThan(60);
		expect(applied({}, owes)).toEqual(has(pack));
		expect(before[ARROW]).toBe(20);
		expect(owes.flatMap((d) => d.learnt).reduce((n, [, xp]) => n + xp, 0)).toBe(2000);
		expect(owes.map((d) => d.seq)).toEqual(owes.map((_, i) => i + 1));
	});

	it('has what a pack held come after the pack', () => {
		const { t, pack, step } = alone(1);
		pack.add('quiver', 2);
		step();
		for (let i = 0; i < 2; i++) {
			pack.take('quiver');
			pack.add(ARROW, 100);
			step();
		}
		const owes = t.owes().map(({ kind, changes }) => [kind, ...changes.flat()]);
		expect(owes[0]).toEqual(['found', 'quiver', 2]);
		expect(owes.slice(1).map(([kind]) => kind).slice(0, 2)).toEqual(['used', 'found']);
		expect(applied({ coin: 1 }, t.owes())).toEqual(has(pack));
	});

	it('is never put in with one that was sent', () => {
		const { t, pack, step } = alone();
		pack.add('coin');
		step();
		const sent: Deed[] = [];
		t.tells = (d) => sent.push(d);
		const first = t.owes();
		t.tells = null;
		pack.add('coin');
		step();
		pack.add('coin');
		step();
		expect(t.owes()).toEqual([...first, { ...first[0], seq: 2, changes: [['coin', 2]] }]);
		expect(sent).toEqual([]);
	});

	it('goes on from an earlier page, whose deeds keep its number', () => {
		const old: Deed = { page: 7, seq: 4, kind: 'found', by: '', changes: [['coin', 1]], learnt: [] };
		const [t, pack] = [new Tally(), empty()];
		pack.add('coin', 1);
		t.opens({ pack, skills: new Skills() }, [old]);
		pack.add('coin');
		expect(t.owes().map(({ page, seq }) => [page, seq])).toEqual([[7, 4], [PAGE, 1]]);
		t.hears({ page: 7, ack: 4, refused: [], kept: 4, kept_ms: 50 });
		expect(t.owes().map(({ page }) => page)).toEqual([PAGE]);
		expect(t.kept).toBeNull();
		t.hears({ page: PAGE, ack: 1, refused: [], kept: 1, kept_ms: 99 });
		expect([t.owes(), t.kept]).toEqual([[], 99]);
	});

	it('goes once it is written, not once it is in the sheet', () => {
		const { t, pack, step } = alone();
		t.tells = () => {};
		pack.add('coin');
		step();
		pack.add('potion');
		step();
		t.hears({ page: PAGE, ack: 2, refused: [], kept: 0, kept_ms: 40 });
		expect([t.owes().map(({ seq }) => seq), t.kept]).toEqual([[1, 2], null]);
		t.hears({ page: PAGE, ack: 2, refused: [], kept: 1, kept_ms: 50 });
		expect([t.owes().map(({ seq }) => seq), t.kept]).toEqual([[2], null]);
		t.hears({ page: PAGE, ack: 2, refused: [], kept: 2, kept_ms: 60 });
		expect([t.owes(), t.kept]).toEqual([[], 60]);
	});

	it('is done to the sheet again when the zone comes back without it', () => {
		const old: Deed = { page: 7, seq: 4, kind: 'found', by: '', changes: [['stone', 1]], learnt: [] };
		const [t, pack, skills] = [new Tally(), empty(), new Skills()];
		pack.add('stone');
		t.opens({ pack, skills }, [old]);
		const begins = () => {
			t.tells = null;
			t.tells = () => {};
		};
		begins();
		pack.add('coin', 2);
		t.tick(1);
		pack.add('potion');
		skills.gain('mining', 3);
		t.tick(1);
		const all = { coin: 2, potion: 1, stone: 1 };
		t.hears({ page: 7, ack: 4, refused: [], kept: 0, kept_ms: 0 });
		expect(t.hears({ page: PAGE, ack: 2, refused: [], sheet: { have: all, skills: { mining: 3 } }, kept: 0, kept_ms: 0 })).toBe(false);
		// On the same line, and on a new one where it has nothing to say of the earlier page.
		expect(t.hears({ page: PAGE, ack: 1, refused: [], sheet: { have: { coin: 2, stone: 1 }, skills: {} }, kept: 1, kept_ms: 9 })).toBe(false);
		begins();
		expect(t.hears({ page: PAGE, ack: 1, refused: [], sheet: { have: { coin: 2 }, skills: {} }, kept: 1, kept_ms: 9 })).toBe(false);
		expect([has(pack), skills.xp.mining]).toEqual([all, 3]);
		expect(t.owes().map(({ page, seq }) => [page, seq])).toEqual([[7, 4], [PAGE, 2]]);
	});

	it('is put right after a refusal by the sheet and what came later, told once and not told of', () => {
		const { t, pack, skills, step } = alone(10);
		const sent: Deed[] = [];
		t.tells = (d) => sent.push(d);
		pack.add('crystal-sword');
		skills.gain('mining', 9);
		step();
		pack.add('potion', 2);
		step();
		pack.take('coin');
		expect(t.hears({ page: PAGE, ack: 1, refused: [1], sheet: { have: { coin: 10 }, skills: {}, pages: [[PAGE, 1]] }, kept: 0, kept_ms: 5 })).toBe(true);
		expect([has(pack), skills.xp.mining, t.kept]).toEqual([{ coin: 9, potion: 2 }, 0, null]);
		expect(pack.news.filter((n) => n === words('news.put_right'))).toHaveLength(1);
		const many = sent.length;
		step();
		expect(sent.length).toBe(many);
		expect(t.owes().map(({ seq }) => seq)).toEqual([2, 3]);
		pack.news.length = 0;
		expect(t.hears({ page: PAGE, ack: 3, refused: [], sheet: { have: { coin: 9, potion: 2 }, skills: {} }, kept: 0, kept_ms: 5 })).toBe(false);
		expect(pack.news).toEqual([]);
	});

	it('takes what was sold of a thing that was refused to have been nothing', () => {
		const { t, pack, step } = alone();
		pack.add('crystal-sword');
		step();
		t.tells = () => {};
		pack.take('crystal-sword');
		pack.add('coin', 3);
		t.hears({ page: PAGE, ack: 1, refused: [1], sheet: { have: {}, skills: {} }, kept: 0, kept_ms: 0 });
		expect(has(pack)).toEqual({ coin: 3 });
	});
});

const REFS = Object.keys(itemdb) as Ref[];

describe('any pack', () => {
	it.each(Array.from({ length: 12 }, (_, i) => i))('is what its deeds come to, however it is used (%i)', (seed) => {
		const roll = dice(seed * 7919 + 1);
		const any = <T>(of: readonly T[]): T => of[roll(of.length)];
		const pack = new Pack();
		const skills = new Skills();
		pack.add('coin', 60);
		pack.add(ARROW, 12);
		const other = bag(pack.kept, 'ally 0');
		const had = has(pack);
		const t = new Tally();
		t.opens({ pack, skills });
		const sent: Deed[] = [];
		const held = REFS.filter((r) => slot(r));
		const laid = () => any(pack.grid.placed);
		const does: (() => unknown)[] = [
			() => pack.add(any(REFS), 1 + roll(4)),
			() => pack.add(any(held), 1),
			() => pack.add(any([BROKEN, ARROW, TORCH, 'coin'] as Ref[]), 1 + roll(9)),
			() => pack.take(any(REFS)),
			() => laid() && pack.wear(laid()),
			() => pack.click(roll(10) + 0.5, roll(8) + 0.5),
			() => pack.clickWorn(any([SWORD, 'head', 'chest', 'back', 'pack', OFF, LIGHT])),
			() => pack.bare(any(['head', 'chest', 'back', 'pack', OFF, LIGHT])),
			() => pack.throw(),
			() => pack.shut(),
			() => pack.tidy(),
			() => pack.bind(),
			() => pack.pay(roll(12)),
			() => pack.light(),
			() => t.deed('laid', '', () => pack.spend()),
			() => pack.douse(),
			() => pack.change(),
			() => pack.tire(any([SWORD, 'chest', 'head', OFF]), 40),
			() => laid() && pack.dent(laid(), 60),
			() => laid() && t.deed('laid', '', () => pack.give(laid(), other)),
			() => other.grid.placed.length && other.give(any(other.grid.placed), pack),
			() => t.deed('laid', '', () => pack.thrown.splice(0)),
			() => {
				const item = t.deed('laid', '', () => pack.disarm());
				if (item && roll(2)) pack.rearm(item);
			},
			() => skills.gain('mining', roll(5)),
			() => t.deed('made', 'x', () => spends(pack, SCRAPES)),
			() => void (t.tells = roll(2) ? (d) => sent.push(d) : null),
			() => t.owes(),
		];
		for (let n = 0; n < 900; n++) {
			any(does)();
			if (roll(3)) t.tick(roll(2) ? 1 : 0.05);
			pack.news.length = 0;
			if (n % 50) continue;
			expect(applied(had, t.owes())).toEqual(has(pack));
		}
		const owes = t.owes();
		expect(new Set(owes.map((d) => d.seq)).size).toBe(owes.length);
		for (const d of sent) expect(owes.find((o) => o.seq === d.seq)).toEqual(d);
		expect(owes.flatMap((d) => d.learnt).reduce((n, [, xp]) => n + xp, 0)).toBe(skills.xp.mining ?? 0);
	});

	it.each(Array.from({ length: 12 }, (_, i) => i))('is brought to any sheet, and what stays is as it was (%i)', (seed) => {
		const roll = dice(seed * 104729 + 3);
		const pack = new Pack();
		for (let i = 0; i < 30; i++) {
			const ref = REFS[roll(REFS.length)];
			pack.add(ref, 1 + roll(3), undefined, roll(9));
			const worn = pack.grid.placed.find((l) => slot(l.item.item_ref));
			if (worn && roll(2)) pack.wear(worn);
		}
		const sheet: Sheet = { have: {}, skills: { mining: roll(50) }, pages: [[3, 5]] };
		for (const [ref, n] of totals(pack)) if (roll(3)) sheet.have[ref] = Math.max(1, n - roll(2));
		for (let i = 0; i < 25; i++) sheet.have[REFS[roll(REFS.length)]] = 1 + roll(40);
		const owes: Deed[] = [
			{ page: 3, seq: 5, kind: 'found', by: '', changes: [['coin', 1000]], learnt: [] },
			{ page: 3, seq: 6, kind: 'found', by: '', changes: [['coin', 7]], learnt: [['mining', 4]] },
		];
		const before = structuredClone(pack.kept);
		const { kept, skills, over } = mend(pack.kept, { fishing: 3 }, sheet, owes);
		expect(pack.kept).toEqual(before);
		const now = new Pack(kept);
		now.thrown.push(...over);
		expect(has(now)).toEqual(Object.fromEntries(Object.entries({ ...sheet.have, coin: (sheet.have.coin ?? 0) + 7 }).sort()));
		expect(skills).toEqual({ fishing: 0, mining: sheet.skills.mining + 4 });
		expect(now.grid.height).toBe(kept.grids.pack.height);
	});

	it('is left alone by a sheet that agrees, wear, sigils and places too', () => {
		const pack = new Pack();
		pack.add('leather-vest', 1, undefined, 4, 'sigil-of-the-ward');
		pack.add('coin', 70);
		const { kept, over } = mend(pack.kept, {}, { have: has(pack), skills: {} }, []);
		expect([kept, over]).toEqual([pack.kept, []]);
	});

	it('gives up the loose before the worn, and the worn out and plain first', () => {
		const pack = new Pack();
		pack.add(STARTS, 1, undefined, 9);
		pack.add(STARTS, 1, undefined, 2);
		pack.add(STARTS, 1, undefined, 20, 'sigil-of-the-edge');
		const one = (n: number) => new Pack(mend(pack.kept, {}, { have: { [STARTS]: n }, skills: {} }, []).kept);
		expect(one(3).grid.placed.map((l) => l.item.wear).sort()).toEqual([2, 20]);
		expect(one(2).grid.placed.map((l) => l.item.wear)).toEqual([20]);
		expect([one(1).grid.placed.length, one(1).sword]).toEqual([0, STARTS]);
		expect(one(0).sword).toBeNull();
	});
});

describe('a table', () => {
	const open = (pack: Pack, other: Parameters<typeof toggle>[1]) => {
		const game = { pack, life: new Life(), menu: null as Parameters<typeof toggle>[0]['menu'], stage: { canvas: { width: 640, height: 480 } } };
		toggle(game, other);
		const at = layout(640, 480, pack.grid, other!.pack.grid, other!.slots?.map(({ on }) => on));
		const to = (x: number, y: number) => point(game, x - game.menu!.x, y - game.menu!.y);
		const on = (g: { x: number; y: number }, of: Pack, ref: Ref) => {
			const l = of.grid.placed.find((p) => p.item.item_ref === ref)!;
			to(g.x + (l.x + 0.5) * CELL, g.y + (l.y + 0.5) * CELL);
		};
		return { game, mine: (ref: Ref) => on(at.grid, pack, ref), theirs: (ref: Ref) => on(at.other, other!.pack, ref), bare: () => to(at.other.x + 3.5 * CELL, at.other.y + 2.5 * CELL), worn: (n: number) => (({ x, y }) => to(x + CELL, y + CELL))(at.tack(other!.slots![n].on)) };
	};

	it("has the keeper's name on what is bought and sold, with the coins in the same deed", () => {
		const pack = empty();
		pack.add('coin', 200);
		pack.add('wolf-pelt', 3);
		pack.add('ranger-hood');
		const shop = shopOf('hamlet-outfitter');
		const told = counts(pack);
		const { game, mine, theirs } = open(pack, { pack: stock(shop), name: '', e: -1, shop });
		theirs('leather-gloves');
		act(game);
		click(game);
		drop(game, null);
		const much = price('leather-gloves');
		expect(told()).toEqual([1, 2].map(() => ['bought', 'hamlet-outfitter', { coin: -much, 'leather-gloves': 1 }, {}]));
		mine('wolf-pelt');
		act(game);
		expect(told()).toEqual([['sold', 'hamlet-outfitter', { coin: 3 * Math.floor(price('wolf-pelt') / 2), 'wolf-pelt': -3 }, {}]]);
		mine('ranger-hood');
		click(game);
		theirs('leather-vest');
		click(game);
		expect(told()).toEqual([['sold', 'hamlet-outfitter', { coin: Math.floor(price('ranger-hood') / 2), 'ranger-hood': -1 }, {}]]);
		pack.pay(pack.count('coin'));
		told();
		theirs('leather-vest');
		act(game);
		expect(told()).toEqual([]);
	});

	it('has what an ally is given moved to their bag, and what comes back out of it', () => {
		const pack = new Pack();
		pack.add('vanguard-helm');
		pack.add('potion', 2);
		const [theirs, worn] = [bag(pack.kept, 'ally 0'), arrayed(pack.kept, 'ally 0')];
		const told = counts(pack);
		const o = open(pack, { pack: theirs, name: '', e: 1, slots: GEAR.map((on, i) => ({ on, name: on, pack: worn[i] })) });
		const was = worn[GEAR.indexOf('head')].grid.placed[0].item.item_ref;
		o.mine('vanguard-helm');
		act(o.game);
		expect(told()).toEqual([['moved', '', { [was]: 1 }, {}, 'bag ally 0', undefined], ['moved', '', { 'vanguard-helm': 1 }, {}, undefined, 'bag ally 0']]);
		o.mine('potion');
		act(o.game);
		expect(told()).toEqual([['moved', '', { potion: 2 }, {}, undefined, 'bag ally 0']]);
		o.theirs('potion');
		click(o.game);
		expect(told()).toEqual([['moved', '', { potion: 2 }, {}, 'bag ally 0', undefined]]);
		o.bare();
		click(o.game);
		expect(told()).toEqual([['moved', '', { potion: 2 }, {}, undefined, 'bag ally 0']]);
		o.worn(GEAR.indexOf('head'));
		click(o.game);
		expect(told()).toEqual([['moved', '', { 'vanguard-helm': 1 }, {}, 'bag ally 0', undefined]]);
		click(o.game);
		expect(told()).toEqual([['moved', '', { 'vanguard-helm': 1 }, {}, undefined, 'bag ally 0']]);
	});

	it("has what a horse's bag is given moved there", () => {
		const pack = empty();
		saddles(pack.kept, 0);
		pack.add('coin', 5);
		const told = counts(pack);
		const o = open(pack, { pack: saddlebag(pack.kept, 0), name: '', e: 1 });
		o.mine('coin');
		act(o.game);
		expect(told()).toEqual([['moved', '', { coin: 5 }, {}, undefined, 'bag saddle:0']]);
	});
});

describe('work', () => {
	beforeEach(() => void vi.spyOn(Math, 'random').mockReturnValue(0.99));
	const at = (skill: Parameters<typeof needs>[0] & string, level: number, ...some: [Ref, number][]) => {
		const [pack, skills] = [empty(), new Skills({ [skill]: needs(skill, level) })];
		for (const [ref, n] of some) pack.add(ref, n);
		return { pack, skills, told: counts(pack, skills) };
	};

	it('is made of what it takes in one deed, and gives in the next', () => {
		const a = action('smithing', 'smelt-iron-bar');
		const g = at('smithing', a.required_level, ['iron-ore', 1], ['coal', 1]);
		expect(spends(g.pack, a)).toBe(true);
		pays(g, 'smithing', a, true);
		expect(told(g)).toEqual([['made', a.ref, { 'iron-ore': -1, coal: -1 }, {}], ['made', a.ref, { 'iron-bar': 1 }, { smithing: a.xp_reward * 2 }]]);
	});

	it('counts what there is no room for as made, and laid down when it falls', () => {
		const a = action('smithing', 'smelt-iron-bar');
		const g = at('smithing', a.required_level, ['stone', 9999]);
		pays(g, 'smithing', a, false);
		expect(told(g)).toEqual([['made', a.ref, { 'iron-bar': 1 }, { smithing: a.xp_reward }]]);
		lays(() => g.pack.thrown.splice(0));
		expect(told(g)).toEqual([['laid', '', { 'iron-bar': -1 }, {}]]);
	});

	it('is one deed where it is all done as one', () => {
		const a = action('leatherworking', 'tan-leather');
		const g = at('leatherworking', a.required_level, ['hide', 1]);
		crafts(a, () => {
			spends(g.pack, a);
			stows(g.pack, [{ ref: 'leather', count: 1 }]);
			learns(g, 'leatherworking', 5);
		});
		expect(told(g)).toEqual([['made', a.ref, { hide: -1, leather: 1 }, { leatherworking: 5 }]]);
	});

	it('may take and give nothing, or teach and no more', () => {
		const a = action('engineering', 'mend-berth');
		const g = at('engineering', 0, ['scrap-metal', 1]);
		spends(g.pack, a);
		expect(told(g)).toEqual([['made', a.ref, { 'scrap-metal': -1 }, {}]]);
		crafts(a, () => learns(g, 'engineering', 8));
		expect(told(g)).toEqual([['made', a.ref, {}, { engineering: 8 }]]);
	});

	it('that takes nothing is found', () => {
		const a = action('mining', 'gather-stone');
		const g = at('mining', a.required_level);
		pays(g, 'mining', a, false);
		expect(told(g)).toEqual([['found', '', { stone: 1 }, { mining: a.xp_reward }]]);
	});

	const told = (g: { told: () => unknown[] }) => g.told();
});

/** As much of the game as a system needs to run by itself. */
function game(pack: Pack) {
	const own = body();
	const hands = new Hands(new Arm(own, 'l'), new Arm(own, 'r', GRIPPING));
	hands.right.hold(new Object3D(), HANDLE, SLANT);
	const camera = new PerspectiveCamera();
	camera.position.set(0, 1.6, 0);
	camera.updateMatrixWorld(true);
	const ground = { struck: () => null, ground: () => 0, collide: () => {} };
	const look = surface({ map: new Texture() });
	const arrows = new Arrows(look, ground as never);
	const lie = () => ({ arrows: arrows.elsewhere(ground as never), brands: { all: [] }, drops: new Drops(ground as never), ground });
	const tossed: unknown[] = [];
	const [world, scene] = [new Scene(), new Scene()];
	const it = {
		pack, hands, own, arrows, ground, tossed, skills: new Skills(), ecs: createWorld(), life: new Life(), feet: Object.assign(new Vector3(), { level: ground }), me: { yaw: 0, pitch: 0 }, jolt: new Vector3(), later: [], keeps: [], dropped: [], fires: [], resumes: null,
		tipped: { of: 'poison', arrows: 0 }, lies: { dungeon: { ...lie(), arrows }, valley: lie() }, stage: { camera, world, scene, near: new Scene(), canvas: { width: 640, height: 480 } }, aims: { archer: new Archer(), held: false, fresh: false, lets: false, reach: null },
		brands: { all: [], lying: () => [], toss: () => tossed[tossed.push({}) - 1], give: () => {} }, warren: { bare: () => null, props: () => [], torches: () => [], burns: () => false, worked: new Set(), shaft: null }, shield: { waits: false, busy: false, sheathed: false },
		walls: new Texture(), drops: new Drops(ground as never), thefts: { opened: new Set() }, legs: { stoops: false }, realm: { in: false }, doorway: () => null, figures: {}, bearing: { sword: new Mesh() }, rod: { group: new Object3D(), wood: new Mesh() },
		blade: new Mesh(sword(), surface({ map: new Texture(), heats: true })), heat: { blade: 0, hilt: 0 }, steel: null, desk: { asks: false, answers: null, talk: null }, speaks: { asks: false, answers: null, talk: null }, fray: { calm: true }, owed: 0,
		torch: { held: new Object3D(), lit: 1, out: 0, at: new Vector3(), asked: false, stows: false, drops: false, snaps: false }, awake: true, menu: null, carries: null, rides: false, outside: false, hunts: { of: () => null }, astride: new Set(), sink: 0,
	};
	const made = it as unknown as Game & { tossed: unknown[] };
	made.lies.dungeon.drops = made.drops;
	made.lying = new Lying(made);
	return made;
}

describe('what is let go of to be had again', () => {
	const ALONE = 11;
	beforeEach(() => {
		const any: unknown = new Proxy(() => {}, { get: (_, key) => (key === Symbol.toPrimitive ? () => 0 : any), apply: () => any, set: () => true });
		vi.stubGlobal('document', { createElement: () => ({ getContext: () => any }) });
	});
	afterEach(() => void vi.unstubAllGlobals());

	it('is laid when it falls at the feet, and found when it is picked up', () => {
		const pack = empty();
		pack.add('potion', 2);
		const g = game(pack);
		const run = loot(g);
		const told = counts(pack);
		pack.click(0.5, 0.5);
		pack.throw();
		expect(told()).toEqual([]);
		run(DT, 0);
		expect([told(), pack.aloft.length]).toEqual([[], 2]);
		for (let t = 0; t < ALONE; t += DT) run(DT, t);
		expect(told()).toEqual([['laid', '', { potion: -2 }, {}]]);
		for (let t = 0; t < 2; t += DT) run(DT, t);
		for (const { at } of [...g.drops.items]) {
			Object.assign(g.feet, { x: at.x, z: at.z });
			for (let t = 0; t < 1; t += DT) run(DT, t);
		}
		expect(pack.count('potion')).toBe(2);
		expect(told(), 'each by itself, as the zone may not have had them laid').toEqual([1, 1].map((potion) => ['found', '', { potion }, {}]));
	});

	it('is of the chest it fell out of when it is picked up, by the page after too, and only in the dungeon all share', () => {
		const warren = new Warren(SHARED);
		const p = [0, 1, 2, 3, 4].flatMap((z) => warren.block(1, z).props).find((p) => haul(p).some(({ ref }) => ref === ARROW) && haul(p).some(({ ref }) => ref === 'coin') && !lockOf(p))!;
		const walks = (g: Game, run: ReturnType<typeof loot>) => {
			for (let n = 0; g.drops.items.length && n < 99; n++) {
				const [{ at }] = g.drops.items;
				Object.assign(g.feet, { x: at.x, y: at.y, z: at.z });
				for (let t = 0; t < 1; t += DT) run(DT, t);
			}
		};
		for (const seed of [SHARED, 7]) {
			const pack = empty();
			const g = Object.assign(game(pack), { warren: Object.assign(new Warren(SHARED), { seed }) });
			loot(g);
			g.warren.broke(p);
			const save = { drops: [] } as unknown as Save;
			for (const keeps of g.keeps) keeps(save);
			const next = Object.assign(game(pack), { warren: g.warren, resumes: JSON.parse(JSON.stringify(save)) });
			const run = loot(next);
			tally.opens({ pack, skills: new Skills() });
			walks(next, run);
			const told = tally.owes();
			const want = Object.fromEntries(haul(p).filter(({ ref }) => seed === SHARED || ref !== ARROW).map(({ ref, count }) => [ref, count]));
			const got: Record<string, number> = {};
			for (const { changes, kind, from } of told) {
				expect([kind, from]).toEqual(seed === SHARED ? ['moved', { kind: 'prop', id: p.id }] : ['found', undefined]);
				for (const [ref, by] of changes) got[ref] = (got[ref] ?? 0) + by;
			}
			expect(got).toEqual(want);
		}
	});

	it('is an arrow that is loosed', () => {
		const pack = new Pack();
		pack.add(BOW);
		pack.add(ARROW, 3);
		pack.change();
		const g = game(pack);
		const run = archery(g);
		const told = counts(pack);
		g.aims.held = g.aims.fresh = true;
		for (let t = 0; t < 3; t += DT) run(DT, t);
		expect(told()).toEqual([]);
		g.aims.held = false;
		run(DT, 3);
		expect([told(), pack.aloft.length]).toEqual([[], 1]);
		g.lying.update(ALONE);
		expect(told()).toEqual([['laid', '', { [ARROW]: -1 }, {}]]);
	});

	it('is no arrow where the bow still came up as its button was let go of with no line', () => {
		for (const lets of [false, true]) {
			const pack = new Pack();
			pack.add(BOW);
			pack.add(ARROW, 3);
			pack.change();
			const g = game(pack);
			const run = archery(g);
			g.aims.held = g.aims.fresh = true;
			run(DT, 0);
			for (let t = 0; t < 1; t += DT) run(0, t);
			expect(g.aims.fresh, 'the bow is not up yet').toBe(true);
			g.aims.held = false;
			g.aims.lets = lets;
			for (let t = 0; t < 1; t += DT) run(0, t);
			for (let t = 0; t < 4; t += DT) run(DT, t);
			expect(pack.aloft.length).toBe(lets ? 0 : 1);
		}
	});

	it('is a torch that is thrown, or dropped for the bow, while a spare one comes to hand unsaid', () => {
		for (const bow of [false, true]) {
			const pack = new Pack();
			pack.add(BOW);
			pack.add(TORCH, 2);
			pack.douse();
			if (bow) pack.change();
			const g = game(pack);
			const run = brand(g);
			const told = counts(pack);
			for (let t = 0; t < 1; t += DT) run(DT, t);
			if (bow) g.torch.drops = true;
			else g.torch.asked = true;
			for (let t = 0; t < 2; t += DT) run(DT, t);
			expect([g.tossed.length, told(), pack.aloft.length]).toEqual([1, [], 1]);
			g.lying.update(ALONE);
			expect(told()).toEqual([['laid', '', { [TORCH]: -1 }, {}]]);
		}
	});

	it('is a sword too hot to hold', () => {
		const pack = new Pack();
		const g = game(pack);
		const run = hilt(g);
		const told = counts(pack);
		g.heating = true;
		for (let t = 0; t < 6 && !g.dropped.length; t += DT) run(DT, t);
		expect(told()).toEqual([['laid', '', { [STARTS]: -1 }, {}]]);
		pack.rearm(g.dropped[0].item);
		expect(told()).toEqual([['found', '', { [STARTS]: 1 }, {}]]);
	});

	it('is a torch given to an ally, but not what heals them', () => {
		const pack = new Pack();
		pack.add(TORCH);
		pack.add('potion');
		const g = game(pack);
		g.outside = true;
		const e = addEntity(g.ecs);
		for (const of of [Enemy, Body, Side, In]) addComponent(g.ecs, e, of);
		const at = new Vector3(0, 0, -1.5);
		Enemy[e] = { at, middle: at.clone().setY(1.2), fallen: false, hurt: 0.6, spare: 'free', face: () => {}, heal: () => {}, grab: () => {} } as never;
		[Side[e], In[e]] = ['ally', 'valley'];
		const run = allies(g);
		const told = counts(pack);
		const says = (what: RegExp) => {
			g.speaks.answers = Number(g.speaks.talk!.choices.find(([, line]) => what.test(line))![0]);
			run(DT, 0);
		};
		g.speaks.asks = true;
		run(DT, 0);
		says(/torch/i);
		expect(told()).toEqual([['laid', '', { [TORCH]: -1 }, {}]]);
		says(/potion/i);
		expect(told()).toEqual([['used', '', { potion: -1 }, {}]]);
		Enemy.length = Side.length = In.length = 0;
	});

	const ally = (g: Game, id: string, hurt = 0) => {
		const at = new Vector3(0, 0, -1.5);
		const foe = { at, middle: at.clone().setY(1.2), fallen: null as unknown, hurt, spare: 'free', face: () => {}, heal: vi.fn(), grab: () => {} };
		const e = enlist(g, { who: { id }, foe, body: undefined } as never, 'ally');
		return { e, foe };
	};

	it.each(['ally 0', 'thrall'] as const)('is all that one of the player\'s own wore and carried when they fell, once (%s)', (id) => {
		const pack = empty();
		const g = game(pack);
		const run = allies(g);
		const told = counts(pack);
		const { e, foe } = ally(g, id);
		bag(pack.kept, id).add('potion', 2);
		told();
		run(DT, 0);
		const had = { ...rules.bags[id].first, potion: 2 };
		foe.fallen = {};
		run(DT, 0);
		run(DT, 0);
		expect(told()).toEqual([['moved', '', had, {}, `bag ${id}`, undefined], ['laid', '', Object.fromEntries(Object.entries(had).map(([ref, n]) => [ref, -n])), {}]]);
		expect([has(Carries[e]), g.drops.items.length]).toEqual([Object.fromEntries(Object.entries(had).sort()), 0]);
		expect(arrayed(pack.kept, id).flatMap((w) => w.grid.placed)).toEqual([]);
		// The next by that name keeps what it is given while the first still lies there.
		ally(g, id);
		bag(pack.kept, id).add('potion', 1);
		run(DT, 0);
		expect(bag(pack.kept, id).count('potion')).toBe(1);
		Enemy.length = Side.length = In.length = Carries.length = 0;
	});

	it('is come by by an ally out of the place it is of, and eaten out of their own bag', () => {
		const pack = empty();
		const g = game(pack);
		Object.assign(g.warren, { seed: SHARED });
		const run = allies(g);
		const told = counts(pack);
		const { e, foe } = ally(g, 'ally 1', 0.9);
		const real = holds(new Warren(SHARED).block(1, 0), 1, 0).find(({ kind, most }) => kind === 'prop' && most.potion)!;
		g.drops.spill({ x: 0, z: 0 }, 0, [{ ref: 'potion', count: 1, from: { kind: 'prop', id: real.id } }, { ref: 'coin', count: 1 }]);
		for (const item of [...g.drops.items]) gather(g, e, item);
		expect(told()).toEqual([['found', '', { coin: 1 }, {}], ['laid', '', { coin: -1 }, {}], ['moved', '', { potion: 1 }, {}, `prop ${real.id}`, undefined], ['moved', '', { potion: 1 }, {}, undefined, 'bag ally 1'], ['found', '', { coin: 1 }, {}], ['moved', '', { coin: 1 }, {}, undefined, 'bag ally 1']]);
		for (let t = 0; t < 4; t += DT) run(DT, t);
		expect(foe.heal).toHaveBeenCalledTimes(1);
		expect(told()).toEqual([['used', '', { potion: -1 }, {}, 'bag ally 1', undefined]]);
		Enemy.length = Side.length = In.length = 0;
	});

	it('is not what is put in a bowl, which is moved there and is again theirs if there was no place for it', () => {
		const pack = empty();
		pack.add('apple', 2);
		const g = game(pack);
		const [key, stocked] = [...catalogue()].find(([, s]) => s.slots.some((o) => s.things.get(o.into)!.name.includes('Bowl')))!;
		const one = stocked.things.get(stocked.slots.find((o) => stocked.things.get(o.into)!.name.includes('Bowl'))!.into)!;
		const { x, z } = HAMLET[stocked.at];
		const mesh = new Mesh(new BoxGeometry(0.1, 0.1, 0.1), new MeshBasicMaterial());
		mesh.position.set(x, 0, z);
		mesh.updateMatrixWorld(true);
		const item = { id: one.id, name: one.name, start: 0, count: 36, box: new Box3(new Vector3(...one.min), new Vector3(...one.max)) };
		const top = item.box.getCenter(new Vector3()).applyMatrix4(mesh.matrixWorld);
		Object.assign(g.feet, { x, z });
		g.stage.camera.position.copy(top).setY(top.y + 0.5);
		g.stage.camera.lookAt(top);
		g.stage.camera.updateMatrixWorld(true);
		const run = things(g, [{ at: stocked.at, draws: [{ mesh, items: [item] }] }]);
		const told = counts(pack);
		run(DT, 0);
		expect(g.thing, key).not.toBeNull();
		g.ledger = { diff: { taken: {}, placed: {} }, ask: () => expect.unreachable('a guest asks so'), answers: () => [], heard: () => [] };
		g.puts = true;
		run(DT, 0);
		expect(told()).toEqual([['moved', '', { apple: 1 }, {}, undefined, `shelf ${key}`]]);
		expect(pack.count('apple')).toBe(1);
		const [{ seq }] = tally.owes().slice(-1);
		tally.hears({ page: PAGE, ack: seq, refused: [seq], kept: 0, kept_ms: 1 });
		expect([pack.count('apple'), told()]).toEqual([2, []]);
	});
});

it('is bought of the clerk of a lift, whose fare is used and whose wages are found', () => {
	const pack = empty();
	pack.add('coin', 100);
	const g = game(pack);
	const shaft = { own: 0, bz: 0, i: 0, j: 0 };
	Object.assign(g.warren, { shaft });
	const figure = () => {
		const [all, spine] = [new Object3D(), new Bone()];
		const names = ['neck_01', 'head'].map((name) => Object.assign(new Bone(), { name }));
		spine.add(names[0].add(names[1]));
		return all.add(Object.assign(new Mesh(), { name: 'body' }), spine);
	};
	Object.assign(g, { figures: { copy: figure, clip: () => ({ name: 'idle', tracks: [], duration: 1, blendMode: 2500, uuid: 'idle' }), shapes: { skeleton: {} } }, stuff: surface({ map: new Texture() }), owed: 9 });
	const [at, seat] = [wicketOf(stationOf(shaft as never, 0)), seatOf(stationOf(shaft as never, 0))];
	Object.assign(g.feet, { x: at.x, z: at.z - 1 });
	g.me.yaw = Math.atan2(g.feet.x - at.x, g.feet.z - at.z);
	expect(seat.z).toBeGreaterThan(at.z);
	const run = clerk(g);
	const told = counts(pack);
	const says = (n: number) => {
		g.desk.answers = n;
		run(DT, 0);
		return told();
	};
	g.desk.asks = true;
	run(DT, 0);
	expect(says(1)).toEqual([['used', '', { coin: -5 }, {}]]);
	const [n, ref] = Object.entries(SELLS)[0];
	expect(says(Number(n))).toEqual([['bought', CLERK, { coin: -cost(ref), [ref]: 1 }, {}]]);
	expect(says(4)).toEqual([['found', '', { coin: 9 }, {}]]);
	expect(kind(ref)).toBeDefined();
});
