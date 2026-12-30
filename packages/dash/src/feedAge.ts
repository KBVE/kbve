import type { ServiceStatus } from './status';

/** The feeds are written weekly and land some days later, with the site's next
 *  release: a week old is normal, two days past it is a missed run. */
export const FEED_MAX_AGE_MS = 9 * 24 * 60 * 60 * 1000;

/** How far a clock may run ahead before a feed's date is not believed. */
export const FEED_MAX_SKEW_MS = 10 * 60 * 1000;

/** Null when the date is missing, unreadable or in the future. */
function ageMs(generatedAt: string | null | undefined, now: number): number | null {
	const age = now - Date.parse(generatedAt ?? '');
	return age >= -FEED_MAX_SKEW_MS ? Math.max(age, 0) : null;
}

export function feedStatus(
	generatedAt: string | null | undefined,
	now: number,
): ServiceStatus {
	const age = ageMs(generatedAt, now);
	return age !== null && age <= FEED_MAX_AGE_MS ? 'ok' : 'stale';
}

export function feedAge(
	generatedAt: string | null | undefined,
	now: number,
): string | null {
	const age = ageMs(generatedAt, now);
	if (age === null) return null;
	const hours = Math.floor(age / 3.6e6);
	if (hours < 1) return '<1h';
	return hours < 48 ? `${hours}h` : `${Math.floor(hours / 24)}d`;
}

/** Says a late feed is late, since the card's status may be about its figures. */
export function feedAgeText(
	generatedAt: string | null | undefined,
	now: number,
): string {
	const age = feedAge(generatedAt, now);
	if (!age) return 'Age unknown';
	return `Updated ${age} ago${feedStatus(generatedAt, now) === 'stale' ? ', overdue' : ''}`;
}
