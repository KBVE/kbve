/** An account's characters, which the server has too: the browser's are played, and these keep the two the same. */
import { holder, token } from './account';
import { CELL } from './dungeon';
import type { Game } from './game';
import { written } from './health';
import { erase, guests, high, keep, laid, madeAt, open, owned, read, SHARED, SLOTS, write, type Save } from './save';
import { listed } from './strays';
import { mend, PAGE, tally, type Deed, type Sheet } from './tally';
import { wakes } from './wakes';
import { Warren } from './warren';
import { words } from './words';

/** What the server had in a slot when it was last heard of: its revision, and when that save was made, null for none. `gone` once it is erased here, until the server has done so too. */
interface Seen {
	revision: number;
	when: number | null;
	gone?: boolean;
	/** Whether it is a guest's that the account is yet to be given. */
	adopts?: boolean;
	/** Whether the player was asked which of two is to stand, until the server has what they chose: no clock decides that. */
	asked?: boolean;
	/** When the save here was made, if that is one the server had, and only put right by the sheet since. */
	mended?: number;
}
interface Kept {
	slot: number;
	revision: number;
	save: Save | null;
	/** What the zone holds of them, and when that last changed, by the server's clock. */
	sheet?: Sheet | null;
	sheet_ms?: number | null;
	/** Whether that is only what the save comes to, and will be made of the next one until they are first played. */
	fresh?: boolean;
}

type Made = Pick<Save, 'played' | 'told' | 'when'>;
/** Whether two saves are known to be of different pages, which may have made them in the same millisecond. */
const apart = (a: Made, b: Made): boolean => !!a.told && !!b.told && a.told[0] !== b.told[0];

/** Whether nothing of a save here was played that the server has not had. */
const unplayed = (here: Made, seen: Seen | undefined): boolean => !seen?.asked && here.played !== undefined && here.when === seen?.mended;

export type Does = 'nothing' | 'send' | 'take' | 'ask';
/** What is to be done about a slot that has `here` in this browser and `there` on the server. Where both went on since, the later one stands, but for one the player was asked of, which the page that is given the seat asks of again. */
export function settle(here: Save | null, seen: Seen | undefined, there: Pick<Kept, 'revision' | 'save'>): Does {
	const when = here ? (here.when ?? 0) : null;
	const changed = here ? !seen || when !== seen.when : !!seen?.gone;
	if (there.revision === (seen?.revision ?? 0)) {
		// The one before the last is read when that is spoiled.
		if (here && seen?.when != null && when! < seen.when) return 'take';
		return changed ? 'send' : here || !there.save ? 'nothing' : 'take';
	}
	if (!changed || (here && unplayed(here, seen))) return 'take';
	if (!here) return there.save ? 'take' : 'nothing';
	if (seen?.asked && there.save && (when !== (there.save.when ?? 0) || apart(here, there.save))) return 'ask';
	return !there.save || when! > (there.save.when ?? 0) ? 'send' : 'take';
}

const seenAt = (of: string) => `psx.seen.${of}`;
const ADOPTED = 'psx.adopted';
const local = () => open(() => localStorage);

/** Null where this browser has never heard from the server about them. */
function seen(of: string): Record<number, Seen> | null {
	try {
		return JSON.parse(local()?.getItem(seenAt(of)) ?? 'null');
	} catch {
		return null;
	}
}
function see(of: string, slot: number | null, now?: Seen): void {
	try {
		local()?.setItem(seenAt(of), JSON.stringify({ ...seen(of), ...(slot !== null && { [slot]: now }) }));
	} catch {
		// What is not noted is looked at again the next time.
	}
}
/** Whether the characters of whoever is signed in are known here, if only as they last were. */
export const heard = (): boolean => !!owned() && seen(owned()!) !== null;

/** What is known of the zone's character in each slot: the pages that have played it, null until it has told them all, and whether its sheet is still `fresh`. */
interface Known {
	pages: number[] | null;
	fresh?: boolean;
}
const knownAt = (of: string) => `psx.known.${of}`;
function known(of: string): Record<number, Known | undefined> {
	try {
		return JSON.parse(local()?.getItem(knownAt(of)) ?? '{}');
	} catch {
		return {};
	}
}
function know(of: string, slot: number, now: Known): void {
	try {
		local()?.setItem(knownAt(of), JSON.stringify({ ...known(of), [slot]: now }));
	} catch {
		// The first answer of the zone's then says who has played it, which an older list would not.
		local()?.removeItem(knownAt(of));
	}
}

/** A page that goes away may leave a request behind only up to so large. */
const BEHIND = 60_000;
const WITHIN = 15_000;
async function ask(path: string, method = 'GET', body?: string): Promise<Response> {
	const has = await token();
	// Another page may have signed in as someone else.
	if (!has || holder(has) !== owned()) throw new Error('they are not signed in');
	return fetch(`./saves${path}`, { method, body, headers: { authorization: `Bearer ${has}` }, cache: 'no-store', keepalive: !!body && body.length < BEHIND, signal: AbortSignal.timeout(WITHIN) });
}

/** All the server has, with its times by this browser's clock. */
async function list(): Promise<Kept[]> {
	const reply = await ask('');
	if (!reply.ok) throw new Error(`the server said ${reply.status}`);
	const ahead = Date.parse(reply.headers.get('date') ?? '') - Date.now() || 0;
	const { saves } = (await reply.json()) as { saves: Kept[] };
	return saves.map((s) => (s.sheet_ms ? { ...s, sheet_ms: s.sheet_ms - ahead } : s));
}
const found = (all: Kept[], slot: number): Omit<Kept, 'slot'> => all.find((s) => s.slot === slot) ?? { revision: 0, save: null };

/** Has the server take a slot as it is here. Where another page has been there since and went on for longer, that is left to stand, for `sync` to fetch. `plain` is not for the page that plays it. */
async function send(of: string, slot: number, plain = true): Promise<void> {
	for (let tries = 0; tries < 3; tries++) {
		if (owned() !== of || (!plain && off(slot))) return;
		const save = read(slot);
		const was = seen(of)?.[slot];
		if (!was?.gone && (!save || was?.when === (save.when ?? 0))) return;
		// The one before goes first, or a new one in its slot would be given what that had.
		const puts = was?.gone ? null : save;
		const reply = await ask(`/${slot}?revision=${was?.revision ?? 0}&page=${PAGE}${puts && was?.adopts ? '&adopts=1' : ''}`, puts ? 'PUT' : 'DELETE', puts ? JSON.stringify(puts) : undefined);
		if (!reply.ok && reply.status !== 409) throw new Error(`the server said ${reply.status}`);
		const { revision } = (await reply.json()) as { revision: number };
		if (reply.ok && !puts) {
			see(of, slot, { revision, when: null });
			tries--;
			continue;
		}
		if (reply.ok) {
			// It may have been erased meanwhile, which goes after this.
			const gone = !!seen(of)?.[slot]?.gone;
			return see(of, slot, { revision, when: gone ? null : (save!.when ?? 0), ...(gone && { gone }) });
		}
		const mine = !kept.halted && plays?.of === of && plays.slot === slot;
		// It is where it was thought to be, but another page has been given the seat.
		if (revision === (was?.revision ?? 0)) return mine ? halts() : undefined;
		const there = found(await list(), slot);
		if (mine && strange(there.save)) return plays!.sure ? halts() : splits(there.revision);
		if (settle(save, was, there) !== 'send') return;
		see(of, slot, { when: null, ...seen(of)?.[slot], revision: there.revision });
	}
	throw new Error('another page keeps writing');
}

/** Makes this browser's characters and the server's the same. Rejects if the server cannot be reached. Where another page saves meanwhile, it is gone round again, up to `tries` times in all. */
export async function sync(tries = 3): Promise<void> {
	const of = owned();
	if (!of) return;
	await last;
	const saves = await list();
	if (owned() !== of) return;
	see(of, null);
	const slots = Array.from({ length: SLOTS }, (_, i) => i);
	const store = local();
	// Whoever played before there were accounts to keep them brings their characters, but only the first here to sign in, and once.
	if (!saves.length && !store?.getItem(ADOPTED) && slots.every((i) => !read(i))) {
		const had = slots.map((i) => guests(i));
		had.forEach((save, i) => save && write(save, i) && see(of, i, { revision: 0, when: null, adopts: true }));
		if (had.some(Boolean)) store?.setItem(ADOPTED, of);
	}
	let again = false;
	for (const slot of slots) {
		let there = found(saves, slot);
		const here = read(slot);
		const was = seen(of)?.[slot];
		const does = settle(here, was, there);
		if (does === 'ask') continue;
		if (does === 'take') {
			if (!there.save || was?.gone) empties(slot);
			if (there.save && !write(there.save, slot)) throw new Error('there is no room for it here');
			see(of, slot, { revision: there.revision, when: there.save ? (there.save.when ?? 0) : null });
		}
		// Until the one before is gone there too, the sheet is that one's.
		const theirs = !was?.gone || does === 'take';
		if (there.fresh && theirs && does !== 'nothing') {
			if (does === 'send') {
				see(of, slot, { when: null, ...seen(of)?.[slot], revision: there.revision });
				await send(of, slot);
				there = found(await list(), slot);
				if (there.revision !== seen(of)?.[slot]?.revision) {
					again = true;
					continue;
				}
			}
			// The sheet is made of a save that has all of it.
			owe(slot, []);
		}
		// Until the zone has filled the bags, which it does of the save it has, none goes that has what it is still to be told of them.
		const bare = !!there.sheet && !there.sheet.bags;
		if (theirs && (there.sheet || was?.adopts)) know(of, slot, { pages: there.sheet?.pages?.map(([page]) => page) ?? [], fresh: (there.fresh ?? !!was?.adopts) || bare });
		const [had, now] = [read(slot), seen(of)?.[slot]];
		const plain = !!had && !now?.asked && (unplayed(had, now) || JSON.stringify(had) === JSON.stringify(there.save));
		const right = there.sheet && theirs && rights(slot, there.sheet, there.sheet_ms ?? 0);
		if (does !== 'send' && !right) continue;
		see(of, slot, { when: null, ...now, revision: there.revision, ...(does === 'send' && !here && { gone: true }), ...(right && plain && { mended: read(slot)!.when }) });
		await send(of, slot);
		const left = read(slot);
		again ||= !!left && unplayed(left, seen(of)?.[slot]);
	}
	if (again && tries > 1) await sync(tries - 1);
}

type Owed = [page: number, deeds: Deed[]][];
const owedAt = (of: string, slot: number) => `psx.owes.${of}.${slot}`;
function owed(slot: number): Owed {
	try {
		return JSON.parse(local()?.getItem(owedAt(owned()!, slot)) ?? '[]');
	} catch {
		return [];
	}
}
/** Returns whether it is there now. */
function owe(slot: number, all: Owed): boolean {
	const [store, at] = [local(), owedAt(owned()!, slot)];
	const some = all.filter(([, deeds]) => deeds.length);
	try {
		if (some.length) store?.setItem(at, JSON.stringify(some));
		else store?.removeItem(at);
		return !!store;
	} catch {
		// They are still sent for as long as this page is there.
		return false;
	}
}
/** What a deed is known by, whichever page did it. */
const called = ({ page, seq }: Deed): string => `${page}.${seq}`;
/** What was done with a character of an account by pages before this one that the zone never said is on its disk. */
export const owing = (slot: number): Deed[] => (owned() ? owed(slot).flatMap(([, deeds]) => deeds) : []);

/** How much later than its save a sheet has to be to be the one that is gone on from, in milliseconds, and how far off they have to be by it, in metres. */
const LATER = 5000;
const OFF = 1;
/** A save that does not say how high they stood, with that by a sheet that has them at the same place. */
function raised(save: Save, [x, y, z]: readonly number[]): Save {
	const { at } = save.outside ?? {};
	if (!at || at.y !== undefined || !Number.isFinite(y) || !(Math.hypot(x - at.x, z - at.z) < OFF)) return save;
	return { ...save, outside: { ...save.outside!, at: { ...at, y } } };
}

/** A save as it goes on by what the zone holds, or the same one if there is nothing to put right. */
export function righted(save: Save, sheet: Sheet, owes: readonly Deed[], made: number): Save {
	const { place, vitals } = sheet;
	// A new game that nobody has played on begins as any does.
	if (save.fresh && !place) return save;
	const lain = [save.drops, save.outside?.drops, save.aside?.drops];
	const [drops, out, aside] = structuredClone(lain);
	const { kept, skills, over, settled } = mend(save.kept, save.skills ?? {}, sheet, owes, save.over, save, () => [drops, out, aside].flatMap((all) => listed(all)));
	const moved = JSON.stringify([drops, out, aside]) !== JSON.stringify(lain) && { drops, ...(out && { outside: { ...save.outside, drops: out } }), ...(aside && { aside: { ...save.aside!, drops: aside } }) };
	const same = !moved && JSON.stringify([kept, skills, over, settled]) === JSON.stringify([save.kept, save.skills ?? {}, save.over ?? [], save.settled ?? []]);
	const { deal, fresh, over: _, ...on } = save;
	const mended: Save = same && !fresh ? save : { ...on, ...moved, kept, skills, ...(over.length && { over }), ...(deal && !settled.includes(deal.table) && { deal }), ...(settled.length && { settled: [...settled] }) };
	const now = place && !place.below ? raised(mended, place.foot) : mended;
	if (!fresh && made < (save.when ?? 0) + LATER) return now;
	// The dead go on from their altar, as they do in play.
	if (vitals && !(vitals.health > 0)) return now;
	// A whole number is from before traits and may count as full, which what was felt since is not to.
	const older = Number.isInteger(save.health) && !Number.isInteger(vitals?.health);
	const felt = vitals && (older || Math.abs(vitals.health - save.health) >= 1) ? { ...now, ...vitals } : now;
	if (!place?.foot.every(Number.isFinite)) return felt;
	const [x, y, z] = place.foot;
	const yaw = place.yaw - Math.PI;
	const was = save.outside?.at;
	const there = Math.hypot(x - (was ?? save.at).x, z - (was ?? save.at).z) < OFF && Math.abs(y - (was?.y ?? y)) < OFF;
	if (!fresh && !was === place.below && there) return felt;
	if (!place.below) return { ...felt, at: was ? save.at : (save.altar ?? save.at), outside: { ...(save.outside ?? { drops: [] }), at: { x, y, z, yaw } } };
	if (save.seed !== SHARED || (save.laid ?? laid(SHARED)) !== laid(SHARED) || !new Warren(SHARED).open(Math.floor(x / CELL), Math.floor(z / CELL))) return felt;
	const { at: _at, ...outside } = save.outside ?? { drops: [] };
	return { ...felt, at: { x, z }, yaw, outside };
}

/** Puts what is in a slot right by its sheet. Returns whether the save is another for it. */
function rights(slot: number, sheet: Sheet, made: number): boolean {
	const save = read(slot);
	if (!save) return false;
	const now = righted(save, sheet, owing(slot), made);
	return now !== save && write({ ...now, when: Date.now(), played: madeAt(save) }, slot);
}

const lifeAt = (slot: number) => `psx.life.${owned()}.${slot}`;
/** Which of the characters there have been in a slot it has. */
const lifeOf = (slot: number | null): string | null => local()?.getItem(lifeAt(slot ?? -1)) ?? null;
/** Has nothing left of a character, nor taken from a page that still plays it. */
function empties(slot: number): void {
	erase(slot);
	owe(slot, []);
	know(owned()!, slot, { pages: null });
	try {
		local()?.setItem(lifeAt(slot), crypto.randomUUID());
	} catch {
		// Only another page that plays it could tell.
	}
}
/** Whether the server still has one in a slot that was erased here. */
export const lingers = (slot: number): boolean => owned() !== null && !!seen(owned()!)?.[slot]?.gone;

const AGAIN = 30_000;
/** Told once each time the server stops answering, for whoever plays. */
export const lost = { tell: () => {} };
let failed = false;
let last: Promise<void> = Promise.resolve();
let timer: ReturnType<typeof setTimeout> | undefined;
/** Sends a slot, after what is being sent, and again for as long as that fails. What is played while its sheet is fresh waits for the zone to have it, but for the `first` save of a new character. */
export function sends(slot: number, first = false): void {
	const of = owned();
	// Another page has it, and may have gone on from less than this.
	if (!of || off(slot)) return;
	if (!first && plays?.of === of && plays.slot === slot && known(of)[slot]?.fresh) return;
	clearTimeout(timer);
	const went = kept.here ?? 0;
	last = last.then(() => takes(of, slot)).then(() => send(of, slot, false)).then(
		() => {
			failed = false;
			if (owned() === of) kept.there = Math.max(kept.there ?? 0, went);
			kept.changed();
		},
		() => {
			if (!failed) lost.tell();
			failed = true;
			if (plays) plays.asks = false;
			timer = setTimeout(() => sends(slot, first), AGAIN);
		},
	);
}

/** Why a page may not go on with an account's character. */
export type Halt = 'elsewhere' | 'out' | 'both';
/** Why an account's game stands still for want of a line: only just gone, asked for the first time or again, away for long, no place free, or a page of another release. */
export type Parts = 'blink' | 'joins' | 'rejoins' | 'long' | 'full' | 'old';
export const kept = {
	/** When what is played was last saved in this browser and had reached the server, in milliseconds. */
	here: null as number | null,
	there: null as number | null,
	/** Whether the zone is there to be told what an account's character does; null for one it does not hold. */
	line: null as boolean | null,
	/** Whether the account plays on another page, whose saves this one's would undo. */
	ended: false,
	/** Set once, when all has to stand still. */
	halted: null as Halt | null,
	/** Whether the zone is of another release than this page, which plays on without it. */
	stale: false,
	/** Whether a file of this page is gone from the server, so that what it draws is not all there. It may be online, so it is told of and not stopped. */
	lacks: false,
	/** The last deed this page has sent. */
	done: 0,
	/** Which of its slot's characters is played, by `lifeOf`. */
	life: null as string | null,
	/** Whether another page saved while this one was made, so that it is loaded anew to go on from that. */
	turns: false,
	/** Why it stands still without the zone, or null while it does not. */
	parts: null as Parts | null,
	/** Called as any of these does. */
	changed: () => {},
	/** Loads the page anew, for the same character. */
	again: () => {},
};
/** Whether the zone holds the character that is played. */
export const held = ({ slot }: Pick<Game, 'slot'>): boolean => slot !== null && owned() !== null;

/** The character of an account that this page plays. */
interface Plays {
	of: string;
	slot: number;
	/** What it began with, and what it saved since, by when that was. */
	from: Made;
	saved: Map<number, Made>;
	/** The pages that are not another's, and whether those are all that had played it as this one came. */
	pages: Set<number>;
	whole: boolean;
	/** Whether the zone has given it the seat, whether it is being asked for what was saved until then, and whether what it plays is known to go on from that. */
	seated: boolean;
	asks: boolean;
	sure: boolean;
	/** Whether anything may have been done in it yet. */
	begun: boolean;
}
let plays: Plays | null = null;
/** Whether what is in a slot is no more this page's to write. */
const off = (slot: number): boolean => plays?.slot === slot && (kept.ended || kept.turns);
/** Whether the page has the seat, and is yet to know what was saved before that. */
const opens = (): boolean => !!plays?.seated && !plays.sure;
/** Whether it is yet to be known from which save the game goes on. */
export const asks = (): boolean => kept.turns || !!plays?.asks;
/** Whether all is to stand still: for that, or for want of a line. */
export const pends = (): boolean => asks() || kept.parts !== null;
/** Whether nothing is to be waited for before play begins. */
export const begins = (): boolean => !!kept.halted || kept.stale || (!asks() && (!plays || plays.sure));
/** Whether a save is what this page began with, or one of its own. */
const its = (save: Save): boolean => {
	const at = madeAt(save);
	return [plays!.from, plays!.saved.get(at)].some((one) => !!one && madeAt(one) === at && !apart(save, one));
};
/** Whether a save is neither what this page began with, nor one of its own or an earlier one of the page that made that. Clocks are compared only with themselves. */
const strange = (save: Save | null): boolean => {
	if (!save || !plays || its(save)) return false;
	const { from } = plays;
	return !(from.told && save.told && !apart(save, from) && madeAt(save) < madeAt(from));
};
/** Whether a save of the character this page plays is of another page that played it since. */
const others = (save: Save | null): boolean => !!save && !!plays && madeAt(save) >= madeAt(plays.from) && !its(save);

/** Has all stand still, as another page has gone on with the character. What this one saved here since does not go before that one's. */
export function halts(): void {
	if (plays) {
		const { of, slot } = plays;
		const [save, was] = [read(slot), seen(of)?.[slot]];
		// It stands until the other saves, with its deeds still owed: "play here" goes on from it, and each is weighed once.
		if (save && was && !others(save)) see(of, slot, { ...was, when: save.when ?? 0 });
	}
	[kept.ended, kept.halted] = [true, 'elsewhere'];
	kept.changed();
}

/** How the game is this moment, as it would be saved. */
let makes: () => Save | null = () => null;
/** Where the server was when both were found to have gone on. */
let split = 0;
/** Has all stand still, as this page and another have both gone on from the same, until the player says which is to stand. */
function splits(revision: number): void {
	notes();
	split = revision;
	const { of, slot } = plays!;
	if (!strange(read(slot))) see(of, slot, { revision: 0, when: null, ...seen(of)?.[slot], asked: true });
	[kept.ended, kept.halted] = [true, 'both'];
	kept.changed();
}
/** Has what this page has stand, or what the other saved, for the page to be loaded anew with. */
export async function chooses(mine: boolean): Promise<void> {
	const { of, slot } = plays!;
	const [here, was, now] = [read(slot), seen(of)?.[slot], makes()];
	notes();
	if (mine) {
		if (!now || !write(now, slot)) throw new Error('there is no room for it here');
		// If the other has saved again since, that is found by the next page and asked anew.
		return see(of, slot, { revision: split, when: null, asked: true });
	}
	if (here && !strange(here)) see(of, slot, { revision: 0, ...was, when: here.when ?? 0, asked: false });
	await sync();
}

/** Looks, once it has the seat and no page before it can save any more, whether one did since its game was made. Then it is loaded anew, with what it did told to the zone or owed; but if it has something too that the server has not, the player is asked. */
async function takes(of: string, slot: number): Promise<void> {
	const on = plays;
	if (on?.of !== of || on.slot !== slot || !opens() || off(slot)) return;
	const there = found(await list(), slot);
	on.asks = false;
	if (plays !== on || off(slot)) return;
	const [here, was] = [read(slot), seen(of)?.[slot]];
	const local = strange(here);
	if (!local && (there.revision === (was?.revision ?? 0) || !strange(there.save))) {
		on.sure = true;
		return;
	}
	if (on.begun || (!local && here && here.when !== was?.when && !unplayed(here, was))) return splits(there.revision);
	notes();
	kept.turns = true;
	void sync().then(
		() => kept.again(),
		() => {
			kept.turns = false;
			halts();
		},
	);
}
/** Whether a page that this one was never told of has been given the seat in this browser. */
const passed = (): boolean => !!plays?.whole && !!known(plays.of)[plays.slot]?.pages?.some((page) => !plays!.pages.has(page));

/** Hears which pages the zone knows to have played the character. Returns whether another has since this one came to it, and then has all stand still. */
export function overtaken(pages: readonly number[]): boolean {
	if (!plays) return false;
	if ((plays.whole && pages.some((page) => !plays!.pages.has(page))) || (!opens() && others(read(plays.slot)))) {
		halts();
		return true;
	}
	const had = plays.pages.size;
	for (const page of pages) plays.pages.add(page);
	// Its own answer is the last of the first ones.
	const whole = plays.whole || pages.includes(PAGE);
	if (whole && (!plays.whole || plays.pages.size > had)) know(plays.of, plays.slot, { ...known(plays.of)[plays.slot], pages: [...plays.pages] });
	plays.whole = whole;
	return false;
}

/** How long all stands still for the server to say what was saved, in milliseconds. It is heard after that too. */
const STILL = 3000;
let still: ReturnType<typeof setTimeout> | undefined;
/** The zone has the character now, and makes its sheet of no save any more: only now can one be sent without what was done being counted twice. The page has the seat, and those before it in this browser see that at once. If the line went before the server said what was saved, that is asked anew. */
export function joined(slot: number): void {
	const of = owned()!;
	const was = known(of)[slot];
	const first = !!plays && !plays.sure;
	if (first) {
		const on = plays!;
		[on.seated, on.asks] = [true, true];
		clearTimeout(still);
		still = setTimeout(() => (on.asks = false), STILL);
	}
	if (first || was?.fresh) know(of, slot, { pages: first ? [...new Set([...(was?.pages ?? []), ...plays!.pages])] : (was?.pages ?? null), fresh: false });
	if (first || was?.fresh) sends(slot);
}

type Going = Pick<Game, 'feet' | 'led' | 'life' | 'outside' | 'realm' | 'rolls' | 'warren'>;
/** Whether the player is where the game can go on: alive, in neither realm nor air, and not being taken anywhere. */
const stands = ({ feet, led, life, outside, realm, rolls, warren }: Going): boolean => life.dead === null && !realm.in && !led && !rolls && feet.grounded && (!!outside || warren.open(Math.floor(feet.x / CELL), Math.floor(feet.z / CELL)));

/** Where whoever is played last stood so. */
let stood: { outside: boolean; x: number; y?: number; z: number; yaw: number; north: number } | null = null;
const marks = ({ due, feet, me, north, outside }: Game) => (stood = { outside: !!outside, x: feet.x, y: high({ due, feet }), z: feet.z, yaw: me.yaw, north });

/** The game as it is, but for its place where that cannot be gone on from: then it is where they last stood, or for the dead where they come back. */
function goes(game: Game): Save {
	const save = keep(game);
	const { feet, life, me, outside, warren } = game;
	if (stands(game) || !stood || !held(game)) return save;
	const { north, ...at } = life.dead === null ? stood : { ...wakes(game), outside: !!outside, yaw: me.yaw, north: game.north };
	const spot = { x: at.x, z: at.z };
	const { at: _, ...land } = save.outside!;
	// Who is not where the player is now, or only as near as can be told, comes along.
	const allies = save.allies.map((who) => (at.outside !== !!outside || (who.at.x === feet.x && who.at.z === feet.z) ? { ...who, at: spot } : who));
	return { ...save, allies, health: life.dead === null ? save.health : written({ now: life.most, most: life.most }), ...(at.outside ? { at: { ...warren.start }, outside: { ...land, at: { ...spot, y: at.y, yaw: at.yaw } } } : { at: spot, yaw: at.yaw, north, outside: land }) };
}

/** Writes down what is owed as it is this moment. */
let notes = () => {};
/** Saves the game, and returns whether that is done. */
export function stores(game: Game): boolean {
	if (kept.ended || kept.turns || lifeOf(game.slot) !== kept.life) return false;
	const theirs = held(game);
	if (theirs) {
		notes();
		// Nothing was played yet, and a save would say that there was.
		if (kept.parts && !plays?.begun) return false;
		const save = read(game.slot!);
		if (opens() && strange(save)) return false;
		if (passed() || others(save)) {
			if (plays!.seated) halts();
			else splits(seen(plays!.of)?.[plays!.slot]?.revision ?? 0);
			return false;
		}
	}
	const save = goes(game);
	// To make it tells what is no more of what lay there.
	if (theirs) notes();
	if (!write(save, game.slot)) return false;
	kept.here = Date.now();
	const { played, told, when } = save;
	plays?.saved.set(madeAt(save), { played, told, when });
	sends(game.slot!);
	return true;
}
/** Saves the game, and returns what to tell the player of it. */
export const saves = (game: Game): string => words(stores(game) ? 'news.saved' : 'news.not_saved');

/** Whether the game can go on from just how it is: nobody is dead or in another realm, and nothing is on its way from one place to another. */
export function settled(game: Game): boolean {
	const { dig, pack, slot, smith, trades } = game;
	return slot !== null && stands(game) && !pack.hand && !dig.out && !smith.out && !trades.some((t) => t.out);
}

/** How often the game is saved while it is played; how long after a deed, and at most after the first of many; and how often it is looked what is owed, in milliseconds. */
const [EVERY, SOON, MOST, NOTES] = [30_000, 3000, 10_000, 1000];
/** Saves the game as it goes on: `tick` with each frame, and `now` before it is left or waits. An account's is saved then whatever they are at, as the zone has what they did. `made` is the save the game was made of, if that is known. */
export function autosave(game: Game, made?: Made): { tick: () => void; now: () => void } {
	let [from, noted] = [Date.now(), 0];
	/** When the first and the last deed since the last save were seen. */
	let since: [first: number, last: number] | null = null;
	// The zone may have answered for the pages before it by the first look.
	const begun = held(game) ? tally.owes() : [];
	const took = new Set(begun.map(called));
	/** Its own deeds, by when it last put them down there. */
	let put = new Set<string>();
	/** What the browser has of what is owed, and the last deed that was seen. */
	let [had, last] = [JSON.stringify([begun, 0]), 0];
	kept.life = lifeOf(game.slot);
	marks(game);
	plays = null;
	if (held(game)) {
		const [of, slot] = [owned()!, game.slot!];
		const [save, was] = [read(slot), known(of)[slot]?.pages];
		// Where it could not be asked, its sheet may be yet to be made.
		if (!known(of)[slot]) know(of, slot, { pages: null, fresh: true });
		plays = { of, slot, from: made ?? save ?? {}, saved: new Map(), pages: new Set([PAGE, ...(was ?? []), ...owing(slot).map(({ page }) => page)]), whole: false, seated: false, asks: false, sure: false, begun: false };
	}
	const note = () => {
		noted = Date.now();
		if (!held(game) || lifeOf(game.slot) !== kept.life) return;
		const owes = tally.owes();
		const now = JSON.stringify([owes, tally.filed]);
		const { done } = kept;
		// Without a line those that are owed are still added to.
		if (done !== last || (!tally.tells && now !== had)) since = [since?.[0] ?? noted, noted];
		last = done;
		if (now === had) return;
		had = now;
		const all = owed(game.slot!);
		const own = owes.filter((d) => d.page === PAGE);
		const [still, there] = [owes, all.flatMap(([, deeds]) => deeds)].map((some) => new Set(some.map(called)));
		// Another page may have done more since, or have heard of what this one still owes.
		const rest = all.filter(([page]) => page !== PAGE).map(([page, deeds]): Owed[number] => [page, deeds.filter((d) => !took.has(called(d)) || still.has(called(d)))]);
		// While the sheet is fresh all are put down again.
		if (owe(game.slot!, [...rest, [PAGE, own.filter((d) => !put.has(called(d)) || there.has(called(d))).map((d): Deed => (tally.filed ? { ...d, filed: tally.filed } : d))]])) put = new Set(known(owned()!)[game.slot!]?.fresh ? [] : own.map(called));
	};
	notes = note;
	makes = () => goes(game);
	const save = () => {
		// Where there is no room for it, it is not tried again each frame.
		from = Date.now();
		stores(game);
		since = null;
	};
	return {
		now: () => {
			note();
			if (held(game) || settled(game)) save();
		},
		tick: () => {
			const now = Date.now();
			if (plays) plays.begun = true;
			if (now - noted >= NOTES) note();
			if (stands(game)) marks(game);
			const due = now - Math.max(from, kept.here ?? 0) >= EVERY || (since && (now - since[1] >= SOON || now - since[0] >= MOST));
			// Nobody's hands are waited for longer than that.
			const late = held(game) && (now - (since?.[0] ?? now) >= MOST || now - Math.max(from, kept.here ?? 0) >= EVERY + MOST);
			if (late || (due && game.awake && settled(game))) save();
		},
	};
}

/** Waits for what is on its way to the server, but not for long. */
export const sent = (): Promise<unknown> => Promise.race([last, new Promise((go) => setTimeout(go, 4000))]);

/** Erases a slot here and on the server. */
export function erases(slot: number): void {
	const of = owned();
	if (!of) return erase(slot);
	empties(slot);
	see(of, slot, { revision: seen(of)?.[slot]?.revision ?? 0, when: null, gone: true });
	sends(slot);
}

