import type { Rect } from './screens';

/** The frame about a window: how far out it goes, and its shades from the outside in, where the light falls and where it does not. */
export const EDGE = 5;
const INK = '#0b0705';
export const SHADES: readonly [lit: string, dim: string][] = [[INK, INK], ['#e6c680', '#6e5026'], ['#b08a4a', '#9a7a42'], ['#6e5026', '#d2ad66'], [INK, INK]];

/** What is set on each corner, and on the middle of the top and the foot, dot by dot. */
const INKS: Record<string, string> = { k: INK, d: '#6e5026', b: '#9a7a42', l: '#d2ad66', h: '#f6e2a8', r: '#7a1418', R: '#c42c2c', w: '#ff9a84' };
export const CORNER = ['..kkkkkkk..', '.klllllldk.', 'klhbbbbbldk', 'klbkkkkkbdk', 'klbkwRrkbdk', 'klbkRRrkbdk', 'klbkrrrkbdk', 'klbkkkkkbdk', 'kldbbbbbbdk', '.kdddddddk.', '..kkkkkkk..'];
export const BOSS = ['....kkkkkkk....', '..kkllllllbkk..', 'kklhbbkwkbbldkk', 'kldbbkRRrkbbddk', 'kkddbbkrkbbddkk', '..kkddddddbkk..', '....kkkkkkk....'];

type Box = (x: number, y: number, w: number, h: number, colour: string) => void;

export function set(art: readonly string[], x: number, y: number, box: Box): void {
	art.forEach((row, dy) => [...row.matchAll(/([a-zA-Z])\1*/g)].forEach(({ 0: run, 1: c, index }) => box(x + index, y + dy, run.length, 1, INKS[c])));
}

/** A window's frame about its ground. */
export function framed({ x, y, w, h }: Rect, ground: string, box: Box): void {
	SHADES.forEach(([lit, dim], i) => {
		const out = EDGE - i;
		box(x - out, y - out, w + out * 2, h + out * 2, dim);
		box(x - out, y - out, w + out * 2 - 1, 1, lit);
		box(x - out, y - out, 1, h + out * 2 - 1, lit);
	});
	box(x, y, w, h, ground);
	const [far, low] = [x + w + EDGE - CORNER.length + 2, y + h + EDGE - CORNER.length + 2];
	for (const cx of [x - EDGE - 2, far]) for (const cy of [y - EDGE - 2, low]) set(CORNER, cx, cy, box);
	if (w < 200) return;
	const middle = Math.round(x + w / 2 - BOSS[0].length / 2);
	for (const by of [y - EDGE - 1, y + h - 1]) set(BOSS, middle, by, box);
}

/** A line under a heading, with a stud in its middle. */
export function rule(x: number, y: number, w: number, box: Box): void {
	box(x, y, w, 1, '#6e5026');
	box(x, y + 1, w, 1, INK);
	const m = Math.round(x + w / 2);
	for (let i = -2; i <= 2; i++) box(m - 2 + Math.abs(i), y + i, 5 - Math.abs(i) * 2, 1, i < 0 ? '#e6c680' : '#9a7a42');
}

/** Where a window is shut by a click. */
export const shutter = ({ x, y, w }: Rect): Rect => ({ x: x + w - 21, y: y + 5, w: 15, h: 15 });
export const inside = (r: Rect, x: number, y: number): boolean => x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h;

export function cross({ x, y, w, h }: Rect, lit: boolean, box: Box): void {
	box(x, y, w, h, INK);
	box(x + 1, y + 1, w - 2, h - 2, lit ? '#e6c680' : '#9a7a42');
	box(x + 2, y + 2, w - 3, h - 3, '#4a3218');
	box(x + 2, y + 2, w - 4, h - 4, lit ? '#9c2420' : '#4a1614');
	for (let i = 0; i < 7; i++) for (const at of [i, 6 - i]) box(x + 4 + at, y + 4 + i, 1, 1, lit ? '#fff0c8' : '#d2ad66');
}
