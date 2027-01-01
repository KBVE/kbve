import type { Parts } from '../roster';

/** How long a line may be gone before the player is told, and before they are told that it takes long, in seconds. */
const [BLINK, LONG] = [1, 30];

/** Why the game of an account's character stands still. A `door` between the valley and the dungeon is another place in the zone and no lost line, unless it takes long. */
export function parted({ away, door, ever, full, old, on }: { on: boolean; away: number; door: boolean; ever: boolean; full: boolean; old: boolean }): Parts | null {
	if (old) return 'old';
	if (on) return null;
	if (away < BLINK) return door ? null : 'blink';
	if (full) return 'full';
	return away >= LONG ? 'long' : ever ? 'rejoins' : 'joins';
}
