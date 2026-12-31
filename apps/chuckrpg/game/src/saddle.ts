import { bag } from './ally';
import { Pack, printed, type Ref } from './pack';
import type { ItemsKept } from './rows';
import { tied, type Horse } from './horse';

export const DEED: Ref = 'horse-deed';

/** What the save and the zone call what a horse has. */
export const id = (horse: number): string => `saddle:${horse}`;

export const saddlebag = (kept: ItemsKept, horse: number): Pack => bag(kept, id(horse));

export const SADDLE: Ref = 'riding-saddle';
/** What a horse wears where, and what goes there. */
export const TACK = { saddle: [SADDLE] } as const satisfies Record<string, readonly Ref[]>;
export type Tack = keyof typeof TACK;

export const hung = (horse: number, on: Tack): string => `tack:${horse}:${on}`;
/** What a horse wears in one of its slots: one thing, kept with the pack in a grid of its own. */
export function tack(kept: ItemsKept, horse: number, on: Tack): Pack {
	const grid = (kept.grids[hung(horse, on)] ??= { width: 3, height: 2, placed: [] }) as Pack['grid'];
	return new Pack({ grids: { pack: grid }, worn: { by_slot: {} } });
}

export const wears = (kept: ItemsKept, horse: number, on: Tack): boolean => tack(kept, horse, on).grid.placed.length > 0;
/** Whether something can go in a horse's slot. */
export const fits = (ref: string, on: Tack): boolean => (TACK[on] as readonly string[]).includes(ref);

/** Gives a horse that has never had them its saddlebag, with its deed in it, and its saddle. */
export function stock(kept: ItemsKept, horse: number): void {
	if (!kept.grids[hung(horse, 'saddle')]) tack(kept, horse, 'saddle').add(SADDLE);
	if (kept.grids[id(horse)]) return;
	saddlebag(kept, horse).add(DEED, 1, horse);
}

/** How far off a horse that is not at its rail is lost, in metres. */
const LOST = 200;

/** The horse that whoever stands at `from` can have another of: one they hold the deed of, that is dead or else lost. */
export function wanting(kept: ItemsKept, herd: readonly Horse[], from: { x: number; z: number }): Horse | null {
	const held = herd.filter((h) => h.own !== undefined && owns(kept, h.own));
	return held.find((h) => h.down !== undefined) ?? held.find((h) => !tied(h) && Math.hypot(h.x - from.x, h.z - from.z) > LOST) ?? null;
}

/** Whether the party holds the horse's deed: in the pack, a saddlebag or an ally's bag. */
export const owns = (kept: ItemsKept, horse: number): boolean =>
	Object.values(kept.grids).some((grid) => grid?.placed.some((laid) => !!laid?.item && laid.item.item_ref === DEED && printed(laid.item) === horse));
