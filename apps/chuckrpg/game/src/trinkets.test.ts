import { describe, expect, test } from 'vitest';
import { kind } from './pack';
import { plain, SETS, trinket } from './trinkets';
import { isWord } from './words';

describe('trinkets', () => {
	test('a name loses its kit and its variant', () => {
		expect(['SM_Apple_A', 'SM_Apple_01', 'SM_Cabbage', 'SM_MH_Firewood_A1', 'SM_MH_Chest_DrawerA', 'SM_VLH_Tapestry_A', 'SM_Pile_Of_Straw_D'].map(plain)).toEqual(['apple', 'apple', 'cabbage', 'firewood', 'chest_drawer', 'tapestry', 'pile_of_straw']);
	});

	test('food is taken as itself', () => {
		expect(trinket('SM_Apple_A')).toEqual({ word: 'things.apple', ref: 'apple', holds: false });
		expect(trinket('SM_Roast_Chicken_A').ref).toBe('cooked-chicken');
		expect(trinket('SM_Herring_A').ref).toBe('herring');
	});

	test('bowls, baskets, buckets and plates hold things, and what is put in them is drawn as what it was', () => {
		expect(['SM_Bowl_A', 'SM_MH_Basket_A', 'SM_Bucket_A', 'SM_Plate_B'].map((n) => trinket(n).holds)).toEqual([true, true, true, true]);
		expect(trinket('SM_Cup_A').holds).toBe(false);
		expect(SETS).toEqual({ apple: 'apple', 'green-apple': 'green_apple', 'golden-apple': 'golden_apple', 'blue-apple': 'blue_apple', cabbage: 'cabbage', carrot: 'carrot', herring: 'herring', pear: 'pear', 'cooked-chicken': 'roast_chicken' });
	});

	test('what is only to be looked at has a name and cannot be taken', () => {
		expect(trinket('SM_Candle_Holder_A')).toEqual({ word: 'things.candlestick', ref: null, holds: false });
		expect(trinket('SM_Hammer_Cross_Pein_A').word).toBe(trinket('SM_Hammer_Ball_Pein_A').word);
	});

	test('a thing not known of is something, and cannot be taken', () => {
		expect(trinket('SM_Gizmo_B')).toEqual({ word: 'things.unknown', ref: null, holds: false });
		expect(trinket('')).toEqual({ word: 'things.unknown', ref: null, holds: false });
	});

	test('every name in the bake is worded, and what can be taken is in the itemdb', () => {
		const baked = 'Anvil_A Apple_A Bending_Fork_A Book_A Bottle_A Bottle_B Bottle_C Bowl_A Bowl_B Broom_A Bucket_A Cabbage Candle_A Candle_B Candle_Holder_A Carrot Chandelier_A Chisel_A Cup_A Cup_B Cup_C Forge_A Fork_A Hammer_Ball_Pein_A Hammer_Cross_Pein_A Herring_A Knife_A Lantern_A MH_Basket_A MH_Bookshelf_A MH_Bookshelf_B MH_Chest_DrawerA MH_Cooking_Frame_A MH_Cooking_Frame_B MH_Cooking_Hook_A MH_Cooking_Skewer_A MH_Fireplace_Piece_A MH_Firewood_A1 MH_Hearth_A Oseberg_Tapestry_A Pear_A Pile_Of_Straw_D Pint_Mug_A Plate_A Plate_B Punch_A Roast_Chicken_A Shelf_B Spoon_A The_Unicorn_in_Captivity_Tapestry Tongs_Mandrel_Jaw_A Tongs_Wolf_Jaw_A VLH_Tapestry_A';
		for (const name of baked.split(' ').map((n) => `SM_${n}`)) {
			const { word, ref } = trinket(name);
			expect(word, name).not.toBe('things.unknown');
			expect(isWord(word), name).toBe(true);
			if (ref) expect(kind(ref), name).toBeDefined();
		}
	});
});
