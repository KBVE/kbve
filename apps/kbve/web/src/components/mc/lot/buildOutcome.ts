import type { MCPlayerBuild } from '@kbve/proto/mc_lot-schema';

const FAILED = 2;
const CANCELLED = 4;
const DEMOLISH = 1;
const TOLD_FOR_MS = 14 * 24 * 60 * 60 * 1000;

function price(b: MCPlayerBuild): string {
	const parts: string[] = [];
	if (b.price_credits > 0)
		parts.push(`${b.price_credits.toLocaleString('en-US')} credits`);
	if (b.price_khash > 0)
		parts.push(`${b.price_khash.toLocaleString('en-US')} khash`);
	return parts.join(' and ');
}

/** What the player is told of a job that did not finish; null for any other. */
export function buildOutcome(b: MCPlayerBuild): string | null {
	if (b.apply_state !== FAILED && b.apply_state !== CANCELLED) return null;
	const what =
		b.action_kind === DEMOLISH
			? `The demolition on ${b.lot_id}`
			: `The build of ${b.schematic_id} on ${b.lot_id}`;
	const end =
		b.apply_state === CANCELLED ? 'was cancelled.' : 'could not be finished.';
	const paid = price(b);
	if (!paid) return `${what} ${end}`;
	return b.refunded_at
		? `${what} ${end} ${paid} went back to your wallet.`
		: `${what} ${end} ${paid} has not been refunded yet.`;
}

export function recentOutcomes(
	builds: MCPlayerBuild[],
	now: number,
): { build_id: string; text: string }[] {
	return builds.flatMap((b) => {
		const text = buildOutcome(b);
		const at = Date.parse(b.failed_at ?? b.refunded_at ?? b.queued_at);
		return text && now - at < TOLD_FOR_MS
			? [{ build_id: b.build_id, text }]
			: [];
	});
}
