import { type Word } from './words';
/** What a floor of the dungeon is like. Whatever differs from one to the next is to be asked of this, never of its number. */
export interface Floor {
	/** Said as the player comes to it. */
	name: Word;
	/** Whether it is bare rock that nobody built in. */
	cave: boolean;
	/** Whether it is dark away from its fires. */
	dim: boolean;
	/** Whether the dead are kept in its rooms. */
	crypt?: boolean;
	/** Whether candles are made in its rooms. */
	works?: boolean;
	/** What the light between its fires is like beside others'. */
	air?: [number, number, number];
	/** The colour its stone is nearer to than others', and how much of it is that, 0 to 1. */
	stone?: { tint: [number, number, number]; much: number };
}

/** The floors there are, from the top down. */
export const FLOORS: Floor[] = [
	{ name: 'floors.halls', cave: false, dim: false },
	{ name: 'floors.crypt', cave: false, dim: true, crypt: true, stone: { tint: [1.75, 1.85, 1.95], much: 0.9 } },
	{ name: 'floors.cave', cave: true, dim: true, air: [1.5, 1.9, 2.25], stone: { tint: [1.05, 1.2, 1.35], much: 0.55 } },
	{ name: 'floors.works', cave: false, dim: false, works: true, air: [1.7, 1.3, 0.8], stone: { tint: [1.5, 1.12, 0.8], much: 0.6 } },
];

/** Whether a floor's walls give way round its stairs down, to rock that nobody cut. */
export const gives = (level: number): boolean => !FLOORS[level]?.cave && !!FLOORS[level + 1]?.cave;
