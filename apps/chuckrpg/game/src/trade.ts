import type { Gear } from './ally';
import type { Laid } from './grid';
import { BOW, SWORD, slot, type Pack, type Ref, type Some } from './pack';
import { isStaff } from './staves';
import { TACK, fits, type Tack } from './saddle';
import type { Shop } from './shop';
import type { Source } from './tally';

/** A place where someone else wears one thing. */
export interface Place {
	on: Tack | Gear;
	name: string;
	pack: Pack;
}

/** Whether something can be worn there. Only the player draws a bow or knows what to do with a staff. */
export const goes = (ref: string, on: Place['on']): boolean => (on in TACK ? fits(ref, on as Tack) : slot(ref) === on && ref !== BOW && !isStaff(ref));

/** Whether something would be put on there rather than laid in with the rest: another of what is worn is only a spare. */
export const suits = (ref: string, { on, pack }: Place): boolean => goes(ref, on) && pack.grid.placed[0]?.item.item_ref !== ref;

/** Has them wear what is in the player's hand, and puts what they wore there in it. A sword only leaves them for another. Returns whether anything moved. */
export function change(mine: Pack, { on, pack }: Place): boolean {
	const { hand } = mine;
	const [was] = pack.grid.placed;
	if (hand ? !goes(hand.item.item_ref, on) : !was || on === SWORD) return false;
	pack.grid.placed = hand ? [{ item: hand.item, x: 0, y: 0, turned: false }] : [];
	mine.hand = was ? { item: was.item, turned: false } : null;
	return true;
}

/** The table between two players: what the player offers on it, and how both stand to that. What the other offers is only to be seen. */
export interface Table {
	mine: Pack;
	agreed: boolean;
	they: boolean;
	/** Whether the player could agree now. */
	can: boolean;
	/** What of theirs has just changed, and how much there is no place for. */
	fresh: ReadonlySet<Laid>;
	more: number;
	notice: { text: string; bad: boolean } | null;
	agrees(): void;
	/** It is drawn as it is. */
	seen(): void;
	leaves(): void;
}

/** Someone else's things, open beside the pack: an ally's bag, or what the dead had on them. */
export interface Other {
	pack: Pack;
	name: string;
	e: number;
	/** Whatever was taken shows on them. */
	after?: () => void;
	/** What they wear: a horse's tack, or an ally's armour and sword. */
	slots?: Place[];
	/** What is taken from them is bought, and what is given sold. */
	shop?: Shop;
	/** The table, if they are another player. */
	table?: Table;
	/** Whether they are dead. */
	dead?: true;
	/** What the zone has their things as, if it knows of them. */
	from?: Source | null;
}

/** Does something at theirs with what is in the player's hand. */
export function reaching<T>(mine: Pack, theirs: Pack, does: (theirs: Pack) => T): T {
	theirs.hand = mine.hand;
	const done = does(theirs);
	mine.hand = theirs.hand;
	theirs.hand = null;
	return done;
}

/** Does with what is in the player's hand at a cell of theirs what it would do at one of the player's own. */
export const across = (mine: Pack, theirs: Pack, x: number, y: number): void => reaching(mine, theirs, (of) => of.click(x, y));

/** Where what is in the player's hand would go at a cell of theirs. */
export function landing(mine: Pack, theirs: Pack, x: number, y: number): ReturnType<Pack['landing']> {
	theirs.hand = mine.hand;
	const to = theirs.landing(x, y);
	theirs.hand = null;
	return to;
}

/** Moves all there is room for from one to the other. Returns what that was. */
export function all(from: Pack, to: Pack): Some[] {
	const moved = new Map<Ref, number>();
	for (const laid of [...from.grid.placed]) {
		const ref = laid.item.item_ref as Ref;
		const n = from.give(laid, to);
		if (n) moved.set(ref, (moved.get(ref) ?? 0) + n);
	}
	return [...moved].map(([ref, count]) => ({ ref, count }));
}
