import { isSigil } from './sigil';
import { craftOf } from './jewels';
import { action, actions } from './skill';
import { lasting, purges } from './boons';
import { recipes } from './smithing';
import { describe, expect, it } from 'vitest';
import { turn, under, type Grid } from './grid';
import { SLOTS } from './menu';
import { ARROW, BROKEN, CARRIED, PHOTO, PORTRAIT, Pack, ROWS, feeds, heals, kind, size, slot, type Ref } from './pack';
import { itemdb } from './rows';
import { SILK } from './cobweb';
import { SKINNED } from './belongings';
import { isKite } from './kite';
import { LETTER } from './ciphers';
import { FARMED } from './farming';
import { PICKED } from './foraging';
import { TANNED } from './hide';
import { BUILT } from './woodwork';
import { KEY, PICKS } from './lock';
import { TOKEN } from './bounty';
import { MINED } from './vein';
import { DEED, TACK } from './saddle';

const laid = (p: Pack, ref: Ref) => p.grid.placed.find((l) => l.item.item_ref === ref)!;
const REFS = Object.keys(itemdb) as Ref[];
/** Nothing overlaps or hangs off the edge. */
const sound = (g: Grid) =>
	g.placed.every((l) => {
		const [w, h] = turn(size(l.item.item_ref), l.turned);
		return l.x >= 0 && l.y >= 0 && l.x + w <= g.width && l.y + h <= g.height && under(g, size, l.x, l.y, [w, h]).length === 1;
	});

describe('the pack', () => {
	it('piles things as high as their rows let it, and counts across piles', () => {
		const p = new Pack();
		p.add('potion', 7);
		p.add('potion', 4);
		expect(p.grid.placed.map((l) => l.item.count).sort()).toEqual([1, 5, 5]);
		expect(p.count('potion')).toBe(11);
		for (let i = 0; i < 11; i++) expect(p.take('potion')).toBe(true);
		expect([p.take('potion'), p.grid.placed.length]).toEqual([false, 0]);
	});

	it('takes no more than it has room for, and says how many are left', () => {
		const p = new Pack();
		expect(p.add('chain-mail', 12)).toBe(2);
		expect([p.grid.placed.length, sound(p.grid), p.add('coin', 3)]).toEqual([10, true, 3]);
		expect(p.news.length).toBe(1);
	});

	it('never overlaps whatever is done to it, and loses nothing', () => {
		let seed = 7;
		const roll = (n: number) => (seed = (seed * 16807) % 2147483647) % n;
		const p = new Pack();
		const had: Record<string, number> = { 'iron-sword': 1 };
		for (let i = 0; i < 4000; i++) {
			const does = roll(8);
			const ref = REFS[roll(REFS.length)];
			if (does === 0) {
				if (!p.add(ref)) had[ref] = (had[ref] ?? 0) + 1;
			}
			else if (does < 5) p.click(roll(1000) / 100, roll(600) / 100);
			else if (does === 5) p.turn();
			else if (does === 6) p.clickWorn(Object.keys(SLOTS)[roll(5)]);
			else if (roll(4) === 0) p.tidy();
			else if (p.grid.placed.length && !p.hand) p.wear(p.grid.placed[roll(p.grid.placed.length)]);
			if (!sound(p.grid)) throw new Error(`overlaps after ${i}`);
		}
		p.shut();
		const now: Record<string, number> = {};
		for (const i of [...p.grid.placed.map((l) => l.item), ...Object.values(p.worn.by_slot)]) now[i.item_ref] = (now[i.item_ref] ?? 0) + i.count;
		for (const t of p.thrown) now[t.ref] = (now[t.ref] ?? 0) + t.count;
		expect(now).toEqual(had);
		expect(slot(p.worn.by_slot.main_hand.item_ref)).toBe('main_hand');
	});

	it('swaps what is put down on one thing, piles like on like, and refuses two', () => {
		const p = new Pack();
		p.add('leather-vest');
		p.add('potion', 3);
		p.add('bandage');
		const at = laid(p, 'leather-vest');
		p.click(at.x + 0.5, at.y + 0.5);
		expect(p.hand?.item.item_ref).toBe('leather-vest');
		const [a, b] = [laid(p, 'potion'), laid(p, 'bandage')];
		expect([a.x, a.y, b.x, b.y]).toEqual([0, 3, 0, 4]);
		expect(p.landing(1, 4.5)!.does).toBe('blocked');
		p.click(1, 4.5);
		expect(p.hand?.item.item_ref).toBe('leather-vest');
		expect(p.landing(1, 2.5)!.does).toBe('swaps');
		p.click(1, 2.5);
		expect([p.hand?.item.item_ref, laid(p, 'leather-vest').y]).toEqual(['potion', 1]);
		p.click(9.5, 5.5);
		p.add('potion', 1);
		expect([p.hand, laid(p, 'potion').item.count]).toEqual([null, 4]);
	});

	it('wears one thing in each place, and the sword only leaves the hand for another', () => {
		const p = new Pack();
		p.add('leather-vest');
		p.add('chain-mail');
		p.add('crystal-sword');
		expect(p.soften(5)).toBe(5);
		p.wear(laid(p, 'leather-vest'));
		p.wear(laid(p, 'chain-mail'));
		expect([p.total('armor'), p.total('health'), p.soften(5)]).toEqual([4, 5, 3]);
		p.clickWorn('main_hand');
		expect([p.hand, p.bare('main_hand'), p.edge]).toEqual([null, false, 1]);
		p.wear(laid(p, 'crystal-sword'));
		expect([p.sword, p.edge > 1.2, !!laid(p, 'iron-sword')]).toEqual(['crystal-sword', true, true]);
		expect([p.bare('chest'), p.total('armor')]).toEqual([true, 0]);
	});
});

describe('the left hand, the neck and the rings', () => {
	const bare = (...refs: Ref[]) => {
		const p = new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } });
		for (const ref of refs) p.add(ref);
		return p;
	};

	it('has a shield or a kite in the left hand, and the other goes back in the pack', () => {
		const p = bare('iron-shield', 'red-kite');
		p.wear(laid(p, 'iron-shield'));
		expect([p.shield, p.kite]).toEqual(['iron-shield', null]);
		p.wear(laid(p, 'red-kite'));
		expect([p.shield, p.kite, p.count('iron-shield'), p.total('armor')]).toEqual([null, 'red-kite', 1, 0]);
		expect([p.bare('off_hand'), p.kite, p.count('red-kite')]).toEqual([true, null, 1]);
	});

	it('takes a ring on each hand before it changes one, and both count', () => {
		const p = bare('iron-band', 'iron-band', 'silver-ring');
		const on = () => [p.worn.by_slot.ring?.item_ref, p.worn.by_slot.ring_2?.item_ref];
		p.wear(laid(p, 'iron-band'));
		p.wear(laid(p, 'iron-band'));
		expect([on(), p.total('armor')]).toEqual([['iron-band', 'iron-band'], 2]);
		p.wear(laid(p, 'silver-ring'));
		expect([on(), p.count('iron-band'), p.total('health')]).toEqual([['silver-ring', 'iron-band'], 1, 4]);
	});

	it('puts a ring by hand on whichever hand is pressed, and nowhere else', () => {
		const p = bare('sapphire-ring', 'amber-pendant');
		const take = (ref: Ref) => p.click(laid(p, ref).x + 0.5, laid(p, ref).y + 0.5);
		take('sapphire-ring');
		p.clickWorn('neck');
		expect(p.hand?.item.item_ref).toBe('sapphire-ring');
		p.clickWorn('ring_2');
		expect([p.hand, p.worn.by_slot.ring, p.total('mana')]).toEqual([null, undefined, 12]);
		take('amber-pendant');
		p.clickWorn('neck');
		expect([p.worn.by_slot.neck.item_ref, p.total('mana'), p.total('health')]).toEqual(['amber-pendant', 20, 2]);
	});
});

/** What a smith works, or makes. */
const WROUGHT = new Set([...recipes('forge'), ...recipes('anvil'), ...actions('smithing').filter(craftOf)].flatMap((a) => [...a.inputs!, ...a.outputs!].map((i) => i.item_ref as Ref)));

/** What enchanting and engineering are done with, and what is scraped. */
const WORKED = new Set<string>([...actions('enchanting'), ...actions('engineering'), action('mining', 'scrape-moss')].flatMap((a) => (a.inputs ?? []).map((i) => i.item_ref)).concat('stone-block'));

/** What only goes into cooking or a brew. */
const LARDER: readonly string[] = ['flour', 'grubs'];

/** What the woods and the water give. */
const GATHERED = new Set([...actions('woodcutting'), ...actions('fishing')].flatMap((a) => (a.outputs ?? []).map((o) => o.item_ref)));

describe('the rows', () => {
	it('all do something, are money or can be looked at, have a place to be worn in, and a picture', () => {
		for (const ref of REFS) {
			const to = slot(ref);
			expect(ref === 'coin' || ref === PHOTO || ref === PORTRAIT || ref === DEED || ref === SILK || ref === 'wool' || WROUGHT.has(ref) || LARDER.includes(ref) || purges(ref) || lasting(ref).length > 0 || GATHERED.has(ref) || SKINNED.includes(ref) || MINED.has(ref) || PICKED.has(ref) || FARMED.has(ref) || TANNED.has(ref) || BUILT.has(ref) || ref === KEY || ref === TOKEN || ref === LETTER || PICKS.some((p) => p.ref === ref) || Object.values(TACK).some((r) => (r as readonly string[]).includes(ref)) || ref === ARROW || ref === BROKEN || heals(ref) > 0 || feeds(ref) > 0 || isKite(ref) || WORKED.has(ref) || isSigil(ref) || !!kind(ref).spell || !!to, ref).toBe(true);
			const [w, h] = size(ref);
			if (to) expect(SLOTS[to]?.[2] >= w && SLOTS[to]?.[3] >= h, `${ref} in ${to}`).toBe(true);
			expect(kind(ref).name.length).toBeGreaterThan(2);
			expect(itemdb[ref], ref).toHaveProperty('img');
		}
	});
	it('pays in full or not at all', () => {
		const p = new Pack();
		p.add('coin', 25);
		expect([p.pay(26), p.count('coin'), p.pay(20), p.count('coin')]).toEqual([false, 25, true, 5]);
	});
});

const MORE = 2;

function worn(): Pack {
	const pack = new Pack();
	pack.add('pack');
	pack.wear(pack.grid.placed[0]);
	return pack;
}

/** Fills the grid with what does not pile. Returns how many went in. */
function fill(pack: Pack): number {
	let n = 0;
	while (!pack.add('iron-sword')) n++;
	return n;
}

describe('a pack on the back', () => {
	it('adds rows while it is worn, and takes them with it', () => {
		const pack = worn();
		expect(pack.worn.by_slot[CARRIED].item_ref).toBe('pack');
		expect(pack.grid.height).toBe(ROWS + MORE);
		expect(pack.bare(CARRIED)).toBe(true);
		expect(pack.grid.height).toBe(ROWS);
		expect(pack.count('pack')).toBe(1);
	});

	it('is as large after a save, however often, and grows a save from before it added any', () => {
		let pack = worn();
		for (let i = 0; i < 3; i++) pack = new Pack(structuredClone(pack.kept));
		expect(pack.grid.height).toBe(ROWS + MORE);
		const old = structuredClone(pack.kept);
		old.grids.pack.height = ROWS;
		const again = new Pack(old);
		expect(again.grid.height).toBe(ROWS + MORE);
		again.clickWorn(CARRIED);
		expect(again.grid.height).toBe(ROWS);
	});

	it('moves what lies in its rows up when there is room', () => {
		const pack = worn();
		pack.add('coin');
		pack.grid.placed[0].y = ROWS + 1;
		pack.clickWorn(CARRIED);
		expect(pack.hand?.item.item_ref).toBe('pack');
		expect(pack.count('coin')).toBe(1);
		expect(sound(pack.grid)).toBe(true);
	});

	it('stays on, and says so, when what is in it would not fit', () => {
		const pack = worn();
		const all = fill(pack);
		pack.news.length = 0;
		pack.clickWorn(CARRIED);
		expect(pack.hand).toBeNull();
		expect(pack.bare(CARRIED)).toBe(false);
		expect(pack.worn.by_slot[CARRIED].item_ref).toBe('pack');
		expect([pack.grid.height, pack.count('iron-sword')]).toEqual([ROWS + MORE, all]);
		expect(pack.news[0]).toContain('Pack');
	});

	it('throws down what has no room when it comes apart, and loses nothing', () => {
		const pack = worn();
		const all = fill(pack);
		expect(pack.tire(CARRIED, 1e6)).toBe('pack');
		expect(pack.grid.height).toBe(ROWS);
		expect(sound(pack.grid)).toBe(true);
		expect(pack.thrown.length).toBeGreaterThan(0);
		expect(pack.count('iron-sword') + pack.thrown.length).toBe(all);
	});
});
