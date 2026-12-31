import { tabbed, type Tab } from './tabs';
import { DOTS, TILE, isLong, sheet, tile } from './art';
import { cross, framed, rule } from './frame';
import type { Talk } from './keeper';
import { turn, type Size } from './grid';
import { ROWS_WIDE, page, places as numbered, type BookView, type Slotted } from './bookpage';
import { stamp } from './emblems';
import { ABOUT, RIM, PUSHES, narrow, own, party } from './globes';
import { CELL, SLOTS, layout } from './menu';
import { fits, size, type Ref, type Tip } from './pack';
import { REACH, pointing, type Pointer } from './pointers';
import { WIDE, texels, type Sign } from './signs';
import { FINE, KEY, LINE, places, type Picker, type Rect } from './screens';
import { itemdb, spelldb } from './rows';
import type { Gauge } from './craft';
import { come, long, write } from './letters';
import type { Spell } from './sorcery';
import type { Place, Table } from './trade';
import { LOW } from './wear';
import { type Word, gloss, words } from './words';

/** Half of how much of the round the compass shows, in radians. */
export const SPAN = 1.25;

const wrap = (a: number) => Math.atan2(Math.sin(a), Math.cos(a));

/** Where on the compass something lies, -1 to 1 from its left end to its right, or null when past them. North is -Z. */
export function bearing(yaw: number, dx: number, dz: number): number | null {
	const off = wrap(Math.atan2(dx, -dz) + yaw) / SPAN;
	return Math.abs(off) <= 1 ? off : null;
}

/** Half the compass, in pixels, and how much of its ends nothing is set on. */
const HALF = 130;
const ENDS = 6;
/** How many pixels right of the compass's middle something is drawn, or null when it is past its ends. */
export function notch(yaw: number, dx: number, dz: number): number | null {
	const at = bearing(yaw, dx, dz);
	return at === null ? null : Math.round(at * (HALF - ENDS));
}

/** The view as far as it tells whether the screen would look the same: what is on the compass by its pixels, as whoever is about never stands quite still. */
export const seenOf = ({ marks, near, lairs, menu, book, pointer: _, ...rest }: View): unknown[] => [
	rest,
	!!(menu || book),
	marks.map((m) => [notch(rest.yaw, m.dx, m.dz), m.kind]).filter(([x]) => x !== null),
	near.map((n) => [notch(rest.yaw, n.dx, n.dz), n.ally]).filter(([x]) => x !== null),
	lairs.map((l) => notch(rest.yaw, l.dx, l.dz)).filter((x) => x !== null),
];

/** The window that is open, which is drawn apart from the rest. */
export const opened = (v: View): View['menu'] | BookView => (v.dead || v.rest || v.map ? null : (v.menu ?? v.book));

/** A body as its figure shows it: how hurt each part is, 0 to 1. Those that are gone are left out. */
export type Parts = Record<string, number>;

export interface Shown {
	ref: Ref;
	rarity: string;
	count: number;
	/** How much of it is not worn away, 0 to 1. */
	left: number;
}

/** The table between two players: what the player offers, who agrees, and how many of the other's piles there is no place for. */
interface Deal extends Pick<Table, 'agreed' | 'they' | 'can' | 'more' | 'notice'> {
	cells: { width: number; height: number };
	laid: (Shown & { x: number; y: number; turned: boolean })[];
}

export interface View {
	/** Frames a second, or null before they have been counted. */
	fps: number | null;
	health: number;
	most: number;
	/** What keeps harm off, by the spell it is of, and how much of each is left, 0 to 1. */
	/** How much rage there is, 0 to 1. */
	rage: number;
	/** What is on some of the arrows, if anything. */
	tipped: Tip | null;
	wards: { of: Spell; left: number }[];
	/** The blood held ready, 0 to 1. */
	blood: number;
	/** The spell that is chosen, what mana it takes, and whether there is that much. */
	/** `rests` is how many seconds it is until it can be cast again. */
	spell: { of: Spell; cost: number; can: boolean; rests: number };
	/** How much energy and mana the player has, 0 to 1. */
	energy: number;
	mana: number;
	coin: number;
	potion: number;
	/** The arrows there are, while the bow is in hand, and how far it is drawn, 0 to 1, or null while no arrow is on the string. */
	arrows: number | null;
	drawn: number | null;
	/** What is left of the player's guard, 0 to 1, whether it has given way, and whether it has just turned a blow; or null while it is whole. */
	guard: { left: number; broken: boolean; shines: boolean } | null;
	yaw: number;
	/** How far its compass is turned, in radians. */
	north: number;
	/** Others near, by the way to them. */
	near: { dx: number; dz: number; ally: boolean }[];
	/** The ways to the great halls whose beasts are not yet down. */
	lairs: { dx: number; dz: number }[];
	/** Whom the player is after: the way there, and how far off it may be to either side, in radians. */
	scents: { dx: number; dz: number; wide: number }[];
	/** What else the compass shows, by the way to it. */
	marks: { dx: number; dz: number; kind: 'mount' | Sign }[];
	/** The way to the player's own pin. */
	pin: { dx: number; dz: number } | null;
	/** What is written over the map while it is open. */
	map: { title: string; names: { x: number; y: number; text: string }[] } | null;
	boss: { name: string; left: number } | null;
	/** The horse ridden or near: how it is called, its health and its wind, 0 to 1, the wind only while ridden. */
	horse: { name: string; health: number; wind: number | null } | null;
	/** Those who go with the player, by what they are called, and how far each is from falling, 1 to 0. */
	/** Those who go with the player, and how much is left of the time of one that stays for a while. */
	allies: { id: string; name: string; left: number; parts: Parts; stays?: number }[];
	target: { name: string; ally: boolean; parts: Parts | null; left: number } | null;
	prompts: [key: string, what: string][];
	/** What someone says to the player, and what can be answered. */
	talk: Talk | null;
	/** How hot the metal being worked is, between what it moves at and what it burns at, 0 to 1, and how far it is made. */
	work: Gauge | null;
	/** What has just been found. */
	news: string[];
	menu: {
		/** What is lit under the pointer, as `lit()` tells it. */
		on: string | null;
		cells: { width: number; height: number };
		laid: (Shown & { x: number; y: number; turned: boolean })[];
		worn: Record<string, Shown>;
		/** The slot that what is in the hand is worn in, or else what is pointed at in the pack. */
		wants: string | null;
		goes: string | null;
		/** The cells it would go to. */
		land: { x: number; y: number; size: Size; does: 'fits' | 'swaps' | 'piles' | 'blocked'; on: 'mine' | 'theirs' | 'offer' } | null;
		/** What the player is called, if they have a name. */
		called?: string;
		/** Someone else's things, open beside the pack. */
		other: { name: string; sells?: boolean; cells: { width: number; height: number }; laid: (Shown & { x: number; y: number; turned: boolean; fresh?: true })[]; table?: Deal; slots: { at: Place['on']; name: string; on: Shown | null; wants: boolean }[]; totals: [string, string][] } | null;
		/** Of what is in the hand, or what the pointer is over, and how it differs from what is worn in its place. */
		tip: { of: Shown; name: string; description: string; rarity: string; size: string; does: string[]; offer: string | null; than: { name: string; by: [name: string, much: number, of?: '%'][] } | null } | null;
		/** The slot the pointer is over. */
		empty: string | null;
		/** The print that is held up. */
		photo: { canvas: HTMLCanvasElement; drawn: number } | null;
		totals: [string, string][];
		/** What the player has left of health, mana and energy, to be read, and how much of the whole that is. */
		stores: [string, string, number][];
	} | null;
	/** The book of spells and professions while it is open, the spells at the number keys, and whether one has just been chosen. */
	book: BookView | null;
	slots: Slotted[] | null;
	/** The pointer while a window is open, what it shows, what it carries, and whether that would be thrown down here. */
	pointer: { x: number; y: number; shows: Pointer; item: (Shown & { turned: boolean }) | null; throws: boolean } | null;
	choosing: boolean;
	dead: boolean;
	/** What others have said, and what the player is writing, if they are. */
	chat: { lines: { from: string | null; text: string; game?: string }[]; typing: string | null };
	/** What is shown while nobody plays. */
	rest: Pick<Picker, 'screen' | 'on' | 'side'> | null;
}

export const BONE = '#d8ccb0';
export const DIM = '#8d8168';
export const BRASS = '#9a7a42';
export const LIT = '#d2ad66';
export const DARK = '#120d0a';
const RED = '#a3231c';
/** Of who agrees, and about what has just changed. */
const [AGREED, FRESH] = ['#8fc47a', '#ff8a3c'];
const BLUE = '#4f7fd0';
/** What is said by those playing another of the games. */
const ELSEWHERE = '#a9c4dc';
const SHOE = '#d8b070';

/** How far the bar of a great hall's beast pushes what is under it, in pixels. */
const BOSS = 36;
/** Each part of the figure, in pixels: its name, then left, top, width and height. The body faces out, so its right is on the left. */
const FIGURE: [string, number, number, number, number][] = [
	['head', 5, 0, 3, 4], ['chest', 4, 5, 5, 5], ['hips', 4, 11, 5, 3],
	['upperarm_r', 1, 5, 2, 4], ['forearm_r', 1, 10, 2, 3], ['hand_r', 1, 14, 2, 1],
	['upperarm_l', 10, 5, 2, 4], ['forearm_l', 10, 10, 2, 3], ['hand_l', 10, 14, 2, 1],
	['thigh_r', 4, 15, 2, 4], ['shin_r', 4, 20, 2, 4], ['foot_r', 3, 25, 3, 1],
	['thigh_l', 7, 15, 2, 4], ['shin_l', 7, 20, 2, 4], ['foot_l', 7, 25, 3, 1],
];
export const KEYS = (): [string, string][] => [
	['WASD', words('controls.walk')], [words('keys.space'), words('controls.jump')], [words('keys.click'), words('controls.swing')], ['R', words('controls.change')], ['X', words('controls.sheathe')],
	[words('keys.right_click'), words('controls.block')], [words('keys.hold', { key: 'Q' }), words('controls.cast')], ['E', words('controls.use')], ['F', words('controls.kick')], ['Z', words('controls.roll')],
	['T', words('controls.torch')], ['H', words('controls.potion')], [words('keys.tab'), words('controls.pack')], ['M, B, K, L', words('controls.map')], [words('keys.enter'), words('controls.chat')], [words('keys.escape'), words('controls.pause')],
];

/** How far down the compass, the globes and who is fought reach, in pixels. */
export const brow = (width: number, boss: boolean): number => 82 + (narrow(width) ? PUSHES : 0) + (boss ? BOSS : 0);

/** How arrows are counted while there is something on them. */
const TIPPED: Record<Tip, string> = { poison: '#9cf04a', fire: '#ffa040', frost: '#8fd8ff' };
/** The shades of health, mana and energy, in that order. */
const STORES = ['#d8301f', '#3f78e8', '#86bc3c'];

/** What a spell is called. */
export const titled = (s: Spell) => (s === 'blood-spike' ? words('hud.spike') : gloss(spelldb[s].name));

/** How far left of the middle lines to be read are split, between what and whose, in pixels. */
const SPLIT = 60;
/** How high a row of the bar at the foot is. */
const BAR = 24;

const RARITY: Record<string, string> = { common: BONE, uncommon: '#8fc47a', rare: '#6fa8e8', epic: '#b48ae0', legendary: '#e8a040' };
const LANDS = { fits: 'rgba(80,200,100,0.35)', swaps: 'rgba(230,190,60,0.35)', piles: 'rgba(230,190,60,0.35)', blocked: 'rgba(230,60,45,0.35)' };
export const HINTS = (trades = false, sells = false): [string, string][] => [[words('keys.click'), words('pack.drag')], [words('keys.shift_click'), words('pack.half')], [words('keys.right_click'), words(sells ? 'pack.buy_sell' : trades ? 'pack.trade' : 'pack.use')], [words('keys.right_click'), words('pack.lays')], ['R', words('pack.turn')], ['T', words('pack.tidy')]];
/** What is dimly drawn in a slot that has nothing. */
const GHOSTS: Record<string, Ref> = { head: 'vanguard-helm', main_hand: 'iron-sword', chest: 'leather-vest', hands: 'leather-gloves', legs: 'chain-leggings', back: 'long-cloak', feet: 'leather-boots', off_hand: 'round-shield', torch: 'wall-torch', pack: 'pack', neck: 'amber-pendant', ring: 'silver-ring', saddle: 'riding-saddle' };
const WINDS = ['north', 'east', 'south', 'west'] as const;

/** The colour of a part `hurt` so far. */
function flesh(hurt: number, ally: boolean): string {
	const [from, to] = [ally ? [110, 150, 215] : [200, 188, 160], [150, 22, 16]];
	return `rgb(${from.map((c, i) => Math.round(c + (to[i] - c) * Math.min(1, hurt))).join()})`;
}

/** Where a text may be broken, and what stands between its parts: Japanese has no spaces, and no line of it begins with a mark. */
export const parted = (text: string): [string[], string] =>
	/[\u3040-\u30ff]/.test(text) ? [text.match(/[\w{}.,'-]+\s?|.[、。」』）！？…ーぁぃぅぇぉっゃゅょァィゥェォッャュョ]*/gu) ?? [], ''] : [text.split(' '), ' '];

/** Words broken into lines no wider than `wide`. */
export function broken(text: string, size: number, wide: number): string[] {
	const lines = [''];
	const [parts, space] = parted(text);
	for (const word of parts) {
		const longer = lines[lines.length - 1] ? `${lines[lines.length - 1]}${space}${word}` : word;
		if (long(longer, size) <= wide || !lines[lines.length - 1]) lines[lines.length - 1] = longer;
		else lines.push(word);
	}
	return lines;
}

/** The letters of choices, how far one is from the next, and how far apart the lines of one are; the second where the first is too high for the picture. */
const HANDS = [[13, 20, 16], [12, 15, 13]] as const;
/** What is left and right of a choice in its window. */
export const BESIDES = 34 + 14;

/** How a talk is set in a picture so wide, with `room` above its foot: the window is as wide as its longest choice asks, and what still does not go in it is broken. `at` is from the window's top. */
export function laid({ line, choices }: Talk, width: number, room: number, wrap = broken) {
	const set = ([size, next, more]: (typeof HANDS)[number]) => {
		const wide = Math.min(width - 40, Math.max(430, ...choices.map(([, what]) => long(what, size) + BESIDES)));
		const lines = wrap(line, 14, wide - 28);
		let at = 50 + lines.length * 19;
		const all = choices.map(([key, what]) => {
			const one = { key, at, lines: wrap(what, size, wide - BESIDES) };
			at += next + (one.lines.length - 1) * more;
			return one;
		});
		return { wide, high: at - 10, lines, size, more, choices: all };
	};
	const large = set(HANDS[0]);
	return large.high <= room ? large : set(HANDS[1]);
}

/** Draws what the player is told over the picture, in pixels as large as the picture's. */
export class Face {
	private readonly g: CanvasRenderingContext2D;
	private readonly words = new Map<string, HTMLCanvasElement & { foot: number }>();
	private come = come;
	private readonly broken = new Map<string, string[]>();
	private readonly pictures = new Map<Ref, HTMLCanvasElement>();
	private readonly small = new Map<Ref, HTMLCanvasElement>();
	private readonly ghosts = new Map<Ref, HTMLCanvasElement>();

	constructor(readonly canvas: HTMLCanvasElement) {
		this.g = canvas.getContext('2d')!;
	}

	/** Sizes the canvas to a picture so large; sizing one forgets the rest. */
	private sized(width: number, height: number): void {
		const { canvas, g } = this;
		if (canvas.width === width * FINE && canvas.height === height * FINE) return;
		[canvas.width, canvas.height] = [width * FINE, height * FINE];
		g.scale(FINE, FINE);
		g.imageSmoothingEnabled = false;
	}

	/** Forgets what was written before its letters had come. */
	private fresh(): void {
		if (this.come === come) return;
		this.words.clear();
		this.broken.clear();
		this.come = come;
	}

	/** Letters with no soft edges, which the rest of the picture has none of; `foot` is how far down what they stand on is. */
	word(text: string, size: number, colour: string): HTMLCanvasElement & { foot: number } {
		this.fresh();
		const key = `${size} ${colour} ${text}`;
		const had = this.words.get(key);
		if (had) return had;
		if (this.words.size >= 400) this.words.delete(this.words.keys().next().value!);
		const { on, width, height, foot } = write(text, size);
		const drop = size >= 20 ? 2 : 1;
		const made = Object.assign(document.createElement('canvas'), { foot });
		[made.width, made.height] = [width + drop, height + drop];
		const solid = new ImageData(made.width, made.height);
		const [r, b, c] = [1, 3, 5].map((i) => parseInt(colour.slice(i, i + 2), 16));
		const put = (x: number, y: number, of: number[]) => solid.data.set(of, (y * made.width + x) * 4);
		// A black shadow down and to the right keeps it readable on a lit wall or a bright sky.
		for (const [dy, dx] of [...Array(drop + 1).keys()].flatMap((y) => [...Array(drop + 1).keys()].map((x) => [y, x])).reverse())
			on.forEach((is, i) => is && put((i % width) + dx, Math.floor(i / width) + dy, dx || dy ? [0, 0, 0, 255] : [r, b, c, 255]));
		made.getContext('2d')!.putImageData(solid, 0, 0);
		this.words.set(key, made);
		return made;
	}

	say(text: string, x: number, y: number, size = 13, colour = BONE, align: 'left' | 'middle' | 'right' = 'left'): number {
		const w = this.word(text, size, colour);
		this.g.drawImage(w, Math.round(align === 'left' ? x : align === 'right' ? x - w.width : x - w.width / 2), Math.round(y - w.foot));
		return w.width;
	}

	box(x: number, y: number, w: number, h: number, colour: string): void {
		this.g.fillStyle = colour;
		this.g.fillRect(Math.round(x), Math.round(y), Math.round(w), Math.round(h));
	}

	/** The same, as small as it has to be to go in `room`. */
	fit(text: string, x: number, y: number, size: number, room: number, colour = BONE, align: 'left' | 'right' = 'left'): number {
		while (size > 10 && long(text, size) > room) size--;
		return this.say(text, x, y, size, colour, align);
	}

	stamp(of: HTMLCanvasElement, x: number, y: number): void {
		this.g.drawImage(of, Math.round(x), Math.round(y));
	}

	/** Draws the pointer and what it carries on a canvas of their own, no larger than they are. Returns where on it the point is. */
	carried({ item, shows, throws }: NonNullable<View['pointer']>): { x: number; y: number; w: number; h: number } {
		const text = throws ? this.word(words('pack.throw'), 12, LIT).width : 0;
		const half = item ? (Math.max(...size(item.ref)) * CELL) / 2 + 2 : 2;
		const x = Math.ceil(Math.max(half, text / 2 + 2, REACH.x));
		const at = { x, y: half, w: x * 2, h: half + (throws ? 46 : Math.max(half, REACH.y)) };
		this.sized(at.w, at.h);
		this.g.clearRect(0, 0, at.w, at.h);
		if (item) this.item(item, x, half, item.turned);
		if (throws) this.say(words('pack.throw'), x, half + 40, 12, LIT, 'middle');
		pointing(this.g, shows, x, half);
		return at;
	}

	/** A bar in a brass frame, `share` full. */
	private bar(x: number, y: number, w: number, h: number, share: number, colour: string, light: string): void {
		this.box(x - 3, y - 3, w + 6, h + 6, DARK);
		this.box(x - 2, y - 2, w + 4, h + 4, BRASS);
		this.box(x - 2, y - 2, w + 4, 1, LIT);
		this.box(x - 1, y - 1, w + 2, h + 2, DARK);
		const full = share > 0 ? Math.max(1, w * Math.min(1, share)) : 0;
		this.box(x, y, full, h, colour);
		this.box(x, y, full, 1, light);
		for (const end of [x - 5, x + w + 2]) {
			this.box(end, y - 1, 3, h + 2, BRASS);
			this.box(end, y - 1, 1, h + 2, LIT);
		}
	}

	private figure(parts: Parts, x: number, y: number, ally: boolean): void {
		for (const [, dx, dy, w, h] of FIGURE) this.box(x + dx - 1, y + dy - 1, w + 2, h + 2, DARK);
		for (const [name, dx, dy, w, h] of FIGURE) if (name in parts) this.box(x + dx, y + dy, w, h, flesh(parts[name], ally));
	}

	private compass(v: View, middle: number): void {
		const [half, y] = [HALF, 14];
		this.box(middle - half - 4, y - 1, half * 2 + 8, 14, 'rgba(12,9,7,0.6)');
		for (const edge of [y - 2, y + 13]) this.box(middle - half - 4, edge, half * 2 + 8, 1, BRASS);
		for (const end of [middle - half - 6, middle + half + 3]) this.box(end, y - 4, 3, 19, LIT);
		for (let i = 0; i < 16; i++) {
			const a = (i * Math.PI) / 8;
			const at = bearing(v.yaw + v.north, Math.sin(a), -Math.cos(a));
			if (at === null) continue;
			const x = middle + at * (half - ENDS);
			if (i % 4 === 0) this.say(words(`keys.${WINDS[i / 4]}`), x + 1, y + 11, 12, i ? BONE : LIT, 'middle');
			else this.box(x, y + (i % 2 ? 5 : 3), 1, i % 2 ? 3 : 6, DIM);
		}
		for (const { dx, dz, wide } of v.scents) {
			const off = wrap(Math.atan2(dx, -dz) + v.yaw);
			const [low, high] = [off - wide, off + wide].map((a) => Math.max(-1, Math.min(1, a / SPAN)) * (half - 2));
			if (high - low < 1) continue;
			this.box(middle + low, y + 9, high - low, 3, 'rgba(192,40,28,0.75)');
			for (const x of [low, high - 1]) this.box(middle + x, y + 5, 1, 7, RED);
		}
		for (const { dx, dz } of v.lairs) {
			const at = notch(v.yaw, dx, dz);
			if (at === null) continue;
			const x = middle + at;
			for (let i = 0; i < 5; i++) this.box(x - i, y + 1 + i, i * 2 + 1, 1, LIT);
			for (let i = 0; i < 4; i++) this.box(x - 3 + i, y + 6 + i, 7 - i * 2, 1, BRASS);
		}
		for (const { dx, dz, kind } of v.marks) {
			const at = notch(v.yaw, dx, dz);
			if (at === null) continue;
			const x = middle + at;
			if (kind !== 'mount') {
				texels(kind).forEach((colour, i) => colour && this.box(x - (WIDE >> 1) + (i % WIDE), y + 1 + Math.floor(i / WIDE), 1, 1, colour));
				continue;
			}
			// A horseshoe.
			this.box(x - 3, y + 9, 7, 9, DARK);
			for (const side of [-2, 2]) this.box(x + side, y + 10, 1, 6, SHOE);
			this.box(x - 1, y + 16, 3, 1, SHOE);
		}
		for (const { dx, dz, ally } of v.near) {
			const at = notch(v.yaw, dx, dz);
			if (at === null) continue;
			const x = middle + at;
			this.box(x - 2, y + 10, 5, 7, DARK);
			this.box(x - 1, y + 11, 3, 5, ally ? BLUE : '#e0402c');
		}
	}

	/** The pin over the compass, at its end if it is further round than that shows, and how far off it is. */
	private pinned({ yaw, pin }: View, middle: number): void {
		if (!pin) return;
		const { dx, dz } = pin;
		const off = wrap(Math.atan2(dx, -dz) + yaw);
		const x = Math.round(middle + Math.max(-1, Math.min(1, off / SPAN)) * 124);
		texels('pin').forEach((colour, i) => colour && this.box(x - 1 + (i % WIDE), 15 + Math.floor(i / WIDE), 1, 1, colour));
		this.say(words('chart.off', { count: Math.round(Math.hypot(dx, dz)) }), x, 40, 12, LIT, 'middle');
	}

	/** Words broken into lines no wider than `wide`. */
	wrap(text: string, size: number, wide: number): string[] {
		this.fresh();
		const key = `${size} ${wide} ${text}`;
		const had = this.broken.get(key);
		if (had) return had;
		if (this.broken.size >= 100) this.broken.delete(this.broken.keys().next().value!);
		const lines = broken(text, size, wide);
		this.broken.set(key, lines);
		return lines;
	}

	/** The lines of the chat, upward from `y`, and what is being written below them. */
	private chat({ lines, typing }: View['chat'], y: number, wide: number): void {
		if (typing !== null) {
			const line = `${words('chat.say')} ${typing}_`;
			this.box(14, y - 13, wide + 8, 18, 'rgba(12,9,7,0.75)');
			this.say(this.wrap(line, 12, wide).at(-1)!, 18, y, 12, LIT);
			y -= 20;
		}
		const all = lines.flatMap(({ from, text, game }) => {
			const colour = from === null ? DIM : game ? ELSEWHERE : BONE;
			return this.wrap(from === null ? text : game ? `${from} (${game}): ${text}` : `${from}: ${text}`, 12, wide).map((t) => [t, colour] as const);
		});
		all.slice(-8).reverse().forEach(([text, colour], i) => {
			const at = y - i * 15;
			this.box(14, at - 12, wide + 8, 15, 'rgba(12,9,7,0.45)');
			this.say(text, 18, at, 12, colour);
		});
	}

	private picture(ref: Ref): HTMLCanvasElement {
		let made = this.pictures.get(ref);
		if (!made) {
			made = document.createElement('canvas');
			[made.width, made.height] = isLong(ref) ? size(ref).map((n) => n * DOTS) : [TILE, TILE];
			const art = sheet();
			if (!art) return made;
			made.getContext('2d')!.drawImage(art, ...tile(ref), made.width, made.height, 0, 0, made.width, made.height);
			this.pictures.set(ref, made);
		}
		return made;
	}

	/** The same for a single cell, each dot made of four: hard-edged, as all else is. */
	private little(ref: Ref): HTMLCanvasElement {
		const had = this.small.get(ref);
		if (had) return had;
		const made = document.createElement('canvas');
		[made.width, made.height] = [TILE / 2, TILE / 2];
		if (!sheet()) return made;
		const g = made.getContext('2d')!;
		g.drawImage(this.picture(ref), 0, 0, made.width, made.height);
		const of = g.getImageData(0, 0, made.width, made.height);
		for (let i = 3; i < of.data.length; i += 4) of.data[i] = of.data[i] < 110 ? 0 : 255;
		g.putImageData(of, 0, 0);
		this.small.set(ref, made);
		return made;
	}

	/** An item's shape in one shade. */
	private ghost(ref: Ref | undefined, x: number, y: number): void {
		if (!ref || !sheet()) return;
		let made = this.ghosts.get(ref);
		if (!made) {
			const of = this.fitting(ref);
			made = document.createElement('canvas');
			[made.width, made.height] = [of.width, of.height];
			const g = made.getContext('2d')!;
			g.drawImage(of, 0, 0);
			g.globalCompositeOperation = 'source-atop';
			g.fillStyle = 'rgba(38,29,21,0.86)';
			g.fillRect(0, 0, of.width, of.height);
			this.ghosts.set(ref, made);
		}
		this.g.drawImage(made, Math.round(x - made.width / FINE / 2), Math.round(y - made.height / FINE / 2), made.width / FINE, made.height / FINE);
	}

	/** An item's picture at a dot of the canvas to each of its own. */
	private fitting(ref: Ref): HTMLCanvasElement {
		return Math.max(...size(ref)) === 1 ? this.little(ref) : this.picture(ref);
	}

	/** An item with its middle at `x`, `y`. */
	private item({ ref, count, left }: Shown, x: number, y: number, turned: boolean): void {
		const { g } = this;
		const of = this.fitting(ref);
		const [w, h] = [of.width / FINE, of.height / FINE];
		g.save();
		g.translate(Math.round(x), Math.round(y));
		if (turned) g.rotate(Math.PI / 2);
		g.drawImage(of, -w / 2, -h / 2, w, h);
		g.restore();
		const [cw, ch] = turn(size(ref), turned);
		if (left < 1) {
			const [wide, at] = [cw * CELL - 6, y + (ch * CELL) / 2 - 4];
			this.box(x - wide / 2 - 1, at - 1, wide + 2, 3, DARK);
			this.box(x - wide / 2, at, Math.max(1, wide * left), 1, left > 0.5 ? '#8fb060' : left > LOW ? BRASS : '#e0402c');
		}
		if (count > 1) this.say(count > 999 ? `${Math.floor(count / 1000)}k` : String(count), x + (cw * CELL) / 2, y + (ch * CELL) / 2 - 2, 10, BONE, 'right');
	}

	/** What someone wears, each in its slot as in the pack, about `middle` and down from `y`. Returns where it ends. */
	private doll(worn: Record<string, string>, middle: number, y: number): number {
		const slots = Object.entries(SLOTS);
		const [wide, high] = [0, 1].map((n) => Math.max(...slots.map(([, at]) => at[n] + at[n + 2])));
		const left = Math.round(middle - (wide * CELL) / 2);
		for (const [on, [sx, sy, w, h]] of slots) {
			const [x0, y0] = [left + sx * CELL, y + sy * CELL];
			this.box(x0, y0, w * CELL - 1, h * CELL - 1, '#0d0907');
			const ref = worn[on];
			if (!ref || !(ref in itemdb)) continue;
			const of = this.fitting(ref as Ref);
			const [ow, oh] = [of.width / FINE, of.height / FINE];
			this.g.drawImage(of, x0 + (w * CELL - ow) / 2, y0 + (h * CELL - oh) / 2, ow, oh);
		}
		return y + high * CELL;
	}

	/** The colour of how rare a thing is, rising from the foot of its place. */
	private bed({ rarity }: Shown, x: number, y: number, w: number, h: number, lit = false): void {
		const ink = RARITY[rarity] ?? BONE;
		this.box(x, y, w, h, lit ? '#3a2c20' : '#211813');
		this.g.globalAlpha = lit ? 0.12 : 0.07;
		for (let i = 1; i <= 4; i++) this.box(x, y + (h * i) / 5, w, h - (h * i) / 5, ink);
		this.g.globalAlpha = 1;
		this.box(x, y + h - 1, w, 1, ink);
	}

	private readonly paint = (x: number, y: number, w: number, h: number, colour: string): void => this.box(x, y, w, h, colour);

	panel(x: number, y: number, w: number, h: number, ground: string): void {
		framed({ x, y, w, h }, ground, this.paint);
	}

	/** What a window is shut by. */
	cross(at: Rect, lit: boolean): void {
		cross(at, lit, this.paint);
	}

	/** A place something is worn in. */
	private slot(x: number, y: number, w: number, h: number, name: string, on: Shown | null | undefined, lit: boolean, goes = false): void {
		this.box(x, y, w - 1, h - 1, lit ? LIT : goes ? BRASS : '#4a3826');
		this.box(x + 1, y + 1, w - 3, h - 3, '#0d0907');
		if (on) {
			this.bed(on, x + 1, y + 1, w - 3, h - 3, lit);
			this.item(on, x + w / 2, y + h / 2, false);
		} else this.ghost(GHOSTS[name], x + w / 2, y + h / 2);
	}

	private menu(m: NonNullable<View['menu']>, width: number, height: number): void {
		const table = m.other?.table;
		const { x, y, w, h, agree, foot, worn, grid, other, pane, shut, side, tabs, tack } = layout(width, height, m.cells, m.other?.cells, m.other?.slots.map((s) => s.at), table?.cells);
		this.box(0, 0, width, height, 'rgba(8,6,5,0.55)');
		this.panel(x, y, w, h, '#17110d');
		this.say(m.called ?? words('pack.you'), worn.x, worn.y - 13, 16, LIT);
		this.say(words('pack.pack'), grid.x, grid.y - (m.other ? 9 : 13), m.other ? 14 : 16, m.other ? DIM : LIT);

		if (table) this.cells(worn, table.cells, table.laid, m.on, 'offer');
		else for (const [name, [sx, sy, sw, sh]] of Object.entries(SLOTS)) this.slot(worn.x + sx * CELL, worn.y + sy * CELL, sw * CELL, sh * CELL, fits(name), m.worn[name], m.wants === fits(name) || m.on === `slot ${name}`, m.goes === fits(name));

		this.cells(grid, m.cells, m.laid, m.on, 'mine');
		if (m.other) {
			this.box(side.x - 14, worn.y - 24, 1, foot - worn.y + 16, '#4a3826');
			this.say(m.other.name, side.x, side.y - 13, 16, LIT);
			if (other.y > side.y) this.say(words('pack.pack'), other.x, other.y - 9, 14, DIM);
			if (table) this.deals(table, m, worn, agree!);
			else if (!m.other.sells) {
				const [key, does] = [words('keys.space'), words('pack.take_all')];
				const by = side.x + side.w - long(does, 11);
				this.say(does, by, other.y - (other.y > side.y ? 9 : 0) + (other.y > side.y ? 0 : m.other.cells.height * CELL + 14), 11, DIM);
				this.say(key, by - 3 - long(key, 11), other.y - (other.y > side.y ? 9 : 0) + (other.y > side.y ? 0 : m.other.cells.height * CELL + 14), 11, LIT);
			}
			this.cells(other, m.other.cells, m.other.laid, m.on, 'theirs');
			m.other.slots.forEach(({ at, on, wants }, i) => {
				const b = tack(at);
				this.slot(b.x, b.y, b.w * CELL, b.h * CELL, at, on, wants || m.on === `tack ${i}`);
			});
		}
		const on = m.land && { mine: grid, theirs: other, offer: worn }[m.land.on];
		if (m.land && on) {
			const [lx, ly, lw, lh] = [on.x + m.land.x * CELL, on.y + m.land.y * CELL, m.land.size[0] * CELL, m.land.size[1] * CELL];
			this.box(lx, ly, lw + 1, lh + 1, LANDS[m.land.does]);
			for (const [ex, ey, ew, eh] of [[lx, ly, lw + 1, 1], [lx, ly + lh, lw + 1, 1], [lx, ly + 1, 1, lh - 1], [lx + lw, ly + 1, 1, lh - 1]]) this.box(ex, ey, ew, eh, LANDS[m.land.does]);
		}

		if (m.other && !table)
			for (const [from, totals] of [[worn.x, m.totals], [side.x, m.other.totals]] as const) {
				let at = from;
				for (const [name, much] of totals) {
					at += this.say(name, at, foot, 11, DIM) + 3;
					at += this.say(much, at, foot, 11) + 8;
				}
			}
		else if (!m.other) {
			const under = grid.y + Math.max(6, m.cells.height) * CELL + 16;
			rule(worn.x, under, pane.x - 14 - worn.x, this.paint);
			const line = (name: string, much: string, x: number, wide: number, at: number) => {
				this.say(name, x, at, 12, DIM);
				this.say(much, x + wide, at, 13, BONE, 'right');
			};
			m.stores.forEach(([name, much, share], i) => {
				const at = under + 21 + i * 23;
				line(name, much, worn.x, 126, at);
				this.box(worn.x, at + 4, 126, 4, DARK);
				this.box(worn.x + 1, at + 5, 124, 2, '#2c2118');
				this.box(worn.x + 1, at + 5, Math.round(124 * Math.min(1, share)), 2, STORES[i]);
			});
			m.totals.forEach(([name, much], i) => line(name, much, grid.x, m.cells.width * CELL, under + 21 + i * 23));
		}
		this.box(pane.x - 7, pane.y - 26, 1, pane.h + 28, '#4a3826');
		this.tells(m, pane);
		if (tabs) tabbed(this, tabs, 'pack', m.on?.startsWith('tab ') ? (m.on.slice('tab '.length) as Tab) : null);
		this.cross(shut, m.on === 'shut');
		if (m.photo) {
			this.box(0, 0, width, height, 'rgba(8,6,5,0.75)');
			const [pw, ph] = [m.photo.canvas.width * 2, m.photo.canvas.height * 2].map((n) => Math.round(n * Math.min(1, (height - 46) / (m.photo!.canvas.height * 2))));
			const [px, py] = [Math.round((width - pw) / 2), Math.round((height - 26 - ph) / 2)];
			this.box(px - 2, py - 2, pw + 6, ph + 6, DARK);
			this.g.drawImage(m.photo.canvas, px, py, pw, ph);
			this.say(words('pack.put_away'), width / 2 + 14, height - 12, 13, BONE, 'middle');
			this.say('E', width / 2 - 34, height - 12, 13, LIT, 'middle');
		}
	}

	/** What there is to agree to: whose offer is which, who agrees, and what is to be known of it. */
	private deals({ agreed, can, cells, more, notice, they }: Deal, m: NonNullable<View['menu']>, worn: { x: number; y: number }, { x, y, w, h }: Rect): void {
		const { name } = m.other!;
		const offers = words('pack.offer');
		const wide = long(offers, 11);
		for (const [of, from, to] of [[m.called ?? words('pack.you'), worn.x, worn.x + cells.width * CELL], [name, x, x + w]] as const) if (long(of, 16) + 8 + wide <= to - from) this.say(offers, to, worn.y - 13, 11, DIM, 'right');
		if (more) this.say(`+${more}`, x + w, y - 44, 11, LIT, 'right');
		[[m.called ?? words('pack.you'), agreed] as const, [name, they] as const].forEach(([who, yes], i) => {
			const at = y - 24 + i * 15;
			const says = yes ? words('pack.agreed') : '-';
			this.fit(who, x, at, 12, w - long(says, 12) - 8, yes ? BONE : DIM);
			this.say(says, x + w, at, 12, yes ? AGREED : DIM, 'right');
		});
		this.plate(x, y, w, h, m.on === 'agree' && can);
		const [key, does] = ['Y', words('pack.agree')];
		const from = x + (w - long(key, 13) - 6 - long(does, 13)) / 2;
		this.say(does, from + this.say(key, from, y + 15, 13, can ? LIT : DIM) + 6, y + 15, 13, can ? BONE : DIM);
		if (notice) this.wrap(notice.text, 11, w).slice(0, 2).forEach((line, i) => this.say(line, x, y + h + 13 + i * 13, 11, notice.bad ? '#e0604c' : LIT));
	}

	/** A grid, and what is laid in it. */
	private cells(at: { x: number; y: number }, cells: { width: number; height: number }, laid: (NonNullable<View['menu']>['laid'][number] & { fresh?: true })[], on: string | null, whose: 'mine' | 'theirs' | 'offer'): void {
		const [w, h] = [cells.width * CELL, cells.height * CELL];
		this.box(at.x, at.y, w, h, '#0d0907');
		for (let cx = 0; cx < cells.width; cx++) this.box(at.x + cx * CELL, at.y, 1, h, '#2c2118');
		for (let cy = 0; cy < cells.height; cy++) this.box(at.x, at.y + cy * CELL, w, 1, '#2c2118');
		for (const l of laid) {
			const [cw, ch] = turn(size(l.ref), l.turned).map((n) => n * CELL);
			const [lx, ly] = [at.x + l.x * CELL, at.y + l.y * CELL];
			const lit = on === `${whose} ${l.x} ${l.y}`;
			if (lit || l.fresh) this.box(lx, ly, cw + 1, ch + 1, lit ? LIT : FRESH);
			this.bed(l, lx + 1, ly + 1, cw - 1, ch - 1, lit);
			this.item(l, lx + cw / 2, ly + ch / 2, l.turned);
		}
	}

	/** What there is to know of the thing in the hand or under the pointer, or else what the keys do. */
	private tells(m: NonNullable<View['menu']>, { x, y, w, h }: Rect): void {
		const { tip: t } = m;
		if (!t) {
			if (m.empty) this.say(words(`pack.slots.${fits(m.empty)}` as Word), x, y - 13, 16, LIT);
			HINTS(!!m.other, m.other?.sells).forEach(([key, does], i) => {
				this.say(key, x, y + 12 + i * 30, 12, LIT);
				this.fit(does, x + 8, y + 25 + i * 30, 12, w - 8, DIM);
			});
			return;
		}
		const ink = RARITY[t.rarity] ?? BONE;
		// Beside what shuts the window there is room for one line, and under it for another.
		const [first, ...more] = this.wrap(t.name, 15, w - 12);
		this.say(first, x, y - 13, 15, ink);
		let at = y + 3;
		if (more.length) this.fit(more.join(' '), x, at, 15, w, ink);
		else at -= 14;
		rule(x, at + 8, w, this.paint);
		// What has a single cell is drawn as large as its picture is.
		const single = Math.max(...size(t.of.ref)) === 1;
		const [cw, ch] = single ? [TILE / FINE + 4, TILE / FINE + 4] : size(t.of.ref).map((n) => n * CELL + 4);
		this.box(x, at + 15, cw + 2, ch + 2, '#4a3826');
		this.bed(t.of, x + 1, at + 16, cw, ch);
		if (single && sheet()) this.g.drawImage(this.picture(t.of.ref), x + 3, at + 18, TILE / FINE, TILE / FINE);
		else this.item({ ...t.of, count: 1, left: 1 }, x + 1 + cw / 2, at + 16 + ch / 2, false);
		const beside = x + cw + 10;
		this.say(words(`pack.rarity.${t.rarity}` as Word), beside, at + 25, 12, ink);
		this.say(t.of.count > 1 ? `${t.size}  ×${t.of.count}` : t.size, beside, at + 39, 11, DIM);
		at += 15 + Math.max(28, ch) + 15;
		const under = t.does.length * 14 + (t.than ? 18 + t.than.by.length * 14 : 0) + (t.offer ? 20 : 0);
		const all = this.wrap(t.description, 11, w);
		const lines = all.slice(0, Math.max(1, Math.floor((y + h - at - under) / 13)));
		if (lines.length < all.length) lines.push(`${lines.pop()!.replace(/.{3}$/, '')}…`);
		for (const line of lines) {
			this.say(line, x, at, 11);
			at += 13;
		}
		at += 4;
		for (const line of t.does) {
			this.fit(line, x, at, 12, w, LIT);
			at += 14;
		}
		if (t.than) {
			this.fit(words('pack.instead', { item: t.than.name }), x, (at += 4), 11, w, DIM);
			for (const [name, much, of = ''] of t.than.by) {
				at += 14;
				this.say(`${much > 0 ? '+' : '-'}${Math.abs(much)}${of}`, x + 6 + this.say(name, x, at, 12, BONE), at, 12, much > 0 ? '#8fc47a' : '#e0604c');
			}
		}
		if (t.offer) this.fit(t.offer, x + 6 + this.say(words('keys.right_click'), x, y + h, 12, LIT), y + h, 12, w - 6 - long(words('keys.right_click'), 12), BONE);
	}

	/** A place on the bar, `w` wide: its key, and a picture beside how many there are. */
	private pocket(x: number, y: number, w: number, key: string, ref: Ref, much: number, ink = BONE): void {
		this.box(x, y, w, BAR, '#4a3826');
		this.box(x + 1, y + 1, w - 2, BAR - 2, '#0d0907');
		if (sheet()) {
			this.g.globalAlpha = much ? 1 : 0.35;
			this.g.drawImage(this.little(ref), x + (key ? 9 : 4), y + 4, TILE / 4, TILE / 4);
			this.g.globalAlpha = 1;
		}
		if (key) this.say(key, x + 2, y + 10, 10, LIT);
		this.say(String(much), x + w - 2, y + BAR - 5, 12, much ? ink : DIM, 'right');
	}

	/** What is at hand, at the foot on the right: the nine spells, and over them the one chosen and what is used up. */
	private things(v: View, right: number, low: number): void {
		const left = right - ROWS_WIDE;
		const [spells, over] = [low - BAR, low - BAR * 2 - 3];
		this.box(left - 5, over - 5, ROWS_WIDE + 10, low - over + 10, '#0b0705');
		this.box(left - 4, over - 4, ROWS_WIDE + 8, low - over + 8, '#6e5026');
		this.box(left - 4, over - 4, ROWS_WIDE + 7, 1, '#e6c680');
		this.box(left - 4, over - 4, 1, low - over + 7, '#e6c680');
		this.box(left - 3, over - 3, ROWS_WIDE + 6, low - over + 6, '#0b0705');
		this.box(left - 2, over - 2, ROWS_WIDE + 4, low - over + 4, '#1c1410');
		if (v.slots) numbered(this, left, spells, v.slots, v.spell.of);
		else for (let i = 0; i < 9; i++) this.box(left + i * 25, spells, BAR, BAR, '#0d0907');
		let x = right;
		const pocket = (w: number, key: string, ref: Ref, much: number, ink?: string) => this.pocket((x -= w), over, w, key, ref, much, ink);
		pocket(50, '', 'coin', v.coin);
		x -= 1;
		pocket(44, 'H', 'potion', v.potion);
		x -= 1;
		if (v.arrows !== null) pocket(42, '', 'arrow', v.arrows, v.tipped ? TIPPED[v.tipped] : undefined);
		else this.box((x -= 42), over, 42, BAR, '#0d0907');
		x -= 1;
		const { of, cost, can, rests } = v.spell;
		this.box(left, over, x - left, BAR, LIT);
		this.box(left + 1, over + 1, x - left - 2, BAR - 2, '#2c2018');
		this.say('Q', left + 5, over + 17, 13, LIT);
		this.stamp(stamp(of, can), left + 22, over + 4);
		if (rests) this.say(`${rests}s`, x - 5, over + 17, 13, LIT, 'right');
		else if (cost) this.say(String(cost), x - 5, over + 17, 13, can ? '#5f8de0' : '#e0604c', 'right');
		this.say(titled(of), right, over - 10, 13, v.choosing ? LIT : BONE, 'right');
	}

	/** A panel with its foot at `foot`. */
	private talk(talk: Talk, width: number, foot: number): void {
		const { wide, high, lines, size, more, choices } = laid(talk, width, foot, (...of) => this.wrap(...of));
		const [x, y] = [Math.round((width - wide) / 2), Math.round(foot - high)];
		this.panel(x, y, wide, high, '#17110d');
		this.say(talk.name, x + 14, y + 21, 15, LIT);
		lines.forEach((l, i) => this.say(l, x + 14, y + 42 + i * 19, 14));
		for (const { key, at, lines } of choices) {
			lines.forEach((l, i) => this.say(l, x + 34, y + at + i * more, size, BONE));
			this.say(key, x + 16, y + at, size, LIT);
		}
	}

	/** What is chosen from, with a stud in each corner. */
	private plate(x: number, y: number, w: number, h: number, lit: boolean): void {
		this.box(x - 1, y - 1, w + 2, h + 2, '#0b0705');
		this.box(x, y, w, h, lit ? BRASS : '#6e5026');
		this.box(x, y, w - 1, 1, lit ? '#f6e2a8' : BRASS);
		this.box(x, y, 1, h - 1, lit ? '#f6e2a8' : BRASS);
		this.box(x + 1, y + 1, w - 2, h - 2, '#0b0705');
		this.box(x + 2, y + 2, w - 4, h - 4, lit ? '#2c2018' : '#17110d');
		for (const cx of [x + 1, x + w - 4]) for (const cy of [y + 1, y + h - 4]) this.box(cx, cy, 3, 3, lit ? LIT : BRASS);
	}

	/** A screen with lines to choose from; `alone` with nothing behind it. */
	screen({ screen, on, side }: Pick<Picker, 'screen' | 'on' | 'side'>, width: number, height: number, alone = false): void {
		this.sized(width, height);
		if (alone) this.g.clearRect(0, 0, width, height);
		this.box(0, 0, width, height, alone ? 'rgba(8,6,5,0.35)' : 'rgba(8,6,5,0.72)');
		const middle = Math.round(width / 2);
		const at = places(screen, width, height);
		this.say(screen.heading, middle, at.heading, screen.home ? 52 : 30, LIT, 'middle');
		if (screen.foot) this.say(screen.foot, width - 12, height - 10, 11, DIM, 'right');
		if (screen.note) this.say(screen.note, middle, at.heading + 20, 12, BONE, 'middle');
		else rule(middle - 110, at.heading + 12, 220, this.paint);
		if (screen.lines?.length) this.box(middle - 230, at.lines - 4, 460, screen.lines.length * LINE + 8, 'rgba(8,6,5,0.6)');
		screen.lines?.forEach(({ name, by }, i) => {
			this.say(name, middle - SPLIT - 6, at.lines + 10 + i * LINE, 11, LIT, 'right');
			this.say(by, middle - SPLIT + 6, at.lines + 10 + i * LINE, 10, BONE);
		});
		if (screen.keys)
			KEYS().forEach(([key, what], i) => {
				this.say(key, middle - 34, at.keys + 14 + i * KEY, 14, LIT, 'right');
				this.fit(what, middle - 18, at.keys + 14 + i * KEY, 14, width - middle + 8);
			});
		screen.rows.forEach((row, i) => {
			const { x, y, w, h, side: end } = at.rows[i];
			const lit = i === on;
			this.plate(x, y, w, h, lit);
			if (row.card) {
				this.say(row.name, x + w / 2, y + 19, 15, lit && !side ? LIT : BONE, 'middle');
				const under = this.doll(row.card.worn, x + w / 2, y + 28);
				row.card.tells.forEach((text, n) => this.fit(text, x + 10, under + 15 + n * 13, 11, w - 20, n ? DIM : BONE));
				if (!end) return;
				this.box(end.x + 1, end.y, end.w - 2, 1, lit ? LIT : BRASS);
				return void this.say(row.side!.name, end.x + end.w / 2, end.y + 16, 12, lit && side ? '#e0604c' : DIM, 'middle');
			}
			if (row.value !== undefined) {
				this.say(row.name, x + 12, y + 17, 14, lit ? LIT : BONE);
				this.say(row.value, x + w - 12, y + 17, 14, lit ? BONE : DIM, 'right');
			} else if (row.more === undefined) this.say(row.name, middle, y + 17, 14, lit && !side ? LIT : BONE, 'middle');
			else {
				this.say(row.name, x + 12, y + 18, 15, lit && !side ? LIT : BONE);
				this.say(row.more, x + 12, y + 33, 11, DIM);
			}
			if (!end) return;
			this.box(end.x, end.y + 1, 1, h - 2, lit ? LIT : BRASS);
			this.say(row.side!.name, end.x + end.w / 2, y + 25, 12, lit && side ? '#e0604c' : DIM, 'middle');
		});
		if (screen.share !== undefined) this.bar(middle - 110, at.heading + 32, 220, 7, screen.share, BRASS, LIT);
	}

	/** What is written by the globes, which are drawn under this. */
	private globes(v: View, width: number): void {
		const names = { health: words('hud.health'), mana: words('hud.mana'), energy: words('hud.energy'), blood: words('hud.blood') };
		for (const { id, x, y, r } of own(v, width)) {
			const long = this.word(names[id as keyof typeof names], 11, DIM).width;
			this.say(names[id as keyof typeof names], x - long / 2, y + ABOUT(r) + 11, 11, BONE);
		}
		const [health] = own(v, width);
		this.say(String(Math.ceil(v.health)), health.x + 1, health.y + 6, 15, BONE, 'middle');
		party(v, width).forEach(({ x, y, r }, i) => {
			const ally = v.allies[i];
			const name = x + r + RIM + 7;
			const called = ally?.name ?? v.horse!.name;
			const long = this.say(called, name, y + 5, narrow(width) && !ally ? 10 : 13, ally ? '#9dbcf0' : BONE);
			// Which part of them is hurt, while any is.
			if (ally && Object.values(ally.parts).some((hurt) => hurt > 0)) this.figure(ally.parts, name + long + 6, y - 13, true);
		});
	}

	private map({ title, names }: NonNullable<View['map']>, width: number, height: number): void {
		for (const { x, y, text } of names) this.say(text, x, y, 12, BONE, 'middle');
		const wide = this.word(title, 22, LIT).width + 28;
		this.panel(Math.round((width - wide) / 2), 14, wide, 30, '#17110d');
		this.say(title, width / 2, 37, 22, LIT, 'middle');
		const hints: [string, string][] = [['M', words('chart.shut')], [words('keys.mouse'), words('chart.move')], [words('keys.wheel'), words('chart.nearer')], [words('keys.click'), words('chart.pin')]];
		// Where a pin would go in.
		const [cx, cy] = [Math.round(width / 2), Math.round(height / 2)];
		for (const [dx, dy, w, h] of [[-9, 0, 6, 1], [4, 0, 6, 1], [0, -9, 1, 6], [0, 4, 1, 6]]) {
			this.box(cx + dx - 1, cy + dy - 1, w + 2, h + 2, DARK);
			this.box(cx + dx, cy + dy, w, h, LIT);
		}
		this.box(8, height - 35, width - 16, 23, 'rgba(12,9,7,0.6)');
		let at = 22;
		for (const [key, does] of hints) {
			at += this.say(key, at, height - 20, 12, LIT) + 4;
			at += this.say(does, at, height - 20, 12) + 14;
		}
	}

	/** The window that is open, on a canvas of its own: the rest changes while it does not. */
	window(v: View, width: number, height: number): void {
		this.sized(width, height);
		this.g.clearRect(0, 0, width, height);
		if (v.menu) this.menu(v.menu, width, height);
		else if (v.book) page(this, v.book, width, height);
	}

	draw(v: View, width: number, height: number): void {
		const { g } = this;
		this.sized(width, height);
		g.clearRect(0, 0, width, height);
		const middle = Math.round(width / 2);
		if (v.fps !== null) this.say(words('hud.fps', { count: v.fps }), width - 16, 24, 12, DIM, 'right');
		if (v.dead) {
			this.say(words('hud.died'), middle, height / 2, 34, '#b02a20', 'middle');
			return;
		}
		if (v.rest) return this.screen(v.rest, width, height);
		if (v.map) return this.map(v.map, width, height);
		this.compass(v, middle);
		this.pinned(v, middle);
		const low = height - 16;
		this.globes(v, width);
		this.things(v, width - 16, low);
		this.chat(v.chat, low, Math.min(360, width * 0.45));

		if (v.menu || v.book) return;
		v.news.forEach((text, i) => this.say(text, width - 18, low - 84 - (v.news.length - 1 - i) * 18, 13, LIT, 'right'));

		if (v.drawn !== null) {
			// The marks close in as the string comes back.
			const [far, high] = [Math.round(5 + (1 - v.drawn) * 14), Math.round(height / 2)];
			for (const [x, y, w, h] of [[-far - 4, 0, 4, 1], [far + 1, 0, 4, 1], [0, -far - 4, 1, 4], [0, far + 1, 1, 4]]) this.box(middle + x, high + y, w, h, v.drawn > 0.97 ? LIT : BONE);
			this.box(middle, high, 1, 1, LIT);
		}
		const under = narrow(width) ? PUSHES : 0;
		if (v.boss) {
			// Between the two great globes.
			const wide = Math.min(250, width * 0.5);
			this.say(v.boss.name, middle, 49 + under, 16, LIT, 'middle');
			this.bar(middle - wide / 2, 57 + under, wide, 7, v.boss.left, RED, '#e0604c');
		}
		if (v.target) {
			const { name, ally, parts, left } = v.target;
			const top = under + (v.boss ? BOSS : 0);
			this.say(name, middle, 48 + top, 15, ally ? '#9dbcf0' : BONE, 'middle');
			if (!ally) this.bar(middle - 60, 56 + top, 120, 4, left, RED, '#e0604c');
			if (parts) this.figure(parts, middle + 74, 34 + top, ally);
		}
		if (v.talk) return this.talk(v.talk, width, height < 450 ? height - 10 : low - 84);
		const y = Math.round(height / 2);
		this.box(middle - 1, y - 1, 3, 3, DARK);
		this.box(middle, y, 1, 1, BONE);
		if (v.guard) {
			const { left, broken, shines } = v.guard;
			this.bar(middle - 32, y + 26, 64, 3, broken ? 1 : left, broken ? RED : shines ? LIT : BRASS, broken ? '#e0604c' : LIT);
		}
		// Under what is worked at, where that fills the middle of the view.
		const drop = v.work?.low ? Math.max(0, Math.min(96, height - y - 58 - v.prompts.length * 22)) : 0;
		if (v.work) {
			const { heat, band, done, flaws, shades: [low, mid, high] = ['#8a2a1c', '#f09030', '#fff0c0'] } = v.work;
			const [wide, x, top] = [160, middle - 80, y + 22 + drop];
			if (band?.high) this.bar(x, top, wide, 6, heat, heat > band.high ? high : heat >= band.low ? mid : low, LIT);
			for (const at of band?.high ? [band.low, band.high] : []) this.box(x + wide * at - 1, top - 5, 2, 16, LIT);
			this.bar(x, top + 16, wide, 3, done, BRASS, LIT);
			for (let k = 0; k < flaws; k++) this.box(x + wide + 12 + k * 7, top + 14, 5, 6, RED);
		}
		v.prompts.forEach(([key, what], i) => {
			const at = y + 62 + drop + i * 22;
			if (!key) return void this.say(what, middle - this.word(what, 14, BONE).width / 2, at, 14);
			const wide = this.word(key, 13, LIT).width + this.word(what, 14, BONE).width + 16;
			this.box(middle - wide / 2 - 3, at - 14, this.word(key, 13, LIT).width + 7, 19, DARK);
			this.box(middle - wide / 2 - 3, at + 4, this.word(key, 13, LIT).width + 7, 1, BRASS);
			const x = middle - wide / 2 + this.say(key, middle - wide / 2 + 1, at, 13, LIT) + 10;
			this.say(what, x, at, 14);
		});
	}
}
