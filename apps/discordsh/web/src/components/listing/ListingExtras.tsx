import { createPortal } from 'react-dom';
import { BadgeSnippet } from './BadgeSnippet';
import { ListingReviews } from './ListingReviews';
import {
	describe,
	loaded,
	patchListing,
	useListingState,
	useSlot,
} from './listingModel';

/**
 * The reviews and the owner's badge snippet, below the listing's About. Its
 * own island so the page's first one does not wait on them.
 */
export function ListingExtras() {
	const s = useListingState();
	const l = loaded(s);
	const reviews = useSlot('reviews', !!l);
	const badge = useSlot('badge', !!l);
	if (!l) return null;
	return (
		<>
			{reviews &&
				createPortal(
					<ListingReviews
						key={l.listing_id}
						listing={l}
						signedIn={s.user !== null}
						initial={s.reviews}
						onMine={(rating) =>
							patchListing(() => ({ my_rating: rating }))
						}
					/>,
					reviews,
				)}
			{badge &&
				l.is_owner &&
				createPortal(
					<BadgeSnippet
						listingId={l.listing_id}
						pageUrl={describe(l).pageUrl}
					/>,
					badge,
				)}
		</>
	);
}
