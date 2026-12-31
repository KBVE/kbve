import type { Screen } from './screens';
import { words, type Word } from './words';

/** Whose work is in the game, in short: what it is, who made it and under what licence. public/CREDITS.txt has the whole of it, links and all. */
export const CREDITS: readonly { what: Word; who: string; licence: string }[] = [
	{ what: 'credits.skeleton', who: 'CreativeMachine', licence: 'CC BY 4.0, changed' },
	{ what: 'credits.triceratops', who: 'Zacxophone, from a Smithsonian scan', licence: 'CC0' },
	{ what: 'credits.bee', who: 'sikoro', licence: 'CC BY 4.0, changed' },
	{ what: 'credits.robin', who: 'Nestaeric', licence: 'CC BY 4.0, changed' },
	{ what: 'credits.lobster', who: 'Ant Gregory', licence: 'CC BY 4.0, changed' },
	{ what: 'credits.apples', who: 'Trace of Humanity', licence: 'CC BY 4.0, changed' },
	{ what: 'credits.horse', who: "Moore's RPG Template", licence: 'Fab, changed' },
	{ what: 'credits.houses', who: "Moore's RPG Template", licence: 'Fab, changed' },
	{ what: 'credits.flowers', who: 'Stylescape and Wildlands', licence: 'Fab, changed' },
	{ what: 'credits.armour', who: "Moore's RPG Template", licence: 'Fab, changed' },
	{ what: 'credits.hair', who: 'Epic Games, MetaHuman Creator', licence: 'changed' },
	{ what: 'credits.books', who: 'FrodoUndead', licence: 'CC BY 4.0, changed' },
	{ what: 'credits.bottles', who: 'FrodoUndead', licence: 'CC BY 4.0, changed' },
	{ what: 'credits.moves', who: 'Quaternius', licence: 'CC0' },
	{ what: 'credits.rolls', who: 'Epic Games', licence: 'Fab, changed' },
	{ what: 'credits.fire', who: 'after Dari0us, gennai and Binbun', licence: 'MIT, CC0' },
	{ what: 'credits.stone', who: 'ambientCG', licence: 'CC0' },
	{ what: 'credits.bark', who: 'Poly Haven', licence: 'CC0' },
	{ what: 'credits.letters', who: 'TakWolf, Burpy Fresh, Pix3M, Noto', licence: 'OFL, CC BY' },
	{ what: 'credits.pointer', who: 'itmars, after yd', licence: 'CC0, changed' },
	{ what: 'credits.photos', who: 'photographers on Unsplash', licence: 'Unsplash License' },
	{ what: 'credits.paintings', who: 'The Met and four other museums', licence: 'from Unsplash' },
];

/** `back` is what going back from it does. */
export const credits = (back = 'settings'): Screen => ({
	heading: words('screens.credits'),
	lines: CREDITS.map(({ what, who, licence }) => ({ name: words(what), by: `${who} · ${licence}` })),
	note: words('credits.links'),
	rows: [{ does: back, name: words('screens.back') }],
	back,
});
