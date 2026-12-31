import type { Ref } from './pack';
import type { Word } from './words';

/** What a small thing in a house is called, what it becomes in the pack, if it can be taken, and whether things can be put in it. */
export interface Trinket {
	word: Word;
	ref: Ref | null;
	holds: boolean;
}

const TRINKETS: Record<string, { word: Word; ref?: Ref; holds?: true }> = {
	anvil: { word: 'things.anvil' },
	apple: { word: 'things.apple', ref: 'apple' },
	basket: { word: 'things.basket', holds: true },
	bending_fork: { word: 'things.bending_fork' },
	book: { word: 'things.book' },
	bookshelf: { word: 'things.bookshelf' },
	bottle: { word: 'things.bottle' },
	bowl: { word: 'things.bowl', holds: true },
	broom: { word: 'things.broom' },
	bucket: { word: 'things.bucket', holds: true },
	cabbage: { word: 'things.cabbage', ref: 'cabbage' },
	candle: { word: 'things.candle' },
	candle_holder: { word: 'things.candlestick' },
	carrot: { word: 'things.carrot', ref: 'carrot' },
	chandelier: { word: 'things.chandelier' },
	chest_drawer: { word: 'things.chest_of_drawers' },
	chisel: { word: 'things.chisel' },
	cooking_frame: { word: 'things.spit' },
	cooking_hook: { word: 'things.pot_hook' },
	cooking_skewer: { word: 'things.skewer' },
	cup: { word: 'things.cup' },
	fireplace_piece: { word: 'things.fireplace' },
	firewood: { word: 'things.firewood' },
	blue_apple: { word: 'things.blue_apple', ref: 'blue-apple' },
	golden_apple: { word: 'things.golden_apple', ref: 'golden-apple' },
	green_apple: { word: 'things.green_apple', ref: 'green-apple' },
	forge: { word: 'things.forge' },
	fork: { word: 'things.fork' },
	hammer_ball_pein: { word: 'things.hammer' },
	hammer_cross_pein: { word: 'things.hammer' },
	hearth: { word: 'things.hearth' },
	herring: { word: 'things.herring', ref: 'herring' },
	knife: { word: 'things.knife' },
	lantern: { word: 'things.lantern' },
	oseberg_tapestry: { word: 'things.tapestry' },
	pear: { word: 'things.pear', ref: 'pear' },
	pile_of_straw: { word: 'things.straw' },
	pint_mug: { word: 'things.tankard' },
	plate: { word: 'things.plate', holds: true },
	punch: { word: 'things.punch' },
	roast_chicken: { word: 'things.roast_chicken', ref: 'cooked-chicken' },
	shelf: { word: 'things.shelf' },
	spoon: { word: 'things.spoon' },
	tapestry: { word: 'things.tapestry' },
	the_unicorn_in_captivity_tapestry: { word: 'things.tapestry' },
	tongs_mandrel_jaw: { word: 'things.tongs' },
	tongs_wolf_jaw: { word: 'things.tongs' },
};

/** A mesh's name without its kit's prefixes and its variant: `SM_MH_Chest_DrawerA` is `chest_drawer`. */
export const plain = (name: string): string =>
	name
		.replace(/^SM_(?:(?:MH|VLH)_)?/, '')
		.replace(/(?:_(?:[A-Z]\d*|\d+)|(?<=[a-z])[A-Z]\d*)$/, '')
		.toLowerCase();

export function trinket(name: string): Trinket {
	const of = TRINKETS[plain(name)];
	return { word: of?.word ?? 'things.unknown', ref: of?.ref ?? null, holds: !!of?.holds };
}

/** What can be put back down as a thing of the houses, and the plain name of the thing it is drawn as. */
export const SETS: Partial<Record<Ref, string>> = Object.fromEntries(Object.entries(TRINKETS).flatMap(([name, { ref }]) => (ref ? [[ref, name]] : [])));
