import type { ReactNode } from 'react';
import { useQuery } from '@tanstack/react-query';
import { fetchGigs, fetchTalent } from '@web/api/client';
import { EmptyState } from '@web/components/ui';
import { GigCard } from './GigCard';
import { TalentCard } from './TalentCard';
import { NoGigs, NoTalent } from './empty';
import { useHydrated, withQuery } from './query';

/** One row of cards; past the second, a phone leaves them to the full list. */
function Row({
	cards,
	count,
	height,
	className,
	none,
}: {
	cards: ReactNode[] | undefined;
	count: number;
	/** What the cards take up, held while they load and when there are none. */
	height: string;
	className: string;
	none: ReactNode;
}) {
	if (none)
		return (
			<div className={`panel flex items-center justify-center ${height}`}>
				{none}
			</div>
		);
	return (
		<div
			className={`grid gap-4 max-sm:[&>:nth-child(n+3)]:hidden ${height} ${className}`}>
			{cards ??
				Array.from({ length: count }, (_, i) => (
					<div key={i} aria-hidden className="panel animate-pulse" />
				))}
		</div>
	);
}

const unread = (what: string) => (
	<EmptyState title={`The ${what} could not be loaded`} hint="Try again soon." />
);

export const FeaturedGigs = withQuery(function FeaturedGigs() {
	const { data: cache, isLoadingError } = useQuery({
		queryKey: ['gigs', {}],
		queryFn: () => fetchGigs({}),
	});
	const gigs = useHydrated(cache)?.gigs;
	return (
		<Row
			count={4}
			height="min-h-[29rem] sm:min-h-[25rem]"
			className="sm:grid-cols-2"
			cards={gigs?.slice(0, 4).map((gig) => (
				<GigCard key={gig.id} gig={gig} />
			))}
			none={
				gigs?.length === 0 ? (
					<NoGigs />
				) : !gigs && isLoadingError ? (
					unread('gigs')
				) : null
			}
		/>
	);
});

export const FeaturedTalent = withQuery(function FeaturedTalent() {
	const { data: cache, isLoadingError } = useQuery({
		queryKey: ['talent-list', {}],
		queryFn: () => fetchTalent({}),
	});
	const talent = useHydrated(cache)?.talent;
	return (
		<Row
			count={3}
			height="min-h-[21rem] lg:min-h-[11rem]"
			className="sm:grid-cols-2 lg:grid-cols-3"
			cards={talent?.slice(0, 3).map((t) => (
				<TalentCard key={t.user_id} talent={t} />
			))}
			none={
				talent?.length === 0 ? (
					<NoTalent />
				) : !talent && isLoadingError ? (
					unread('talent')
				) : null
			}
		/>
	);
});
