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

export type Does = 'nothing' | 'send' | 'take';
/** What is to be done about a slot that has `here` in this browser and `there` on the server. Where both went on since, the later one stands. */
export function settle(here: Save | null, seen: Seen | undefined, there: Pick<Kept, 'revision' | 'save'>): Does {
	const when = here ? (here.when ?? 0) : null;
	const changed = here ? !seen || when !== seen.when : !!seen?.gone;
	if (there.revision === (seen?.revision ?? 0)) {
		// The one before the last is read when that is spoiled.
		if (here && seen?.when != null && when! < seen.when) return 'take';
		return changed ? 'send' : here || !there.save ? 'nothing' : 'take';
	}
	if (!changed) return 'take';
	if (!here) return there.save ? 'take' : 'nothing';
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

/** Has the server take a slot as it is here. Where another page has been there since and went on for longer, that is left to stand, for `sync` to fetch. */
async function send(of: string, slot: number): Promise<void> {
	for (let tries = 0; tries < 3; tries++) {
		if (owned() !== of) return;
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
		const there = found(await list(), slot);
		if (!kept.halted && plays?.of === of && plays.slot === slot && others(there.save)) return halts();
		if (settle(save, was, there) !== 'send') return;
		see(of, slot, { when: null, ...seen(of)?.[slot], revision: there.revision });
	}
	throw new Error('another page keeps writing');
}

/** Makes this browser's characters and the server's the same. Rejects if the server cannot be reached. */
export async function sync(): Promise<void> {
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
	for (const slot of slots) {
		let there = found(saves, slot);
		const here = read(slot);
		const was = seen(of)?.[slot];
		const does = settle(here, was, there);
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
			}
			// The sheet is made of a save that has all of it.
			owe(slot, []);
		}
		// Until the zone has filled the bags, which it does of the save it has, none goes that has what it is still to be told of them.
		const bare = !!there.sheet && !there.sheet.bags;
		if (theirs && (there.sheet || was?.adopts)) know(of, slot, { pages: there.sheet?.pages?.map(([page]) => page) ?? [], fresh: (there.fresh ?? !!was?.adopts) || bare });
		const right = there.sheet && theirs && rights(slot, there.sheet, there.sheet_ms ?? 0);
		if (does !== 'send' && !right) continue;
		see(of, slot, { when: null, ...seen(of)?.[slot], revision: there.revision, ...(does === 'send' && !here && { gone: true }) });
		await send(of, slot);
	}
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
function owe(slot: number, all: Owed): void {
	const [store, at] = [local(), owedAt(owned()!, slot)];
	const some = all.filter(([, deeds]) => deeds.length);
	try {
		if (some.length) store?.setItem(at, JSON.stringify(some));
		else store?.removeItem(at);
	} catch {
		// They are still sent for as long as this page is there.
	}
}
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
	if (!of || (kept.ended && plays?.slot === slot)) return;
	if (!first && plays?.of === of && plays.slot === slot && known(of)[slot]?.fresh) return;
	clearTimeout(timer);
	const went = kept.here ?? 0;
	last = last.then(() => send(of, slot)).then(
		() => {
			failed = false;
			if (owned() === of) kept.there = Math.max(kept.there ?? 0, went);
			kept.changed();
		},
		() => {
			if (!failed) lost.tell();
			failed = true;
			timer = setTimeout(() => sends(slot, first), AGAIN);
		},
	);
}

/** Why a page may not go on with an account's character. */
export type Halt = 'elsewhere' | 'out';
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
	/** Called as any of these does. */
	changed: () => {},
};
/** Whether the zone holds the character that is played. */
export const held = ({ slot }: Pick<Game, 'slot'>): boolean => slot !== null && owned() !== null;

/** The character of an account that this page plays. */
interface Plays {
	of: string;
	slot: number;
	/** When what it began with was played, and when it saved since. */
	from: number;
	saved: Set<number>;
	/** The pages that are not another's, and whether those are all that had played it as this one came. */
	pages: Set<number>;
	whole: boolean;
}
let plays: Plays | null = null;
/** Whether a save of the character this page plays is of another page that played it since. */
const others = (save: Save | null): boolean => !!save && !!plays && madeAt(save) > plays.from && !plays.saved.has(madeAt(save));

/** Has all stand still, as another page has gone on with the character. What this one saved here since does not go before that one's. */
function halts(): void {
	const { of, slot } = plays!;
	const [save, was] = [read(slot), seen(of)?.[slot]];
	if (save && was && !others(save)) see(of, slot, { ...was, when: save.when ?? 0 });
	[kept.ended, kept.halted] = [true, 'elsewhere'];
	kept.changed();
}

/** Hears which pages the zone knows to have played the character. Returns whether another has since this one came to it, and then has all stand still. */
export function overtaken(pages: readonly number[]): boolean {
	if (!plays) return false;
	if ((plays.whole && pages.some((page) => !plays!.pages.has(page))) || others(read(plays.slot))) {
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

/** The zone has the character now, and makes its sheet of no save any more: only now can one be sent without what was done being counted twice. */
export function joined(slot: number): void {
	const of = owned()!;
	const was = known(of)[slot];
	if (!was?.fresh) return;
	know(of, slot, { ...was, fresh: false });
	sends(slot);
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
	if (kept.ended || lifeOf(game.slot) !== kept.life) return false;
	const theirs = held(game);
	if (theirs) {
		notes();
		if (others(read(game.slot!))) {
			halts();
			return false;
		}
	}
	const save = goes(game);
	if (!write(save, game.slot)) return false;
	kept.here = Date.now();
	plays?.saved.add(madeAt(save));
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
/** Saves the game as it goes on: `tick` with each frame, and `now` before it is left or waits. An account's is saved then whatever they are at, as the zone has what they did. */
export function autosave(game: Game): { tick: () => void; now: () => void } {
	let [from, noted] = [Date.now(), 0];
	/** What the browser has of what is owed, and when the first and the last deed since the last save were seen. */
	let [had, last] = ['[]', 0];
	let since: [first: number, last: number] | null = null;
	const taken = new Set([PAGE]);
	kept.life = lifeOf(game.slot);
	marks(game);
	plays = null;
	if (held(game)) {
		const [of, slot] = [owned()!, game.slot!];
		const [save, was] = [read(slot), known(of)[slot]?.pages];
		// Where it could not be asked, its sheet may be yet to be made.
		if (!known(of)[slot]) know(of, slot, { pages: null, fresh: true });
		plays = { of, slot, from: save ? madeAt(save) : 0, saved: new Set(), pages: new Set([PAGE, ...(was ?? []), ...owing(slot).map(({ page }) => page)]), whole: !!was };
	}
	const note = () => {
		noted = Date.now();
		if (!held(game) || lifeOf(game.slot) !== kept.life) return;
		const owes = tally.owes();
		const now = JSON.stringify(owes);
		const { done } = kept;
		// Without a line those that are owed are still added to.
		if (done !== last || (!tally.tells && now !== had)) since = [since?.[0] ?? noted, noted];
		last = done;
		if (now === had) return;
		had = now;
		for (const { page } of owes) taken.add(page);
		// Another page of the same browser may have its own there.
		owe(game.slot!, [...owed(game.slot!).filter(([page]) => !taken.has(page)), ...[...taken].map((page): Owed[number] => [page, owes.filter((d) => d.page === page)]).sort(([a], [b]) => +(a === PAGE) - +(b === PAGE))]);
	};
	notes = note;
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
