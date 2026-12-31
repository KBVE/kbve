import { describe, expect, it } from 'vitest';
import { Pack } from './pack';
import { FOLK } from './folk';
import { PURSE, buy, price, sell, shopOf, stock, type Keeper, offered } from './shop';

const outfitter = shopOf('hamlet-outfitter');

const purse = (coin: number) => {
	const pack = new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } });
	if (coin) pack.add('coin', coin);
	return pack;
};

describe('the outfitter', () => {
	it('sells what npcdb lists, at itemdb prices, one of each laid out', () => {
		const refs = outfitter.wares.map((w) => w.ref);
		expect(refs).toContain('leather-gloves');
		expect(refs).toContain('ranger-hood');
		expect(refs.every((w) => price(w) > 0)).toBe(true);
		const table = stock(outfitter);
		expect(table.grid.placed.map((l) => l.item.item_ref).sort()).toEqual(refs.sort());
	});

	it('is one of those who sell, and every shop of the valley lays all it has on its table', () => {
		const keepers = FOLK.filter((v) => v.sells).map((v) => v.row as Keeper);
		expect([...new Set(keepers)].sort()).toEqual(['hamlet-outfitter', 'innkeeper', 'smith']);
		for (const row of keepers) {
			const shop = shopOf(row);
			expect(shop.wares.length).toBeGreaterThan(0);
			expect(stock(shop).grid.placed.length).toBe(shop.wares.length);
		}
		expect(shopOf('smith').buys).toContain('chain-mail');
	});

	it('takes the price and gives the thing, or neither when the coin is short', () => {
		const table = stock(outfitter);
		const gloves = table.grid.placed.find((l) => l.item.item_ref === 'leather-gloves')!;
		const rich = purse(PURSE);
		buy(rich, gloves);
		expect([rich.count('leather-gloves'), rich.count('coin')]).toEqual([1, PURSE - price('leather-gloves')]);
		const poor = purse(price('leather-gloves') - 1);
		buy(poor, gloves);
		expect([poor.count('leather-gloves'), poor.count('coin')]).toEqual([0, price('leather-gloves') - 1]);
	});

	it('has something paid for all that is bought but a single arrow or grub', () => {
		for (const keeper of ['smith', 'innkeeper', 'hamlet-outfitter'] as const) for (const ref of shopOf(keeper).buys) if (ref !== 'arrow' && ref !== 'grubs') expect(offered(shopOf(keeper), ref), ref).toBeGreaterThan(0);
	});

	it('buys back only what she sells, at half', () => {
		const pack = purse(0);
		expect(sell(outfitter, pack, { item_ref: 'ranger-hood', count: 1, wear: 0, tier: 0 }).sold).toBe(true);
		expect(pack.count('coin')).toBe(Math.floor(price('ranger-hood') / 2));
		expect(sell(shopOf('smith'), pack, { item_ref: 'wolf-pelt', count: 1, wear: 0, tier: 0 }).sold).toBe(false);
	});

	it('pays for loot its own selling price, or half what it costs, for all of a pile at once', () => {
		const pack = purse(0);
		sell(outfitter, pack, { item_ref: 'wolf-pelt', count: 3, wear: 0, tier: 0 });
		expect(pack.count('coin')).toBe(3 * Math.floor(price('wolf-pelt') / 2));
		sell(shopOf('smith'), pack, { item_ref: 'iron-ore', count: 2, wear: 0, tier: 0 });
		expect(pack.count('coin')).toBe(3 * Math.floor(price('wolf-pelt') / 2) + 2 * 12);
	});

	it('sells the kite shield at the smith', () => {
		const table = stock(shopOf('smith'));
		expect(table.count('kite-shield')).toBe(1);
		expect(price('kite-shield')).toBe(55);
	});

	it('sells arrows by the ten', () => {
		const table = stock(shopOf('smith'));
		const arrows = table.grid.placed.find((l) => l.item.item_ref === 'arrow')!;
		expect(arrows.item.count).toBe(10);
		const pack = purse(50);
		buy(pack, arrows);
		expect([pack.count('arrow'), pack.count('coin')]).toEqual([10, 50 - 10 * price('arrow')]);
	});
});
