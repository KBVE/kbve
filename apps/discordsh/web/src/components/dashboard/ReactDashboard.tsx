import { useCallback, useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { safeImageUrl, verifyServer } from '@/lib/servers';
import {
	getListing,
	listingHref,
	loadMe,
	type ListingDetail,
	type Me,
	type OwnedListing,
} from '@/lib/servers/ownerApi';
import { requestSignIn } from '@/lib/navAuth';
import { toast } from '@/lib/toast';
import { ReactSubmitForm } from '../servers/ReactSubmitForm';
import { ReactBotForm } from './ReactBotForm';
import { DbSkeleton } from './DbSkeleton';
import { VanityPanel } from './VanityPanel';
import {
	BadgePanel,
	HookPanel,
	LanguageSelect,
	StatsPanel,
} from './ListingTools';

const STATUS: Record<number, { label: string; tone: string }> = {
	1: { label: 'Live', tone: 'ok' },
	2: { label: 'Pending', tone: 'wait' },
	3: { label: 'Hidden', tone: 'off' },
	4: { label: 'Banned', tone: 'bad' },
};

type Load = 'loading' | 'anon' | 'unavailable' | Me;

type Panel = 'stats' | 'hook' | 'badge';

const PANELS: { id: Panel; label: string }[] = [
	{ id: 'stats', label: 'Stats' },
	{ id: 'hook', label: 'Webhook' },
	{ id: 'badge', label: 'Badge' },
];

function thisMonth(l: OwnedListing): number {
	const month = new Date().toISOString().slice(0, 7) + '-01';
	const latest = l.latest_month[0];
	return latest?.month === month ? latest.votes : 0;
}

function BotEditor({ id, onSaved }: { id: string; onSaved: () => void }) {
	const [bot, setBot] = useState<ListingDetail | 'loading' | 'unavailable'>(
		'loading',
	);
	useEffect(() => {
		void getListing(id).then(setBot);
	}, [id]);
	if (bot === 'loading') return <p className="db-quiet">Loading…</p>;
	if (bot === 'unavailable')
		return <p className="db-quiet">This bot cannot be edited right now.</p>;
	return <ReactBotForm bot={bot} onSaved={onSaved} />;
}

function Listing({
	listing,
	onChanged,
}: {
	listing: OwnedListing;
	onChanged: () => void;
}) {
	const [editing, setEditing] = useState(false);
	const [panel, setPanel] = useState<Panel | null>(null);
	// Both fields arrive with the directory migration, and so does
	// everything this row offers beyond editing and verifying.
	const directory = listing.language !== undefined;
	const href = listingHref(listing);
	const [verifying, setVerifying] = useState(false);
	const [botInvite, setBotInvite] = useState<string | null>(null);
	const status = STATUS[listing.status] ?? { label: 'Unknown', tone: 'off' };
	const icon = safeImageUrl(listing.icon_url);

	const verify = useCallback(async () => {
		setVerifying(true);
		try {
			const res = await verifyServer(listing.listing_id);
			setBotInvite(res.bot_invite_url ?? null);
			if (res.success) {
				toast(
					`Verified. ${listing.name} has the badge now.`,
					'success',
				);
				onChanged();
			} else toast(res.message ?? 'Verification failed.', 'error');
		} catch {
			toast('Verification failed. Try again.', 'error');
		} finally {
			setVerifying(false);
		}
	}, [listing.listing_id, listing.name, onChanged]);

	return (
		<li className="db-item" data-db-listing={listing.listing_id}>
			<div className="db-row">
				<span className="db-icon">
					{icon ? <img src={icon} alt="" /> : listing.name.charAt(0)}
				</span>
				<div className="db-text">
					<div className="db-name-line">
						<strong className="db-name">{listing.name}</strong>
						<span className={`db-status db-${status.tone}`}>
							{status.label}
						</span>
						{listing.verified_at ? (
							<span className="db-status db-ok">Verified</span>
						) : (
							<span className="db-status db-wait">
								Not verified
							</span>
						)}
					</div>
					<p className="db-summary">{listing.summary}</p>
					<p className="db-meta">
						{thisMonth(listing)} this month · {listing.vote_count}{' '}
						all time
						{listing.invite_code && (
							<>
								{' · '}
								<a
									href={`https://discord.gg/${encodeURIComponent(listing.invite_code)}`}
									target="_blank"
									rel="noopener noreferrer">
									discord.gg/{listing.invite_code}
								</a>
							</>
						)}
						{directory && (
							<>
								{' · '}
								<a href={href} data-db-page>
									Public page
								</a>
							</>
						)}
					</p>
				</div>
				<div className="db-actions">
					<button
						type="button"
						className="db-btn"
						aria-expanded={editing}
						onClick={() => setEditing((e) => !e)}>
						{editing ? 'Close' : 'Edit'}
					</button>
					{!listing.verified_at && listing.kind === 'server' && (
						<button
							type="button"
							className="db-btn db-btn-primary"
							disabled={verifying}
							onClick={verify}>
							{verifying ? 'Verifying…' : 'Verify'}
						</button>
					)}
				</div>
			</div>
			{listing.invite_dead && (
				<div className="db-warn" role="alert" data-db-dead>
					The invite is dead, so this listing is hidden from every
					list.{' '}
					<button
						type="button"
						className="db-link"
						onClick={() => setEditing(true)}>
						Update it
					</button>
				</div>
			)}
			{directory && (
				<div className="db-tools">
					<LanguageSelect listing={listing} />
					<div className="db-tabs">
						{PANELS.map((p) => (
							<button
								key={p.id}
								type="button"
								className="db-btn db-btn-small"
								aria-expanded={panel === p.id}
								onClick={() =>
									setPanel((c) => (c === p.id ? null : p.id))
								}>
								{p.label}
							</button>
						))}
					</div>
				</div>
			)}
			{panel && (
				<div className="db-panel-body">
					{panel === 'stats' && (
						<StatsPanel listingId={listing.listing_id} />
					)}
					{panel === 'hook' && <HookPanel listing={listing} />}
					{panel === 'badge' && (
						<BadgePanel listing={listing} href={href} />
					)}
				</div>
			)}
			{botInvite && (
				<div className="db-note">
					Verifying needs the discord.sh bot in your server.{' '}
					<a
						href={botInvite}
						target="_blank"
						rel="noopener noreferrer">
						Add the bot to your server
					</a>
				</div>
			)}
			{editing && (
				<div className="db-editor">
					{listing.kind === 'bot' ? (
						<BotEditor
							id={listing.listing_id}
							onSaved={onChanged}
						/>
					) : (
						<ReactSubmitForm
							listing={listing}
							onSaved={onChanged}
						/>
					)}
				</div>
			)}
		</li>
	);
}

export function ReactDashboard() {
	const [state, setState] = useState<Load>('loading');

	const load = useCallback(() => {
		void loadMe().then(setState);
	}, []);

	const staffSlot =
		typeof state === 'object' && state.staff
			? document.querySelector('[data-db-staff-slot]')
			: null;

	useEffect(load, [load]);

	if (state === 'loading') return <DbSkeleton />;
	if (state === 'anon') {
		return (
			<div className="db-panel">
				<h2>You are not signed in</h2>
				<p>Sign in to manage the servers you have listed.</p>
				<button
					type="button"
					className="db-btn db-btn-primary"
					onClick={requestSignIn}>
					Sign in
				</button>
			</div>
		);
	}
	if (state === 'unavailable') {
		return (
			<div className="db-panel">
				<h2>Your servers cannot be shown right now</h2>
				<button type="button" className="db-btn" onClick={load}>
					Try again
				</button>
			</div>
		);
	}
	const staffLink =
		staffSlot &&
		createPortal(
			<a className="db-btn" href="/staff/">
				Staff
			</a>,
			staffSlot,
		);
	if (state.listings.length === 0) {
		return (
			<>
				<div className="db-panel">
					{staffLink}
					<h2>Nothing listed yet</h2>
					<p>
						List a server and it shows up here to edit and verify.
					</p>
					<a
						className="db-btn db-btn-primary"
						href="/servers/submit/">
						List your server
					</a>
				</div>
				<VanityPanel listings={state.listings} />
			</>
		);
	}
	return (
		<>
			<ul className="db-list">
				{staffLink}
				{state.listings.map((l) => (
					<Listing key={l.listing_id} listing={l} onChanged={load} />
				))}
			</ul>
			<VanityPanel listings={state.listings} />
		</>
	);
}
