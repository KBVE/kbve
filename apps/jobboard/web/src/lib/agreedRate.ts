import type { GigApplication } from '../api/types';

/** The total an application already names, in dollars; '' when the poster must set it. */
export function namedTotal(
	a: Pick<GigApplication, 'proposed_rate' | 'proposed_rate_type'>,
): string {
	return a.proposed_rate > 0 && a.proposed_rate_type !== 3
		? String(a.proposed_rate / 100)
		: '';
}

/** Dollars as typed to cents, or null when they are not a price. */
export function toCents(dollars: string): number | null {
	if (!/^\d+(\.\d{1,2})?$/.test(dollars.trim())) return null;
	const cents = Math.round(Number(dollars) * 100);
	return cents > 0 && Number.isSafeInteger(cents) ? cents : null;
}

export const isUserId = (id: string): boolean =>
	/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(id.trim());
