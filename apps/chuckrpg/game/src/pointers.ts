import { file } from './files';
import { FINE } from './screens';

/** What the pointer shows it would do, in the order of the frames of bake/pointers.aseprite. */
export const POINTERS = ['normal', 'click', 'take', 'trade', 'equip', 'use', 'look', 'no', 'body'] as const;
export type Pointer = (typeof POINTERS)[number];

/** One frame on the sheet: the gauntlet in its first `HAND` dots, and a badge beside that. */
export const FRAME = { w: 40, h: 32 };
const HAND = 32;
/** The dot of a frame that points. */
const TIP = 1;
/** How far a pointer reaches right of and below what it points at, in the picture's pixels. */
export const REACH = { x: FRAME.w / FINE, y: FRAME.h / FINE };

let picture: HTMLImageElement | null = null;
/** The sheet, or null until it has come. */
export function pointers(): HTMLImageElement | null {
	if (!picture) {
		picture = new Image();
		picture.src = file('textures/pointers.png');
	}
	return picture.complete && picture.naturalWidth ? picture : null;
}

/** Draws one pointing at `x`, `y`, a dot of it to a dot of the canvas. */
export function pointing(g: CanvasRenderingContext2D, of: Pointer, x: number, y: number): void {
	const from = pointers();
	if (from) g.drawImage(from, POINTERS.indexOf(of) * FRAME.w, 0, FRAME.w, FRAME.h, x - TIP / FINE, y - TIP / FINE, FRAME.w / FINE, FRAME.h / FINE);
}

const styles = new Map<Pointer, string>();
/** One with no badge as the browser's own, for where the mouse is free. */
export function cursor(of: 'normal' | 'click'): string {
	const had = styles.get(of);
	if (had) return had;
	const plain = of === 'click' ? 'pointer' : 'default';
	const from = pointers();
	if (!from) return plain;
	const canvas = document.createElement('canvas');
	[canvas.width, canvas.height] = [HAND, FRAME.h];
	canvas.getContext('2d')!.drawImage(from, -POINTERS.indexOf(of) * FRAME.w, 0);
	const made = `url(${canvas.toDataURL()}) ${TIP} ${TIP}, ${plain}`;
	styles.set(of, made);
	return made;
}
