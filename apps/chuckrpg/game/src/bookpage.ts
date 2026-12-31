import type { Game } from './game';
import { EMBLEM, stamp } from './emblems';
import { inside, shutter } from './frame';
import { NINE, SHOWS, put, type Quick } from './quick';
import { professiondb, spelldb } from './rows';
import type { Rect } from './screens';
import { sheet, type Pool, type Sheet } from './character';
import { level, needs, type Craft, type Skill } from './skill';
import { COSTS, GATHERS, RESTS, SPELLS, type Spell } from './sorcery';
import { BONE, BRASS, DARK, DIM, LIT, titled, type Face } from './ui';
import { STRIP, isLeaf, strip, tabAt, tabbed, type Leaf, type Tab } from './tabs';
import { trains } from './traits';
import { gloss, words, type Word } from './words';

type School = (typeof spelldb)[Spell]['school'];
/** The book while it is open: which leaf, whose spells are shown, and where the pointer is, in the picture's pixels. */
export interface Open {
	leaf: Leaf;
	school: School;
	x: number;
	y: number;
}

const TINTS: Record<School, string> = { blood: '#c4485a', fire: '#e0803c', holy: '#e0c068', ice: '#7cbce0', lightning: '#9c98f0', poison: '#8cc040', earth: '#b89058', arcane: '#b088e8', wind: '#8cc0b4', none: '#a0a4ac', shadow: '#54b894' };

/** The page, in pixels: its size at most, what is kept clear about it and within, the height of a school, a spell and a profession, and how far apart lines to be read are. */
const PAGE = { w: 600, h: 342, clear: 8, pad: 12 };
const SCHOOL = 18;
const ROW = 22;
const CRAFT = 27;
const LINE = 13;
/** How high what is spent, the name of a group and one of its numbers are on the sheet. */
const POOL = 34;
const HEAD = 18;
const STAT = 15;
/** How wide the list of schools is. */
const LIST = 112;
/** How wide a column of figures is beside a spell. */
const FIGURE = 34;
/** How far apart the numbered places are, and how large each is. */
const PLACE = 25;
const CELL = 24;
/** How many professions there is room for under one another. */
const UNDER = 9;

/** Spells by their schools, each school where its first spell is. */
export function schools(spells: readonly Spell[] = SPELLS): { school: School; spells: Spell[] }[] {
	const all = new Map<School, Spell[]>();
	for (const s of spells) all.set(spelldb[s].school, [...(all.get(spelldb[s].school) ?? []), s]);
	return [...all].map(([school, spells]) => ({ school, spells }));
}

/** Where all of the book is in a picture so large. */
export function pages(width: number, height: number, crafts: number, school: School) {
	const w = Math.min(PAGE.w, width - PAGE.clear * 2);
	const [x, y] = [Math.round((width - w) / 2), Math.round((height - PAGE.h) / 2)];
	const left = x + PAGE.pad;
	const half = Math.floor((w - PAGE.pad * 3) / 2);
	const column = (i: number) => left + i * (half + PAGE.pad);
	const tabs = strip({ x, y, w, h: PAGE.h });
	const top = y + STRIP + 15;
	const all = schools();
	const heads: (Rect & { school: School })[] = all.map((a, i) => ({ school: a.school, x: left, y: top + i * SCHOOL, w: LIST, h: SCHOOL }));
	const beside = left + LIST + PAGE.pad;
	const wide = x + w - PAGE.pad - beside;
	const spells: (Rect & { of: Spell })[] = (all.find((a) => a.school === school)?.spells ?? []).map((of, i) => ({ of, x: beside, y: top + i * ROW, w: wide, h: ROW }));
	const under = crafts > UNDER ? Math.ceil(crafts / 2) : crafts;
	const rows: Rect[] = Array.from({ length: crafts }, (_, i) => ({ x: column(Math.floor(i / under)), y: y + 36 + (i % under) * CRAFT, w: crafts > UNDER ? half : w - PAGE.pad * 2, h: CRAFT }));
	const places: Rect[] = Array.from({ length: NINE }, (_, i) => ({ x: left + i * PLACE, y: y + PAGE.h - CELL - 6, w: CELL, h: CELL }));
	return { x, y, w, h: PAGE.h, shut: shutter({ x, y, w, h: PAGE.h }), left, beside, wide, tabs, top, heads, spells, rows, places, column, half, reads: { spells: places[0].y - 2 * LINE + 9, skills: y + PAGE.h - 48, sheet: y + PAGE.h - 24 } };
}

type On = 'shut' | { tab: Tab } | { school: School } | { spell: Spell } | { place: number } | { craft: number } | { stat: number } | null;

/** Where all of the sheet is: what is spent on the left, and each group on its own side. */
export function laid({ pools, groups }: Sheet, { column, half, y }: ReturnType<typeof pages>) {
	const top = y + 40;
	const rects: Rect[] = pools.map((_, i) => ({ x: column(0), y: top + i * POOL, w: half, h: POOL }));
	const at = [top + pools.length * POOL + 4, top];
	const heads = groups.map(({ stats, on: to }) => {
		const head = { x: column(to), y: at[to], w: half, h: HEAD };
		rects.push(...stats.map((_, i) => ({ x: column(to), y: head.y + HEAD + i * STAT, w: half, h: STAT })));
		at[to] += HEAD + stats.length * STAT + 6;
		return head;
	});
	return { rects, heads };
}

/** What the pointer is on. */
export function onto({ leaf, school, x, y }: Open, width: number, height: number, crafts: number, of?: Sheet): On {
	const at = pages(width, height, crafts, school);
	if (inside(at.shut, x, y)) return 'shut';
	const tab = tabAt(at.tabs, x, y);
	if (tab) return { tab };
	if (leaf === 'skills') {
		const craft = at.rows.findIndex((r) => inside(r, x, y));
		return craft < 0 ? null : { craft };
	}
	if (leaf === 'sheet') {
		const stat = of ? laid(of, at).rects.findIndex((r) => inside(r, x, y)) : -1;
		return stat < 0 ? null : { stat };
	}
	const head = at.heads.find((r) => inside(r, x, y));
	if (head) return { school: head.school };
	const spell = at.spells.find((r) => inside(r, x, y));
	if (spell) return { spell: spell.of };
	const place = at.places.findIndex((r) => inside(r, x, y));
	return place < 0 ? null : { place };
}

/** What a profession teaches next, and at which level, or null if there is nothing more. */
export function teaches({ actions = [], unlocks = [] }: Craft, now: number): { level: number; what: string } | null {
	const all = [...actions.map((a) => ({ level: a.required_level, what: a.name })), ...unlocks.map((u) => ({ level: u.level, what: actions.find((a) => a.ref === u.action_ref)?.name ?? u.description ?? '' }))];
	return all.filter((a) => a.level > now && a.what).reduce<{ level: number; what: string } | null>((a, b) => (a && a.level <= b.level ? a : b), null);
}

/** How far someone with so much experience is in a profession: `share` of the way to the next level, of which they have `had` of `wants`. */
export function standing(craft: Craft, xp: number) {
	const now = level(craft, xp);
	const [from, to] = [needs(craft, now), needs(craft, now + 1)];
	const most = now >= craft.max_level;
	return { name: craft.name, description: craft.description ?? '', level: now, share: most ? 1 : Math.max(0, xp - from) / Math.max(1, to - from), had: Math.floor(xp - from), wants: most ? 0 : to - from, next: teaches(craft, now) };
}

const CRAFTS = Object.entries(professiondb) as unknown as [Skill, Craft][];

/** A spell at its number: whether there is mana for it, and how much of its rest is left, 0 to 1. */
export type Slotted = { of: Spell; can: boolean; rests: number } | null;
const slotted = ({ mana, rests }: Pick<Game, 'mana' | 'rests'>, of: Spell | null, rage?: Game['rage']): Slotted => of && (of === 'enrage' && rage ? { of, can: rage.full, rests: 1 - rage.now } : { of, can: mana.now >= COSTS[of], rests: RESTS[of] ? (rests[of] ?? 0) / RESTS[of] : 0 });
export const slots = (game: Pick<Game, 'mana' | 'rests' | 'quick'> & { rage?: Game['rage'] }): Slotted[] => game.quick.map((s) => slotted(game, s, game.rage));

export interface BookView {
	leaf: Leaf;
	school: School;
	on: On;
	chosen: Spell;
	spells: Slotted[];
	slots: Slotted[];
	skills: (ReturnType<typeof standing> & { of: Skill })[];
	sheet: Sheet | null;
}

/** What is to be drawn of the book, or null while it is shut. */
export function book(game: Game): BookView | null {
	const { book: open, stage } = game;
	if (!open) return null;
	const { width, height } = stage.canvas;
	const own = open.leaf === 'sheet' ? sheet(game) : null;
	return {
		leaf: open.leaf,
		school: open.school,
		on: onto(open, width, height, CRAFTS.length, own ?? undefined),
		chosen: game.spell,
		spells: open.leaf === 'spells' ? SPELLS.map((s) => slotted(game, s, game.rage)) : [],
		slots: open.leaf === 'spells' ? slots(game) : [],
		skills: open.leaf === 'skills' ? CRAFTS.map(([skill, craft]) => ({ ...standing(craft, game.skills.xp[skill] ?? 0), of: skill })) : [],
		sheet: own,
	};
}

type Has = Pick<Game, 'book' | 'choosing' | 'quick' | 'spell'> & { stage: { canvas: { width: number; height: number } } };

/** Chooses what is at a number, and shows them all for a while. */
export function choose(game: Pick<Has, 'choosing' | 'quick' | 'spell'>, at: number): void {
	game.choosing = SHOWS;
	game.spell = game.quick[at] ?? game.spell;
}

/** Opens the book at a leaf with the pointer in its middle, turns to that leaf, or shuts it if it is at it. */
export function turnTo(game: Has, leaf: Leaf): void {
	const { width, height } = game.stage.canvas;
	if (!game.book) game.book = { leaf, school: spelldb[game.spell].school, x: width / 2, y: height / 2 };
	else if (game.book.leaf === leaf) game.book = null;
	else game.book.leaf = leaf;
}

/** Turns to the school `by` further down the list, round from its end to its start. */
function turns(book: Open, by: number): void {
	const all = schools();
	const at = all.findIndex((s) => s.school === book.school);
	book.school = all[(at + by + all.length) % all.length].school;
}

/** Chooses a spell and turns to where it is. */
function picks(game: Has, spell: Spell | null): void {
	if (!spell || !game.book) return;
	game.spell = spell;
	game.book.school = spelldb[spell].school;
}

/** A key while the book is open. */
export function leafs(game: Has, code: string): void {
	if (!game.book) return;
	if (/^(Tab|KeyE)$/.test(code)) return void (game.book = null);
	if (game.book.leaf === 'spells' && /^(ArrowUp|ArrowDown|KeyW|KeyS)$/.test(code)) return turns(game.book, /Up|W/.test(code) ? -1 : 1);
	if (!/^Digit[1-9]$/.test(code) || game.book.leaf !== 'spells') return;
	const at = Number(code[5]) - 1;
	const on = onto(game.book, game.stage.canvas.width, game.stage.canvas.height, CRAFTS.length);
	const spell = on && on !== 'shut' && ('spell' in on ? on.spell : 'place' in on ? game.quick[on.place] : null);
	if (spell) game.quick = put(game.quick, spell, at);
	else picks(game, game.quick[at]);
}

/** Whether pressing what the pointer is on does anything. */
export function presses({ book, quick, stage }: Has): boolean {
	const on = book && onto(book, stage.canvas.width, stage.canvas.height, CRAFTS.length);
	return !!on && (on === 'shut' || !('craft' in on || ('place' in on && !quick[on.place])));
}

/** Chooses or turns to what the pointer is on. Returns the page that is asked for, if it is none of the book's. */
export function press(game: Has): Tab | void {
	if (!game.book) return;
	const on = onto(game.book, game.stage.canvas.width, game.stage.canvas.height, CRAFTS.length);
	if (!on) return;
	if (on === 'shut') game.book = null;
	else if ('tab' in on) {
		if (!isLeaf(on.tab)) return on.tab;
		game.book.leaf = on.tab;
	}
	else if ('school' in on) game.book.school = on.school;
	else if ('spell' in on) game.spell = on.spell;
	else if ('place' in on) picks(game, game.quick[on.place]);
}

export function glide({ book, stage }: Has, dx: number, dy: number): void {
	if (!book) return;
	book.x = Math.max(0, Math.min(stage.canvas.width - 1, book.x + dx));
	book.y = Math.max(0, Math.min(stage.canvas.height - 1, book.y + dy));
}

const seconds = (s: number) => `${Math.round(s * 10) / 10}s`;
const MANA = '#5f8de0';
const INKS: Record<Pool['of'], string> = { health: '#d8301f', mana: '#3f78e8', energy: '#86bc3c', rage: '#e0803c' };

/** The numbered places, the first at `x`, `y`. */
export function places(face: Face, x: number, y: number, all: readonly Slotted[], chosen: Spell, on = -1): void {
	all.forEach((s, i) => {
		const at = x + i * PLACE;
		const lit = s?.of === chosen;
		face.box(at, y, CELL, CELL, lit ? LIT : i === on ? BRASS : '#3a2c20');
		face.box(at + 1, y + 1, CELL - 2, CELL - 2, lit ? '#2c2018' : '#0d0907');
		if (s) {
			face.stamp(stamp(s.of, s.can), at + 6, y + 5);
			face.box(at + 1, y + 1, CELL - 2, Math.ceil((CELL - 2) * s.rests), 'rgba(8,6,5,0.72)');
		}
		face.say(String(i + 1), at + 2, y + 10, 9, lit ? LIT : DIM);
	});
}
/** How many steps the shade over one at rest goes down in. */
export const SHADE = CELL - 2;
/** How wide they all are. */
export const ROWS_WIDE = PLACE * (NINE - 1) + CELL;

function spells(face: Face, { on, chosen, school: shown, spells: all, slots: nine }: BookView, at: ReturnType<typeof pages>): void {
	const { beside, wide, top, left } = at;
	const heads = [words('book.mana'), words('book.rest'), words('book.gathers')];
	heads.forEach((h, i) => face.fit(h, beside + wide - 4 - (2 - i) * FIGURE, top - 4, 10, FIGURE - 4, DIM, 'right'));
	const held = schools();
	for (const { school, x, y, w, h } of at.heads) {
		const here = school === shown;
		if (here || (on && on !== 'shut' && 'school' in on && on.school === school)) face.box(x, y, w, h - 1, '#2c2018');
		face.box(x, y, here ? 3 : 1, h - 1, TINTS[school]);
		const many = face.say(String(held.find((s) => s.school === school)!.spells.length), x + w - 4, y + 13, 10, DIM, 'right');
		face.fit(words(`book.schools.${school}`), x + 8, y + 13, 12, w - many - 16, here || spelldb[chosen].school === school ? TINTS[school] : DIM);
	}
	face.box(left + LIST + 5, top, 1, at.heads.length * SCHOOL, '#3a2c20');
	const pointed = on && on !== 'shut' && ('spell' in on ? on.spell : 'place' in on ? (nine[on.place]?.of ?? null) : null) || null;
	for (const { of, x, y, w, h } of at.spells) {
		const s = all[SPELLS.indexOf(of)]!;
		const lit = of === chosen;
		if (lit || of === pointed) {
			face.box(x, y, w, h, lit ? BRASS : '#3a2c20');
			face.box(x + 1, y + 1, w - 2, h - 2, of === pointed ? '#2c2018' : '#211813');
		}
		face.stamp(stamp(of, s.can), x + 4, y + 3);
		const number = nine.findIndex((n) => n?.of === of);
		if (number >= 0) face.say(String(number + 1), x + 23, y + 15, 10, LIT);
		face.fit(titled(of), x + 34, y + 15, 12, w - 38 - FIGURE * 3, lit ? LIT : BONE);
		const figures = [[COSTS[of] ? String(COSTS[of]) : '-', s.can ? MANA : '#a3231c'], [RESTS[of] ? seconds(RESTS[of]) : '-', s.rests ? LIT : BONE], [seconds(GATHERS[of]), BONE]];
		figures.forEach(([text, ink], i) => face.say(text, x + w - 4 - (2 - i) * FIGURE, y + 15, 11, ink, 'right'));
	}
	face.wrap(gloss(spelldb[pointed ?? chosen].description).replace(/\s+/g, ' '), 11, at.w - 24).slice(0, 2).forEach((line, i) => face.say(line, left, at.reads.spells + i * LINE, 11, pointed ? BONE : DIM));
	const { x, y } = at.places[0];
	places(face, x, y, nine, chosen, on && on !== 'shut' && 'place' in on ? on.place : -1);
	const from = x + ROWS_WIDE + 10;
	const hints = [['1-9', words('book.put')], [words('keys.click'), words('book.choose')]];
	hints.forEach(([key, does], i) => face.fit(does, from + face.say(key, from, y + 10 + i * LINE, 11, LIT) + 4, y + 10 + i * LINE, 11, at.x + at.w - 34 - from, DIM));
}

function skills(face: Face, { on, skills: all }: BookView, at: ReturnType<typeof pages>): void {
	const pointed = on && on !== 'shut' && 'craft' in on ? on.craft : 0;
	all.forEach((s, i) => {
		const { x, y, w, h } = at.rows[i];
		if (i === pointed) face.box(x, y, w, h - 1, '#2c2018');
		const wide = face.say(words('book.level', { level: s.level }), x + w - 4, y + 11, 11, LIT, 'right');
		face.fit(gloss(s.name), x + 4, y + 11, 12, w - wide - 14, i === pointed ? LIT : BONE);
		face.box(x + 4, y + 13, w - 8, 5, DARK);
		face.box(x + 5, y + 14, w - 10, 3, '#3a2c20');
		face.box(x + 5, y + 14, Math.round((w - 10) * s.share), 3, LIT);
		face.fit(s.next ? words('book.next', { level: s.next.level, what: gloss(s.next.what) }) : s.wants ? '' : words('book.most'), x + 4, y + 27, 10, w - 8, DIM);
	});
	const s = all[pointed];
	if (!s) return;
	face.say(s.wants ? words('book.xp', { had: s.had, wants: s.wants, level: s.level + 1 }) : words('book.whole'), at.left, at.reads.skills, 11, LIT);
	const by = trains(s.of);
	if (by) face.say(words('book.trains', { trait: words(`traits.${by}` as Word) }), at.x + at.w - 12, at.reads.skills, 11, DIM, 'right');
	if (s.description) face.wrap(gloss(s.description).replace(/\s+/g, ' ').trim(), 11, at.w - 24).slice(0, 3).forEach((line, i) => face.say(line, at.left, at.reads.skills + (i + 1) * LINE, 11));
}

function character(face: Face, { on, sheet: own }: BookView, at: ReturnType<typeof pages>): void {
	if (!own) return;
	const { rects, heads } = laid(own, at);
	const pointed = on && on !== 'shut' && 'stat' in on ? on.stat : 0;
	own.pools.forEach((p, i) => {
		const { x, y, w, h } = rects[i];
		if (i === pointed) face.box(x, y, w, h - 1, '#2c2018');
		const wide = face.say(p.much, x + w - 4, y + 11, 12, LIT, 'right');
		face.fit(p.name, x + 4, y + 11, 12, w - wide - 14, i === pointed ? LIT : BONE);
		face.box(x + 4, y + 14, w - 8, 6, DARK);
		face.box(x + 5, y + 15, w - 10, 4, '#2c2118');
		face.box(x + 5, y + 15, Math.round((w - 10) * p.share), 4, INKS[p.of]);
		face.fit(p.back, x + 4, y + 30, 10, w - 8, DIM);
	});
	let n = own.pools.length;
	own.groups.forEach(({ name, stats }, i) => {
		const head = heads[i];
		face.say(name, head.x + 4, head.y + 13, 14, LIT);
		face.box(head.x + 4, head.y + HEAD - 2, head.w - 8, 1, '#3a2c20');
		for (const s of stats) {
			const { x, y, w, h } = rects[n];
			if (n === pointed) face.box(x, y, w, h, '#2c2018');
			const wide = face.say(s.much, x + w - 4, y + 11, 12, LIT, 'right');
			face.fit(s.name, x + 4, y + 11, 12, w - wide - 14, n === pointed ? LIT : BONE);
			n++;
		}
	});
	const { why } = [...own.pools, ...own.groups.flatMap((g) => g.stats)][pointed] ?? own.pools[0];
	face.wrap(why, 11, at.w - 24).slice(0, 2).forEach((line, i) => face.say(line, at.left, at.reads.sheet + i * LINE, 11));
}

/** Draws the book over the picture. */
export function page(face: Face, v: BookView, width: number, height: number): void {
	const at = pages(width, height, v.skills.length || CRAFTS.length, v.school);
	face.box(0, 0, width, height, 'rgba(8,6,5,0.55)');
	face.panel(at.x, at.y, at.w, at.h, '#17110d');
	tabbed(face, at.tabs, v.leaf, v.on && v.on !== 'shut' && 'tab' in v.on ? v.on.tab : null);
	if (v.leaf === 'spells') spells(face, v, at);
	else if (v.leaf === 'sheet') character(face, v, at);
	else skills(face, v, at);
	face.cross(at.shut, v.on === 'shut');
}
