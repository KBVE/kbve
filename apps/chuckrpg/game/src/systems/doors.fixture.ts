import { SPAN, type Spot } from '../dungeon';
import type { Warren } from '../warren';

/** Opens every shut door that near to a place, as whoever comes to it there would. */
export function opens(warren: Warren, at: Spot, range: number): void {
	for (const d of warren.props(at, range)) if (d.kind === 'door' && !warren.swung(d)) warren.push(d, at);
}

/** A shut door hung where there was none; `turned` as its own is. */
export function hung(warren: Warren, at: Spot, turned: boolean) {
	const door = { id: 'door', kind: 'door' as const, ...at, turned };
	warren.block(Math.floor(at.x / SPAN), Math.floor(at.z / SPAN)).props.push(door);
	return door;
}
