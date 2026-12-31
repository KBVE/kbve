import { kind } from './pack';

/** What each thing done with an item takes of it. */
export const USES = { flesh: 2, bone: 3, wood: 3, shot: 2, hurt: 2, cast: 1 };
/** And a blow that is warded off, for each point of guard that costs. */
export const WARDED = 0.25;

/** How much is left of an item when it is told that it will not last. */
export const LOW = 0.25;
/** A sword is as sharp as ever until this much of it is left, and cuts this well when nothing is. */
const DULLS = 0.5;
const BLUNT = 0.6;

/** How much wear an item takes before it is ruined, or 0 if it never is. */
export const life = (ref: string): number => kind(ref).wear?.life ?? 0;
/** How much of it is left, 0 to 1. */
export const whole = ({ item_ref, wear }: { item_ref: string; wear: number }): number => {
	const most = life(item_ref);
	return most ? Math.max(0, 1 - wear / most) : 1;
};
/** How well a sword cuts with so much of it left, next to a new one. */
export const keen = (left: number): number => BLUNT + (1 - BLUNT) * Math.min(1, left / DULLS);
