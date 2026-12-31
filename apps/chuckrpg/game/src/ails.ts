import { lasts } from './clock';
import { statusdb } from './rows';

/** How often a condition bites and how long it runs, in seconds, as its row has it for every game. */
export function course(of: keyof typeof statusdb): { every: number; long: number } {
	const { every_world_minutes, ticks } = statusdb[of];
	const every = lasts(every_world_minutes * 60_000);
	return { every, long: every * ticks };
}
