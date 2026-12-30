const COOLDOWN = /Try again after (\d{1,2}):(\d{2}) UTC/;
export const VOTE_COOLDOWN_MS = 12 * 60 * 60 * 1000;

function wait(ms: number): string {
	const minutes = Math.max(1, Math.ceil(ms / 60_000));
	const h = Math.floor(minutes / 60);
	const m = minutes % 60;
	return h > 0 ? `${h}h ${m}m` : `${m}m`;
}

/** Until the viewer can vote again, from their last vote; null once they can. */
export function voteWait(lastVoteAt: string | null | undefined): string | null {
	if (!lastVoteAt) return null;
	const at = Date.parse(lastVoteAt);
	if (Number.isNaN(at)) return null;
	const left = at + VOTE_COOLDOWN_MS - Date.now();
	return left > 0 ? wait(left) : null;
}

/**
 * What a refused vote tells the voter. The database names the cooldown's end
 * as a UTC clock time; that reads as a wait, which is what a voter wants.
 */
export function describeVoteRefusal(
	message: string | null | undefined,
	now: Date = new Date(),
): string {
	const text = message ?? 'The vote was not counted.';
	const until = cooldownEnd(text, now);
	if (until === null) return text;
	return alreadyVoted(until - now.getTime());
}

export function alreadyVoted(left: number): string {
	return `You already voted for this. You can vote again in ${wait(left)}.`;
}

/** When a cooldown refusal says the next vote opens; null for any other. */
export function cooldownEnd(
	message: string | null | undefined,
	now: Date = new Date(),
): number | null {
	const m = COOLDOWN.exec(message ?? '');
	if (!m) return null;
	const until = new Date(now);
	until.setUTCHours(Number(m[1]), Number(m[2]), 0, 0);
	// The time is a clock time with no date: past now, it is tomorrow's.
	if (until.getTime() <= now.getTime())
		until.setUTCDate(until.getUTCDate() + 1);
	return until.getTime();
}

export function isSignInRefusal(message: string | null | undefined): boolean {
	return !!message && /not authenticated|sign in/i.test(message);
}

export const SIGN_IN_TO_VOTE = 'Sign in to vote.';

/** A wait or a sign-in is not something that went wrong. */
export function refusalTone(text: string): 'info' | 'error' {
	return text.startsWith('You already voted') || text === SIGN_IN_TO_VOTE
		? 'info'
		: 'error';
}
