import { inside } from './frame';
import type { Rect } from './screens';
import { long } from './letters';
import { DIM, LIT, type Face } from './ui';
import { words, type Word } from './words';

/** The pages there are of the player's own: in what order they stand, and the key that opens each. */
export const TABS = [
	{ tab: 'pack', key: 'I', name: 'pack.pack' },
	{ tab: 'spells', key: 'B', name: 'book.spells' },
	{ tab: 'skills', key: 'K', name: 'book.skills' },
	{ tab: 'sheet', key: 'L', name: 'book.sheet' },
	{ tab: 'map', key: 'M', name: 'book.map' },
] as const satisfies readonly { tab: string; key: string; name: Word }[];
export type Tab = (typeof TABS)[number]['tab'];
/** Those that are pages of the book. */
export type Leaf = Exclude<Tab, 'pack' | 'map'>;
export const isLeaf = (tab: Tab): tab is Leaf => tab !== 'pack' && tab !== 'map';
/** The page a key opens. */
export const keyed = (code: string): Tab | undefined => TABS.find((t) => code === `Key${t.key}`)?.tab;
/** The page beside one, the way a key goes, or null if it goes nowhere. */
export function beside(tab: Tab, code: string): Tab | null {
	const by = /^(ArrowLeft|KeyA)$/.test(code) ? -1 : /^(ArrowRight|KeyD)$/.test(code) ? 1 : 0;
	return by ? TABS[(TABS.findIndex((t) => t.tab === tab) + by + TABS.length) % TABS.length].tab : null;
}

const [TALL, PAD, GAP, WIDE] = [20, 12, 6, 170];
/** How much of a window's top they take. */
export const STRIP = 7 + TALL;

/** Where they are along the top of a window, clear of what shuts it. */
export function strip({ x, y, w }: Rect): Record<Tab, Rect> {
	const each = Math.min(WIDE, Math.floor((w - PAD * 2 - 14 - GAP * TABS.length) / TABS.length));
	return Object.fromEntries(TABS.map(({ tab }, i) => [tab, { x: x + PAD + i * (each + GAP), y: y + 7, w: each, h: TALL }])) as Record<Tab, Rect>;
}
export const tabAt = (at: Record<Tab, Rect>, x: number, y: number): Tab | undefined => TABS.find(({ tab }) => inside(at[tab], x, y))?.tab;

/** Draws them, their names all as large as the longest allows; where there is no room, without their keys. */
export function tabbed(face: Face, at: Record<Tab, Rect>, on: Tab, pointed: Tab | null): void {
	const room = at.pack.w - 8;
	const widest = (size: number, keys: boolean) => Math.max(...TABS.map(({ key, name }) => long(words(name), size) + (keys ? long(key, 12) + 5 : 0)));
	const keys = widest(10, true) <= room;
	let size = 15;
	while (size > 8 && widest(size, keys) > room) size--;
	for (const { tab, key, name } of TABS) {
		const { x, y, w, h } = at[tab];
		const here = tab === on;
		if (here || tab === pointed) face.box(x, y, w, h, '#2c2018');
		face.box(x, y + h, w, 1, here ? LIT : '#3a2c20');
		face.say(words(name), x + 4 + (keys ? face.say(key, x + 4, y + 15, 12, LIT) + 5 : 0), y + 15, size, here ? LIT : DIM);
	}
}
