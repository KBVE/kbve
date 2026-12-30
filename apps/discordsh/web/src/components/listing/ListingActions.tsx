import { useCallback, useEffect, useState } from 'react';
import {
	ArrowBigUp,
	BadgeCheck,
	Bell,
	BellOff,
	Flag,
	Heart,
	Link2,
	Pencil,
	Rocket,
} from 'lucide-react';
import {
	bumpListing,
	castVote,
	setFavorite,
	setReminder,
	verifyServer,
} from '@/lib/servers';
import type { ListingDetail } from '@/lib/servers';
import { requestSignIn } from '@/lib/navAuth';
import { useHCaptcha } from '@/lib/servers/useHCaptcha';
import {
	SIGN_IN_TO_VOTE,
	describeVoteRefusal,
	isSignInRefusal,
	alreadyVoted,
	refusalTone,
	voteWait,
} from '@/lib/servers/voteMessage';
import { lockedFor, rememberVote } from '@/lib/servers/voteLock';
import { toast } from '@/lib/toast';
import type { VoteResult } from '../servers/ReactServerCard';
import { ReportDialog } from './ReportDialog';
import { copyText } from './Stars';
import { STATUS, describe, number, patchListing } from './listingModel';

const CAPTCHA_FAILED = 'The captcha could not be completed. Try again.';

/** Everything a visitor can do to the listing, and the state it leaves. */
export function useListingActions(l: ListingDetail, user: string | null) {
	const signedIn = user !== null;
	const [busy, setBusy] = useState<string | null>(null);
	const [reporting, setReporting] = useState(false);
	const [botInvite, setBotInvite] = useState<string | null>(null);
	const [, setTick] = useState(0);
	const [refused, setRefused] = useState(false);
	const { containerRef, execute, reset } = useHCaptcha();

	const wait = voteWait(l.my_vote_at);
	// A cooldown refusal with no my_vote_at to count from still means no.
	const waiting = !!wait || refused;

	// The countdown is worked out on render, so it needs one now and then.
	useEffect(() => {
		if (!wait) return;
		const t = setInterval(() => setTick((n) => n + 1), 30_000);
		return () => clearInterval(t);
	}, [wait]);

	const captcha = useCallback(async () => {
		try {
			return await execute();
		} finally {
			reset();
		}
	}, [execute, reset]);

	const guard = useCallback(
		async (name: string, run: () => Promise<void>) => {
			if (!signedIn) {
				requestSignIn();
				return;
			}
			if (busy) return;
			setBusy(name);
			try {
				await run();
			} catch {
				toast(CAPTCHA_FAILED, 'error');
			} finally {
				setBusy(null);
			}
		},
		[signedIn, busy],
	);

	const vote = () =>
		guard('vote', async () => {
			const res = await castVote(l.listing_id, await captcha());
			if (user)
				rememberVote(
					user,
					l.listing_id,
					res.success ? undefined : res.message,
				);
			if (res.success) {
				patchListing((x) => ({
					vote_count: x.vote_count + 1,
					month_votes: x.month_votes + 1,
					my_vote_at: new Date().toISOString(),
				}));
				toast(`Vote counted for ${l.name}. Thank you!`, 'success');
				return;
			}
			if (isSignInRefusal(res.message)) {
				toast(SIGN_IN_TO_VOTE, 'info');
				return requestSignIn();
			}
			if (/cooldown/i.test(res.message ?? '')) setRefused(true);
			const said = describeVoteRefusal(res.message);
			toast(said, refusalTone(said));
		});

	const voteOther = useCallback(
		async (id: string): Promise<VoteResult> => {
			if (!signedIn) {
				requestSignIn();
				return SIGN_IN_TO_VOTE;
			}
			const left = user ? lockedFor(user, id) : 0;
			if (left > 0) return alreadyVoted(left);
			try {
				const res = await castVote(id, await captcha());
				if (user)
					rememberVote(
						user,
						id,
						res.success ? undefined : res.message,
					);
				if (res.success) return true;
				if (isSignInRefusal(res.message)) requestSignIn();
				return describeVoteRefusal(res.message);
			} catch {
				return CAPTCHA_FAILED;
			}
		},
		[signedIn, user, captcha],
	);

	const bump = () =>
		guard('bump', async () => {
			const res = await bumpListing(l.listing_id, await captcha());
			if (res.anon) return requestSignIn();
			if (res.success) {
				patchListing(() => ({ bumped_at: res.bumped_at ?? null }));
				toast(
					res.message ?? `Bumped. ${l.name} moves up the directory.`,
					'success',
				);
				return;
			}
			const said = res.message ?? 'Not bumped.';
			// A bump inside its cooldown is a wait, not a failure.
			toast(said, /again after/i.test(said) ? 'info' : 'error');
		});

	const toggle = (field: 'favorited' | 'reminded') =>
		guard(field, async () => {
			const on = !l[field];
			const res = await (
				field === 'favorited' ? setFavorite : setReminder
			)(l.listing_id, on);
			if (res.anon) return requestSignIn();
			if (!res.success) {
				toast(res.message ?? 'That did not save. Try again.', 'error');
				return;
			}
			patchListing(() =>
				field === 'favorited' ? { favorited: on } : { reminded: on },
			);
			toast(
				field === 'favorited'
					? on
						? `Added ${l.name} to your favorites.`
						: `Removed ${l.name} from your favorites.`
					: on
						? 'Reminder on. We will tell you when you can vote again.'
						: 'Reminder off.',
				'success',
			);
		});

	const verify = () =>
		guard('verify', async () => {
			const res = await verifyServer(l.listing_id);
			setBotInvite(res.bot_invite_url ?? null);
			if (res.success) {
				patchListing(() => ({ status: 1, verified: true }));
				toast('Verified. It has the badge now.', 'success');
			} else toast(res.message ?? 'Verification failed.', 'error');
		});

	const share = async () => {
		const url = describe(l).pageUrl;
		if (await copyText(url)) toast('Link copied.', 'success');
		// Left up long enough to copy by hand.
		else toast(url, 'info', { duration: 12_000 });
	};

	const report = () => (signedIn ? setReporting(true) : requestSignIn());

	return {
		signedIn,
		busy,
		wait,
		waiting,
		botInvite,
		reporting,
		setReporting,
		containerRef,
		captcha,
		vote,
		voteOther,
		bump,
		toggle,
		verify,
		share,
		report,
	};
}

export type ListingActions = ReturnType<typeof useListingActions>;

type Parts = { l: ListingDetail; a: ListingActions };

export function VerifiedPill({ l }: { l: ListingDetail }) {
	if (!l.verified) return null;
	return (
		<span
			className="dsl-pill dsl-pill-ok"
			title="Its owner proved it is theirs">
			<BadgeCheck size={13} /> Verified
		</span>
	);
}

export function VoteButton({ l, a }: Parts) {
	if (l.status !== 1) return null;
	return (
		<>
			<button
				type="button"
				className="dsl-btn dsl-btn-lg dsl-vote"
				onClick={a.vote}
				disabled={a.busy === 'vote' || a.waiting}
				data-voted={a.waiting || undefined}>
				<ArrowBigUp
					size={18}
					fill={a.waiting ? 'currentColor' : 'none'}
				/>
				Vote
				<span className="dsl-vote-count">
					{number.format(l.vote_count)}
				</span>
			</button>
			{a.wait && (
				<p className="dsl-cooldown">You can vote again in {a.wait}</p>
			)}
		</>
	);
}

export function Tools({ l, a }: Parts) {
	return (
		<div className="dsl-tools">
			{l.status === 1 && (
				<>
					<button
						type="button"
						className="dsl-tool"
						onClick={a.bump}
						disabled={a.busy === 'bump'}>
						<Rocket size={16} /> <span>Bump</span>
					</button>
					<button
						type="button"
						className="dsl-tool"
						aria-pressed={l.favorited}
						onClick={() => a.toggle('favorited')}>
						<Heart
							size={16}
							fill={l.favorited ? 'currentColor' : 'none'}
						/>{' '}
						<span>{l.favorited ? 'Favorited' : 'Favorite'}</span>
					</button>
					<button
						type="button"
						className="dsl-tool"
						aria-pressed={l.reminded}
						onClick={() => a.toggle('reminded')}>
						{l.reminded ? (
							<BellOff size={16} />
						) : (
							<Bell size={16} />
						)}{' '}
						<span>{l.reminded ? 'Reminder on' : 'Remind me'}</span>
					</button>
				</>
			)}
			<button type="button" className="dsl-tool" onClick={a.share}>
				<Link2 size={16} /> <span>Share</span>
			</button>
			{l.is_owner && (
				<a className="dsl-tool dsl-tool-edit" href="/dashboard/">
					<Pencil size={15} /> <span>Edit in dashboard</span>
				</a>
			)}
		</div>
	);
}

/** What the owner and staff are told, and the report form when it is open. */
export function Status({ l, a }: Parts) {
	const isBot = l.kind === 'bot';
	return (
		<>
			<div ref={a.containerRef} className="hidden" />
			{isBot && l.status === 2 && (
				<p className="dsl-status">
					Waiting on staff review: only you and staff can see this
					page.
				</p>
			)}
			{!isBot && l.is_owner && !l.verified && l.status <= 2 && (
				<div className="dsl-status dsl-status-soft">
					<p>
						Verify that you own this server for the Verified badge.
						Add the discord.sh bot, then verify: it reads who owns
						the server, and nothing else.
					</p>
					<div className="dsl-status-actions">
						<button
							type="button"
							className="dsl-btn dsl-btn-primary"
							onClick={a.verify}
							disabled={a.busy === 'verify'}>
							{a.busy === 'verify'
								? 'Verifying…'
								: 'Verify ownership'}
						</button>
						{a.botInvite && (
							<a
								className="dsl-btn"
								href={a.botInvite}
								target="_blank"
								rel="noopener noreferrer">
								Add the discord.sh bot first
							</a>
						)}
					</div>
				</div>
			)}
			{STATUS[l.status] && (
				<p className="dsl-status">{STATUS[l.status]}</p>
			)}
			{l.is_owner && l.invite_dead && (
				<p className="dsl-status">
					The invite has stopped working, so the listing is out of the
					directory. <a href="/dashboard/">Give it a new invite</a>.
				</p>
			)}
			{a.reporting && (
				<ReportDialog
					listingId={l.listing_id}
					captcha={a.captcha}
					onClose={() => a.setReporting(false)}
				/>
			)}
		</>
	);
}

export function AboutHint({ l }: { l: ListingDetail }) {
	if (l.description || !l.is_owner) return null;
	return (
		<p className="dsl-quiet dsl-hint">
			No description yet. <a href="/dashboard/">Add one</a> so people know
			what they are joining.
		</p>
	);
}

export function ReportLink({ l, a }: Parts) {
	if (l.status !== 1 || l.is_owner) return null;
	return (
		<button type="button" className="dsl-report-link" onClick={a.report}>
			<Flag size={13} /> Report this listing
		</button>
	);
}
