import type { Game } from './game';
import { ARROW, SWORD, isStaff, tippedOf, type Pack, type Ref, type Tip } from './pack';
import { words, type Word } from './words';

/** What is put on a blade or arrows, and how many arrows and how many blows one of it does for. */
export const TIPS: Partial<Record<Ref, { of: Tip; arrows: number; blows: number; gives: Word }>> = {
	'fly-agaric': { of: 'poison', arrows: 10, blows: 12, gives: 'pack.poison' },
	'natural-beeswax': { of: 'fire', arrows: 6, blows: 8, gives: 'pack.wax' },
	'crystal-ore': { of: 'frost', arrows: 8, blows: 10, gives: 'pack.rime' },
};
export type On = 'arrows' | 'blade';
export interface Quiver {
	of: Tip;
	arrows: number;
}
const OFFERS: Record<Tip, Record<On, Word>> = { poison: { arrows: 'offers.tip_arrows', blade: 'offers.tip_blade' }, fire: { arrows: 'offers.fire_arrows', blade: 'offers.fire_blade' }, frost: { arrows: 'offers.frost_arrows', blade: 'offers.frost_blade' } };
const NEWS: Record<Tip, Record<On, Word>> = { poison: { arrows: 'news.tips_arrows', blade: 'news.tips_blade' }, fire: { arrows: 'news.fire_arrows', blade: 'news.fire_blade' }, frost: { arrows: 'news.frost_arrows', blade: 'news.frost_blade' } };
export const GONE: Record<Tip, Word> = { poison: 'news.tips_gone', fire: 'news.fire_gone', frost: 'news.frost_gone' };
/** What is told of a coated blade and of arrows. */
export const LEFT: Record<Tip, Record<On, Word>> = { poison: { arrows: 'pack.tipped_arrows', blade: 'pack.tipped' }, fire: { arrows: 'pack.burning_arrows', blade: 'pack.burning' }, frost: { arrows: 'pack.frozen_arrows', blade: 'pack.frozen' } };

/** What a save has on its arrows. */
export const quiver = (kept?: Partial<Quiver>): Quiver => ({ of: kept?.of && kept.of in GONE ? kept.of : 'poison', arrows: Math.max(0, Math.floor(Number(kept?.arrows) || 0)) });

type Has = { pack: Pack; tipped?: Game['tipped'] };

/** What `ref` would go on now: the arrows while the bow is in hand, or else the blade. Null where it would do nothing. */
export function tips({ pack, tipped }: Has, ref: Ref): On | null {
	const by = TIPS[ref];
	if (!by || !tipped) return null;
	if (pack.bow) return Math.min(by.arrows, pack.count(ARROW)) > (tipped.of === by.of ? tipped.arrows : 0) ? 'arrows' : null;
	const held = pack.worn.by_slot[SWORD];
	if (!held || isStaff(held.item_ref)) return null;
	const now = tippedOf(held);
	return now?.of === by.of && now.left >= by.blows ? null : 'blade';
}

export function offered(game: Has, ref: Ref): string | null {
	const on = tips(game, ref);
	return on && words(OFFERS[TIPS[ref]!.of][on]);
}

/** Puts one of it on what is in hand, over whatever was there. */
export function tip(game: Has, ref: Ref): void {
	const { pack, tipped } = game;
	const on = tips(game, ref);
	if (!on || !tipped || !pack.take(ref)) return;
	const { of, arrows, blows } = TIPS[ref]!;
	const count = on === 'arrows' ? Math.min(arrows, pack.count(ARROW)) : blows;
	if (on === 'arrows') Object.assign(tipped, { of, arrows: count });
	else pack.tips(of, count);
	pack.news.push(words(NEWS[of][on], { count }));
}
