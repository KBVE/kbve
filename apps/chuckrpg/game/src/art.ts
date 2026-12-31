import { file } from './files';
import type { Ref } from './pack';
import { itemdb } from './rows';

/** In the order bake/items.mjs lays them on public/textures/items.png, `ACROSS` to a row, the long ones last. */
export const DRAWN = Object.keys(itemdb) as Ref[];
/** A picture's side, in pixels. */
export const TILE = 64;
export const ACROSS = 16;
/** How many dots of a long picture there are to a cell. */
export const DOTS = 32;
/** One cell by more, whose square picture would be too small: it has one in the shape of its cells, `<img>.pack.png`, at a dot to a pixel. */
export const isLong = (ref: Ref): boolean => {
	const { width = 1, height = 1 } = (itemdb[ref] as { grid?: { width: number; height: number } }).grid ?? {};
	return width !== height && Math.min(width, height) === 1;
};
const [SQUARE, LONG] = [DRAWN.filter((ref) => !isLong(ref)), DRAWN.filter(isLong)];
/** How high a row of long pictures is on the sheet, under all the square ones. */
export const LANK = 96;
/** Where a picture begins on the sheet. */
export const tile = (ref: Ref): [x: number, y: number] => {
	const [of, high, top] = isLong(ref) ? [LONG, LANK, Math.ceil(SQUARE.length / ACROSS) * TILE] : [SQUARE, TILE, 0];
	const at = of.indexOf(ref);
	return [(at % ACROSS) * TILE, top + Math.floor(at / ACROSS) * high];
};

let picture: HTMLImageElement | null = null;
/** Calls back once the sheet has come, or at once if it has. */
export const onceDrawn = (then: () => void): void => void (sheet() ? then() : picture!.addEventListener('load', then, { once: true }));
/** The sheet, or null until it has come. */
export function sheet(): HTMLImageElement | null {
	if (!picture) {
		picture = new Image();
		picture.src = file('textures/items.png');
	}
	return picture.complete && picture.naturalWidth ? picture : null;
}
