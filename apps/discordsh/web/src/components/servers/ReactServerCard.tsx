import { memo, useState, useCallback } from 'react';
import {
	ArrowBigUp,
	BadgeCheck,
	Bot,
	ExternalLink,
	Star,
	Users,
} from 'lucide-react';
import type { ServerCard } from '@/lib/servers/types';
import {
	CATEGORY_MAP,
	buildInviteUrl,
	formatMemberCount,
	listingHref,
	recordEvent,
	safeImageUrl,
} from '@/lib/servers';
import { refusalTone } from '@/lib/servers/voteMessage';
import { toast } from '@/lib/toast';

// ── Vote button (interactive island) ────────────────────────────────
// Isolated component so vote state changes only re-render this subtree,
// not the entire card shell (Million.js "block" pattern in React).

/** true when the vote counted; otherwise what to tell the voter, if anything. */
export type VoteResult = true | string;

interface VoteProps {
	serverId: string;
	serverName: string;
	voteCount: number;
	onVote?: (serverId: string) => Promise<VoteResult>;
}

const CardVoteButton = memo(function CardVoteButton({
	serverId,
	serverName,
	voteCount,
	onVote,
}: VoteProps) {
	const [voted, setVoted] = useState(false);
	// The count the vote landed on: a parent that adds the vote itself moves
	// voteCount past it, and the card stops adding its own.
	const [votedAt, setVotedAt] = useState<number | null>(null);
	const [voting, setVoting] = useState(false);

	const handleVote = useCallback(async () => {
		if (voting || !onVote) return;
		if (voted) {
			toast(
				`Your vote for ${serverName} counted. You can vote for it again in 12 hours.`,
				'info',
			);
			return;
		}
		setVoting(true);
		try {
			const result = await onVote(serverId);
			if (result === true) {
				setVoted(true);
				setVotedAt(voteCount);
				toast(`Vote counted for ${serverName}. Thank you!`, 'success');
			} else if (result) toast(result, refusalTone(result));
		} finally {
			setVoting(false);
		}
	}, [voted, voting, onVote, serverId, serverName, voteCount]);

	const count = formatMemberCount(
		voteCount + (votedAt !== null && voteCount === votedAt ? 1 : 0),
	);
	if (!onVote) {
		return (
			<span className="dc-btn dc-vote dc-vote-static" title="Votes">
				<ArrowBigUp size={16} />
				<span>{count}</span>
			</span>
		);
	}

	return (
		<button
			type="button"
			className="dc-btn dc-vote"
			data-voted={voted || undefined}
			onClick={handleVote}
			disabled={voting}
			aria-label={`Vote for ${serverName}`}>
			<ArrowBigUp size={16} fill={voted ? 'currentColor' : 'none'} />
			<span>{count}</span>
		</button>
	);
});

// A listing without a banner still gets one of its own: the same name
// always lands on the same hue, so a card is recognisable at a glance.
export function bannerHue(name: string): number {
	let h = 0;
	for (let i = 0; i < name.length; i++) h = (h * 31 + name.charCodeAt(i)) | 0;
	// Kept between teal and pink, the site's own part of the wheel.
	return 180 + (Math.abs(h) % 150);
}

// ── Server card (static shell) ──────────────────────────────────────
// React.memo skips re-render when the server object reference is unchanged.
// The optimistic vote update in ReactServerGrid preserves references for
// non-voted cards, so only the voted card's shell re-renders.

interface Props {
	server: ServerCard;
	onVote?: (serverId: string) => Promise<VoteResult>;
	/** Off while /listings is not live: there is no page to link to yet. */
	linked?: boolean;
}

export const ReactServerCard = memo(function ReactServerCard({
	server,
	onVote,
	linked = false,
}: Props) {
	const href = linked ? listingHref(server) : undefined;
	const isBot = server.kind === 'bot';
	const categories = server.categories
		.map((id) => CATEGORY_MAP.get(id))
		.filter((c) => !!c)
		.slice(0, 3);

	const iconUrl = safeImageUrl(server.icon_url);
	const bannerUrl = safeImageUrl(server.banner_url);
	const hue = bannerHue(server.name);

	const initials = server.name
		.split(/\s+/)
		.slice(0, 2)
		.map((w) => w[0])
		.join('')
		.toUpperCase();

	const icon = iconUrl ? (
		<img
			src={iconUrl}
			alt=""
			width={56}
			height={56}
			loading="lazy"
			decoding="async"
		/>
	) : (
		<span>{initials}</span>
	);

	const online = !isBot ? (server.presence_count ?? 0) : 0;

	return (
		<article className="server-card dc-card">
			<div
				className="dc-banner"
				style={
					bannerUrl
						? undefined
						: {
								background: `linear-gradient(120deg, hsl(${hue} 50% 30%), hsl(${hue + 40} 55% 20%))`,
							}
				}>
				{bannerUrl && (
					<img
						src={bannerUrl}
						alt=""
						width={352}
						height={72}
						loading="lazy"
						decoding="async"
					/>
				)}
			</div>

			<div className="dc-body">
				<div className="dc-top">
					{href ? (
						<a
							href={href}
							className="dc-icon"
							tabIndex={-1}
							aria-hidden="true">
							{icon}
						</a>
					) : (
						<div className="dc-icon">{icon}</div>
					)}
					<div className="dc-flags">
						{server.featured && (
							<span
								className="dc-flag dc-flag-star"
								title="Featured">
								<Star size={11} fill="currentColor" /> Featured
							</span>
						)}
						{server.verified && (
							<span
								className="dc-flag dc-flag-ok"
								title="Its owner proved it is theirs">
								<BadgeCheck size={12} /> Verified
							</span>
						)}
						{server.language && (
							<span className="dc-flag" title="Language">
								{server.language.toUpperCase()}
							</span>
						)}
					</div>
				</div>

				<h3 className="dc-name">
					{href ? (
						<a href={href} className="sc-name dsc-name-link">
							{server.name}
						</a>
					) : (
						<span className="sc-name">{server.name}</span>
					)}
				</h3>
				<p className="dc-summary">{server.summary}</p>

				{categories.length > 0 && (
					<div className="dc-cats">
						{categories.map((cat) => (
							<span key={cat!.id} className="dc-cat">
								{cat!.label}
							</span>
						))}
					</div>
				)}
			</div>

			<div className="dc-foot">
				<div className="dc-stats">
					{online > 0 && (
						<span className="dc-stat">
							<span className="dc-dot" aria-hidden="true" />
							{formatMemberCount(online)} online
						</span>
					)}
					<span className="dc-stat">
						{isBot ? (
							<>
								<Bot size={13} />
								{formatMemberCount(
									server.server_count ?? 0,
								)}{' '}
								servers
							</>
						) : (
							<>
								<Users size={13} />
								{formatMemberCount(server.member_count)} members
							</>
						)}
					</span>
				</div>

				<div className="dc-actions">
					<CardVoteButton
						serverId={server.server_id}
						serverName={server.name}
						voteCount={server.vote_count}
						onVote={onVote}
					/>
					{server.invite_code ? (
						<a
							className="dc-btn dc-join"
							href={buildInviteUrl(server.invite_code)}
							target="_blank"
							rel="noopener noreferrer"
							aria-label={`Join ${server.name}`}
							onClick={() =>
								linked && recordEvent(server.server_id, 'join')
							}>
							Join <ExternalLink size={13} />
						</a>
					) : (
						href && (
							<a
								className="dc-btn dc-join"
								href={href}
								aria-label={`View ${server.name}`}>
								View
							</a>
						)
					)}
				</div>
			</div>
		</article>
	);
});
