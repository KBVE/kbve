import type { Rank, RankTier } from '../api/types';

/** The reputation ladder, low to high. */
export const RANKS: Record<RankTier, Rank> = {
	recruit: { tier: 'recruit', label: 'Recruit', min_reputation: 0 },
	adventurer: {
		tier: 'adventurer',
		label: 'Adventurer',
		min_reputation: 250,
	},
	artisan: { tier: 'artisan', label: 'Artisan', min_reputation: 750 },
	veteran: { tier: 'veteran', label: 'Veteran', min_reputation: 2000 },
	master: { tier: 'master', label: 'Master', min_reputation: 5000 },
	legend: { tier: 'legend', label: 'Legend', min_reputation: 12000 },
};

export const RANK_ORDER: RankTier[] = [
	'recruit',
	'adventurer',
	'artisan',
	'veteran',
	'master',
	'legend',
];
