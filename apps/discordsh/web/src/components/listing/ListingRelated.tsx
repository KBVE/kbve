import { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { relatedListings } from '@/lib/servers';
import type { ListingDetail, ServerCard } from '@/lib/servers';
import { ReactServerCard } from '../servers/ReactServerCard';
import type { VoteResult } from '../servers/ReactServerCard';
import { loaded, useListingState, useSlot } from './listingModel';

const RELATED = 4;

function Related({
	listing,
	onVote,
}: {
	listing: ListingDetail;
	onVote: (id: string) => Promise<VoteResult>;
}) {
	const [cards, setCards] = useState<ServerCard[]>([]);

	useEffect(() => {
		let gone = false;
		void relatedListings(
			listing.kind,
			listing.categories[0] ?? null,
			RELATED + 1,
		).then((all) => {
			if (gone) return;
			setCards(
				all
					.filter((c) => c.server_id !== listing.listing_id)
					.slice(0, RELATED),
			);
		});
		return () => {
			gone = true;
		};
	}, [listing.kind, listing.categories, listing.listing_id]);

	if (cards.length === 0) return null;
	return (
		<section className="dsl-related" aria-labelledby="dsl-related-title">
			<h2 id="dsl-related-title">More like this</h2>
			<div className="dsl-related-grid">
				{cards.map((c) => (
					<ReactServerCard
						key={c.server_id}
						server={c}
						linked
						onVote={onVote}
					/>
				))}
			</div>
		</section>
	);
}

/**
 * "More like this", at the foot of the listing. The element it renders is
 * what `client:visible` watches: it sits right after the listing, where the
 * cards will go.
 */
export function ListingRelated() {
	const s = useListingState();
	const l = loaded(s);
	const vote = s.voteOther;
	const live = l?.status === 1 && vote !== null;
	const slot = useSlot('related', live);
	return (
		<>
			<div className="dsl-related-mark" aria-hidden="true" />
			{l &&
				vote &&
				live &&
				slot &&
				createPortal(<Related listing={l} onVote={vote} />, slot)}
		</>
	);
}
