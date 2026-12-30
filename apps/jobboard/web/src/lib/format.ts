// Presentation helpers — turn the API's integer enums + minor-unit money into
// human strings. Pure functions, no React.

import { RANK_ORDER, RANKS } from './ranks';
import type {
	GigApplication,
	Availability,
	BudgetType,
	Gig,
	LocationPref,
	RankTier,
	TalentProfile,
} from '../api/types';

export const LOCATION_LABELS: Record<LocationPref, string> = {
	0: 'Remote',
	1: 'On-site',
	2: 'Hybrid',
};

export const AVAILABILITY_LABELS: Record<Availability, string> = {
	0: 'Open to work',
	1: 'Limited',
	2: 'Booked',
};

export const AVAILABILITY_TONE: Record<Availability, string> = {
	0: 'text-emerald-300',
	1: 'text-loot-400',
	2: 'text-zinc-400',
};

/** Minor units → localized currency, dropping cents when whole. */
export function formatMoney(minor: number, currency = 'USD'): string {
	const major = minor / 100;
	return new Intl.NumberFormat('en-US', {
		style: 'currency',
		currency,
		maximumFractionDigits: Number.isInteger(major) ? 0 : 2,
	}).format(major);
}

export function formatBudget(gig: Gig): string {
	const { budget_type, budget_min, budget_max, currency } = gig;
	if (budget_type !== 0 && !budget_max) return 'Budget not named';
	if (budget_type !== 0 && !budget_min) {
		const max = formatMoney(budget_max, currency);
		if (budget_type === 1) return max;
		const top = `Up to ${max}`;
		return budget_type === 3 ? `${top}/hr` : top;
	}
	const lo = formatMoney(budget_min, currency);
	const hi = formatMoney(budget_max, currency);
	switch (budget_type as BudgetType) {
		case 1:
			return lo;
		case 2:
			return budget_min === budget_max ? lo : `${lo}–${hi}`;
		case 3:
			return budget_min === budget_max ? `${lo}/hr` : `${lo}–${hi}/hr`;
		default:
			return 'Budget undisclosed';
	}
}

/** The peg the server proposes contracts at: $1 = 1,000,000 credits. */
const CREDITS_PER_CENT = 10_000;

/**
 * What the budget contracts for, or null when no amount in dollars is named.
 * `compact` is for a card, and gives way to the full figure where it would round.
 */
export function formatCredits(
	gig: Pick<Gig, 'budget_type' | 'budget_min' | 'budget_max' | 'currency'>,
	compact = false,
): string | null {
	const { budget_type, budget_min, budget_max, currency } = gig;
	if (budget_type === 0 || currency !== 'USD' || !budget_max) return null;
	const full = new Intl.NumberFormat('en-US');
	const short = new Intl.NumberFormat('en-US', {
		notation: 'compact',
		maximumFractionDigits: 2,
	});
	const fits = [budget_min, budget_max].every(
		(cents) => Number(cents.toPrecision(3)) === cents,
	);
	const amount = (cents: number) =>
		(compact && fits ? short : full).format(cents * CREDITS_PER_CENT);
	const unit = budget_type === 3 ? 'credits/hr' : 'credits';
	if (budget_type === 1)
		return `${amount(budget_min || budget_max)} ${unit}`;
	if (!budget_min) return `Up to ${amount(budget_max)} ${unit}`;
	return budget_min === budget_max
		? `${amount(budget_max)} ${unit}`
		: `${amount(budget_min)}–${amount(budget_max)} ${unit}`;
}

export function formatProposal(
	a: Pick<GigApplication, 'proposed_rate' | 'proposed_rate_type' | 'currency'>,
): string {
	if (!a.proposed_rate) return 'No rate named';
	const rate = formatMoney(a.proposed_rate, a.currency);
	return a.proposed_rate_type === 3 ? `${rate}/hr` : rate;
}

export const contractHref = (id: string): string =>
	`https://kbve.com/market/contracts/view/?id=${encodeURIComponent(id)}`;

export function formatRate(
	t: Pick<TalentProfile, 'rate_min' | 'rate_max' | 'currency'>,
): string {
	if (!t.rate_max) return 'Rate not named';
	if (!t.rate_min) return `Up to ${formatMoney(t.rate_max, t.currency)}/hr`;
	const lo = formatMoney(t.rate_min, t.currency);
	const hi = formatMoney(t.rate_max, t.currency);
	return t.rate_min === t.rate_max ? `${lo}/hr` : `${lo}–${hi}/hr`;
}

export function relativeTime(iso: string | null): string {
	if (!iso) return '';
	const then = Date.parse(iso);
	const diff = Math.max(0, Date.now() - then);
	const day = 86_400_000;
	if (diff < day) return 'today';
	const d = Math.round(diff / day);
	if (d < 7) return `${d}d ago`;
	if (d < 30) return `${Math.round(d / 7)}w ago`;
	return `${Math.round(d / 30)}mo ago`;
}

// ── Reputation ladder ──────────────────────────────────────────────────

export interface RankProgress {
	tier: RankTier;
	label: string;
	next: RankTier | null;
	nextLabel: string | null;
	/** 0–1 toward the next tier (1 when maxed). */
	pct: number;
	toNext: number; // reputation remaining to next tier (0 when maxed)
}

export function rankProgress(reputation: number, tier: RankTier): RankProgress {
	const idx = RANK_ORDER.indexOf(tier);
	const current = RANKS[tier];
	const nextTier = RANK_ORDER[idx + 1] ?? null;
	if (!nextTier) {
		return {
			tier,
			label: current.label,
			next: null,
			nextLabel: null,
			pct: 1,
			toNext: 0,
		};
	}
	const next = RANKS[nextTier];
	const span = next.min_reputation - current.min_reputation;
	const into = reputation - current.min_reputation;
	return {
		tier,
		label: current.label,
		next: nextTier,
		nextLabel: next.label,
		pct: Math.max(0, Math.min(1, into / span)),
		toNext: Math.max(0, next.min_reputation - reputation),
	};
}

export const RANK_TONE: Record<RankTier, string> = {
	recruit: 'text-zinc-300 border-zinc-600',
	adventurer: 'text-emerald-300 border-emerald-700',
	artisan: 'text-sky-300 border-sky-700',
	veteran: 'text-quest-300 border-quest-600',
	master: 'text-loot-400 border-loot-500/60',
	legend: 'text-fuchsia-300 border-fuchsia-600',
};
