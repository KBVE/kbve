import { known } from './account';
import type { Halt, Parts } from './roster';
import { words } from './words';
import { broken } from './lines';
/** One line of a screen: what choosing it does, what it says, and what else can be done with it. */
export interface Row {
	does: string;
	name: string;
	more?: string;
	/** What it is set to. */
	value?: string;
	side?: { does: string; name: string };
	/** Set on one that stands as a card beside the others like it, before all other lines. */
	card?: Card;
}

/** What a card shows: what is told on it, a line each, and what is worn, by its slot. */
export interface Card {
	tells: string[];
	worn: Record<string, string>;
}

/** What is shown while nobody is playing. */
export interface Screen {
	heading: string;
	note?: string;
	rows: Row[];
	/** Whether it has the keys there are to play with. */
	keys?: boolean;
	/** Lines only to be read, each of what it is and by whom. */
	lines?: { name: string; by: string }[];
	/** Whether it is the first there is. */
	home?: boolean;
	/** How much is done of what is waited for, 0 to 1. */
	share?: number;
	/** What going back from it does. */
	back?: string;
	/** A line small in the corner, below and to the right. */
	foot?: string;
}

export interface Rect {
	x: number;
	y: number;
	w: number;
	h: number;
}

const WIDE = 340;
const TALL = 40;
const LOW = 24;
const GAP = 6;
const SIDE = 58;
/** How large a card is, and what is at its foot. */
export const CARD = { w: 148, h: 216, foot: 24 };
/** How far apart keys are listed, how high the whole list is, and what is kept free over it, in pixels. */
export const KEY = 17;
const KEYS = 274;
const HEAD = 62;
/** How large a note is written, how far apart its lines are, and what is left free of them at both sides, in pixels. */
export const NOTE = { size: 12, high: 14, free: 10 };
/** How far apart lines to be read are, in pixels, and what is left under them. */
export const LINE = 12;
const UNDER = 10;

/** A note in the lines it takes in a picture so wide. */
export const noted = (note: string, width: number): string[] => broken(note, NOTE.size, width - 2 * NOTE.free);

/** Where everything on a screen goes in a picture so large. */
export function places(screen: Screen, width: number, height: number): { heading: number; keys: number; lines: number; rows: (Rect & { side: Rect | null })[] } {
	const cards = screen.rows.filter((r) => r.card).length;
	const highs = screen.rows.slice(cards).map((r) => (r.more === undefined ? LOW : TALL));
	const deck = cards ? CARD.h + GAP : 0;
	const reads = screen.lines?.length ? screen.lines.length * LINE + UNDER : 0;
	// The first screen's heading is larger, and takes more room above the rest.
	const rise = screen.home ? 22 : 0;
	const head = HEAD + (screen.note ? (noted(screen.note, width).length - 1) * NOTE.high : 0);
	const all = rise + head + (screen.keys ? KEYS : 0) + reads + deck + highs.reduce((a, h) => a + h + GAP, -GAP);
	const top = Math.max(0, Math.round((height - all) / 2));
	const x = Math.round((width - WIDE) / 2);
	let y = top + rise + head + (screen.keys ? KEYS : 0) + reads;
	const left = Math.round((width - cards * (CARD.w + GAP) + GAP) / 2);
	const dealt = screen.rows.slice(0, cards).map(({ side }, i) => {
		const card = { x: left + i * (CARD.w + GAP), y, w: CARD.w, h: CARD.h };
		return { ...card, side: side ? { ...card, y: y + CARD.h - CARD.foot, h: CARD.foot } : null };
	});
	y += deck;
	const rows = highs.map((h, i) => {
		const row = { x, y, w: WIDE, h, side: screen.rows[cards + i].side ? { x: x + WIDE - SIDE, y, w: SIDE, h } : null };
		y += h + GAP;
		return row;
	});
	return { heading: top + rise + 30, keys: top + rise + head, lines: top + rise + head, rows: [...dealt, ...rows] };
}

const inside = (r: Rect | null, x: number, y: number) => !!r && x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h;

/** A screen and the line of it that is picked, by keys or by the pointer. Each returns what has been chosen, if anything. */
export class Picker {
	on = 0;
	/** Whether it is what is at the side of the line. */
	side = false;
	/** The card that was left last. */
	private card = 0;

	constructor(public screen: Screen) {}

	show(screen: Screen, on = 0): void {
		[this.screen, this.on, this.side, this.card] = [screen, on, false, 0];
	}

	private chosen(): string {
		const row = this.screen.rows[this.on];
		return (this.side && row.side?.does) || row.does;
	}

	key(code: string): string | null {
		const { rows, back } = this.screen;
		const step = code === 'ArrowDown' || code === 'KeyS' ? 1 : code === 'ArrowUp' || code === 'KeyW' ? -1 : 0;
		if (!rows.length) return null;
		const aside = code === 'ArrowRight' || code === 'KeyD' ? 1 : code === 'ArrowLeft' || code === 'KeyA' ? -1 : 0;
		if (rows[this.on].card && (step || aside)) return this.deals(step, aside);
		if (step) {
			const next = this.on + step;
			// Up from under the cards is back to the one that was left.
			if (rows[next]?.card) this.on = this.card;
			else this.on = (next + rows.length) % rows.length;
			this.side = false;
		}
		if (aside && rows[this.on].value !== undefined) return aside > 0 ? rows[this.on].does : `${rows[this.on].does} -1`;
		if (aside) this.side = aside > 0 && !!rows[this.on].side;
		if (code === 'Escape' && back) return back;
		const n = /^Digit[1-9]$/.test(code) ? Number(code[5]) - 1 : -1;
		if (n >= 0 && n < rows.length) {
			[this.on, this.side] = [n, false];
			return this.chosen();
		}
		return code === 'Enter' || code === 'NumpadEnter' || code === 'Space' || code === 'KeyE' ? this.chosen() : null;
	}

	/** Goes from card to card, down to what is at the foot of one, and on under them all. */
	private deals(step: number, aside: number): null {
		const { rows } = this.screen;
		const cards = rows.filter((r) => r.card).length;
		if (aside) [this.on, this.side] = [(this.on + aside + cards) % cards, false];
		else if (step > 0 && !this.side && rows[this.on].side) this.side = true;
		else if (step < 0 && this.side) this.side = false;
		else [this.card, this.on, this.side] = [this.on, step > 0 ? cards % rows.length : rows.length - 1, false];
		return null;
	}

	/** Has the pointer at a place in a picture so large. Returns whether it is on anything. */
	point(x: number, y: number, width: number, height: number): boolean {
		const { rows } = places(this.screen, width, height);
		const on = rows.findIndex((r) => inside(r, x, y));
		if (on < 0) return false;
		[this.on, this.side] = [on, inside(rows[on].side, x, y)];
		return true;
	}

	click(x: number, y: number, width: number, height: number): string | null {
		return this.point(x, y, width, height) ? this.chosen() : null;
	}
}

/** How many dots of its canvas a pixel of what the player is told is, each way: what lets an item's picture be finer than the rest. */
export const FINE = 2;

/** Where the pointer is in the picture on the `stage`, which is shown larger than it is; not on a canvas over it, which is `FINE`. */
export function spot(e: Pick<MouseEvent, 'clientX' | 'clientY'>, stage: Pick<HTMLCanvasElement, 'width' | 'height' | 'getBoundingClientRect'>): [x: number, y: number, width: number, height: number] {
	const { left, top, width, height } = stage.getBoundingClientRect();
	const { width: wide, height: high } = stage;
	return [((e.clientX - left) / width) * wide, ((e.clientY - top) / height) * high, wide, high];
}

export const controls = (): Screen => ({ heading: words('screens.controls'), keys: true, rows: [{ does: 'settings', name: words('screens.back') }], back: 'settings' });
/** The screen of a game that waits; `name` is who is signed in, and `saved` what is told of its last save; one that is `stale` can be loaded again. */
export const paused = (name = known, saved?: string, stale = false): Screen => ({
	heading: words('screens.paused'),
	note: [...(name ? [words('account.as', { name })] : []), ...(saved ? [saved] : [])].join('  ·  ') || undefined,
	rows: [{ does: 'resume', name: words('screens.resume') }, ...(stale ? [{ does: 'again', name: words('screens.again') }] : []), { does: 'settings', name: words('screens.settings') }, ...(name ? [{ does: 'part', name: words('account.part') }] : []), { does: 'leave', name: words('screens.leave') }],
});
export const leaving = (): Screen => ({ heading: words('screens.leaving'), note: words('screens.leaving_note'), rows: [{ does: 'back', name: words('screens.leaving_no') }, { does: 'quit', name: words('screens.leaving_yes') }], back: 'back' });
/** What is left of a game that may not go on here, and why. */
export const halted = (why: Halt, note = words(why === 'out' ? 'screens.out_note' : why === 'both' ? 'screens.both_note' : 'screens.elsewhere_note')): Screen => ({
	heading: words(why === 'out' ? 'screens.out' : why === 'both' ? 'screens.both' : 'screens.elsewhere'),
	note,
	rows: [...(why === 'elsewhere' ? [{ does: 'here', name: words('screens.here') }] : why === 'both' ? [{ does: 'mine', name: words('screens.mine') }, { does: 'theirs', name: words('screens.theirs') }] : []), { does: 'quit', name: words('screens.leave') }],
});
/** Of a page of another release than the zone's, which has to be loaded again. */
export const outdated = (): Screen => ({ heading: words('screens.outdated'), note: words('screens.outdated_note'), rows: [{ does: 'again', name: words('screens.again') }, { does: 'leave', name: words('screens.leave') }] });
/** While an account's game stands still for the zone. It goes on by itself. */
export const parted = (why: Exclude<Parts, 'blink'>): Screen => {
	if (why === 'old') return outdated();
	const [heading, note] = why === 'long' ? [words('screens.unreached'), words('screens.unreached_note')] : why === 'full' ? [words('screens.full'), words('screens.full_note')] : [words(why === 'joins' ? 'screens.joins' : 'screens.rejoins'), words('screens.parted_note')];
	return { heading, note, rows: [{ does: 'leave', name: words('screens.leave') }] };
};
/** While the last of it is sent. */
export const parting = (): Screen => ({ heading: words('screens.saving'), rows: [] });
