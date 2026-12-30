import { useCallback, useEffect, useRef, useState } from 'react';
import {
	deleteReview,
	listReviews,
	putReview,
	replyReview,
} from '@/lib/servers';
import type { ListingDetail, Review } from '@/lib/servers';
import { requestSignIn } from '@/lib/navAuth';
import { renderMarkdown } from '@/lib/markdown';
import { toast } from '@/lib/toast';
import { Stars } from './Stars';

const PAGE = 10;
const VOTE_FIRST = 'Vote for this listing before reviewing it.';

function day(iso: string) {
	return new Date(iso).toLocaleDateString('en', {
		year: 'numeric',
		month: 'short',
		day: 'numeric',
	});
}

function ReplyEditor({
	review,
	onSaved,
}: {
	review: Review;
	onSaved: (reply: string | null) => void;
}) {
	const [open, setOpen] = useState(false);
	const [text, setText] = useState(review.reply ?? '');
	const [busy, setBusy] = useState(false);

	if (!open) {
		return (
			<button
				type="button"
				className="dsl-link-btn"
				onClick={() => setOpen(true)}>
				{review.reply ? 'Edit reply' : 'Reply'}
			</button>
		);
	}
	return (
		<form
			className="dsl-reply-form"
			onSubmit={async (e) => {
				e.preventDefault();
				setBusy(true);
				const reply = text.trim() || null;
				const res = await replyReview(review.review_id, reply);
				setBusy(false);
				if (res.success) {
					onSaved(reply);
					setOpen(false);
					toast(reply ? 'Reply saved.' : 'Reply removed.', 'success');
				} else
					toast(
						res.message ?? 'The reply could not be saved.',
						'error',
					);
			}}>
			<textarea
				rows={2}
				maxLength={1000}
				value={text}
				aria-label="Your reply"
				onChange={(e) => setText(e.target.value)}
			/>
			<div className="dsl-row">
				<button
					type="submit"
					className="dsl-btn dsl-btn-primary"
					disabled={busy}>
					{text.trim() ? 'Save reply' : 'Remove reply'}
				</button>
				<button
					type="button"
					className="dsl-btn"
					onClick={() => setOpen(false)}>
					Cancel
				</button>
			</div>
		</form>
	);
}

function MyReview({
	listing,
	signedIn,
	onChanged,
}: {
	listing: ListingDetail;
	signedIn: boolean;
	onChanged: (rating: number | null) => void;
}) {
	const [rating, setRating] = useState<number>(listing.my_rating ?? 0);
	const [body, setBody] = useState('');
	const [busy, setBusy] = useState(false);

	if (!signedIn) {
		return (
			<p className="dsl-quiet">
				<button
					type="button"
					className="dsl-link-btn"
					onClick={requestSignIn}>
					Sign in
				</button>{' '}
				and vote to leave a review.
			</p>
		);
	}

	const save = async () => {
		if (!rating) return;
		setBusy(true);
		const res = await putReview(listing.listing_id, rating, body);
		setBusy(false);
		if (res.anon) return requestSignIn();
		if (res.success) {
			toast('Review saved.', 'success');
			onChanged(rating);
		} else if (res.message === VOTE_FIRST) {
			toast(
				'Only people who have voted can review. Vote for it first, then come back.',
				'info',
			);
		} else toast(res.message ?? 'The review could not be saved.', 'error');
	};

	const remove = async () => {
		setBusy(true);
		const res = await deleteReview(listing.listing_id);
		setBusy(false);
		if (res.success) {
			setRating(0);
			setBody('');
			toast('Review deleted.', 'success');
			onChanged(null);
		} else
			toast(res.message ?? 'The review could not be deleted.', 'error');
	};

	return (
		<form
			className="dsl-panel dsl-review-form"
			onSubmit={(e) => {
				e.preventDefault();
				void save();
			}}>
			<h3>{listing.my_rating ? 'Your review' : 'Write a review'}</h3>
			{!listing.my_vote_at && (
				<p className="dsl-quiet">
					Reviews are open to people who have voted for it.
				</p>
			)}
			<fieldset className="dsl-rate">
				<legend className="sr-only">Rating</legend>
				{[1, 2, 3, 4, 5].map((n) => (
					<label
						key={n}
						className={
							n <= rating ? 'dsl-star-on' : 'dsl-star-off'
						}>
						<input
							type="radio"
							name="dsl-rating"
							value={n}
							checked={rating === n}
							onChange={() => setRating(n)}
							aria-label={`${n} star${n > 1 ? 's' : ''}`}
						/>
						★
					</label>
				))}
			</fieldset>
			<textarea
				rows={3}
				maxLength={1000}
				placeholder="What is it like? (optional)"
				aria-label="Review"
				value={body}
				onChange={(e) => setBody(e.target.value)}
			/>
			<div className="dsl-row">
				<button
					type="submit"
					className="dsl-btn dsl-btn-primary"
					disabled={!rating || busy}>
					Save review
				</button>
				{listing.my_rating != null && (
					<button
						type="button"
						className="dsl-btn"
						disabled={busy}
						onClick={remove}>
						Delete review
					</button>
				)}
			</div>
		</form>
	);
}

export function ListingReviews({
	listing,
	signedIn,
	onMine,
	initial,
}: {
	listing: ListingDetail;
	signedIn: boolean;
	onMine: (rating: number | null) => void;
	/** The first page, when the server already had it. */
	initial?: { reviews: Review[]; total: number } | null;
}) {
	const [reviews, setReviews] = useState<Review[]>(initial?.reviews ?? []);
	const [total, setTotal] = useState(initial?.total ?? 0);
	const [page, setPage] = useState(1);
	const [state, setState] = useState<'loading' | 'ok' | 'off'>(
		initial ? 'ok' : 'loading',
	);
	const seeded = useRef(!!initial);

	const load = useCallback(
		async (p: number) => {
			const data = await listReviews(listing.listing_id, p, PAGE);
			if (!data) {
				if (p === 1) setState('off');
				return;
			}
			setReviews((prev) =>
				p === 1 ? data.reviews : [...prev, ...data.reviews],
			);
			setTotal(data.total);
			setPage(p);
			setState('ok');
		},
		[listing.listing_id],
	);

	useEffect(() => {
		if (seeded.current) {
			seeded.current = false;
			return;
		}
		void load(1);
	}, [load]);

	if (state === 'off') return null;

	return (
		<section className="dsl-reviews" aria-labelledby="dsl-reviews-title">
			<h2 id="dsl-reviews-title">
				Reviews
				{total > 0 && <span className="dsl-quiet"> ({total})</span>}
			</h2>
			{listing.rating_count > 0 && listing.rating_avg != null && (
				<div className="dsl-score">
					<span className="dsl-score-value">
						{listing.rating_avg.toFixed(1)}
					</span>
					<div className="dsl-score-meta">
						<Stars value={listing.rating_avg} />
						<span className="dsl-quiet">
							{listing.rating_count} rating
							{listing.rating_count === 1 ? '' : 's'}
						</span>
					</div>
				</div>
			)}
			{!listing.is_owner && (
				<MyReview
					listing={listing}
					signedIn={signedIn}
					onChanged={(r) => {
						onMine(r);
						void load(1);
					}}
				/>
			)}
			{state === 'ok' && reviews.length === 0 && (
				<p className="dsl-quiet">No reviews yet.</p>
			)}
			<ul className="dsl-review-list">
				{reviews.map((r) => (
					<li
						key={r.review_id}
						className="dsl-review"
						data-review={r.review_id}>
						<div className="dsl-review-head">
							<strong>{r.username ?? 'Someone'}</strong>
							<Stars value={r.rating} size="sm" />
							<span className="dsl-quiet">
								{day(r.created_at)}
							</span>
						</div>
						{r.body && (
							<div className="dsl-text dsl-prose">
								{renderMarkdown(r.body)}
							</div>
						)}
						{r.reply && (
							<div className="dsl-owner-reply">
								<span className="dsl-quiet">Owner reply</span>
								<div className="dsl-text dsl-prose">
									{renderMarkdown(r.reply)}
								</div>
							</div>
						)}
						{listing.is_owner && (
							<ReplyEditor
								review={r}
								onSaved={(reply) =>
									setReviews((list) =>
										list.map((x) =>
											x.review_id === r.review_id
												? { ...x, reply }
												: x,
										),
									)
								}
							/>
						)}
					</li>
				))}
			</ul>
			{reviews.length < total && (
				<button
					type="button"
					className="dsl-btn"
					onClick={() => void load(page + 1)}>
					More reviews
				</button>
			)}
		</section>
	);
}
