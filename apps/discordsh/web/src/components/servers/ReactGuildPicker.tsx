import { useCallback, useEffect, useMemo, useState } from 'react';
import { authBridge } from '@/lib/authBridge';
import { requestSignIn } from '@/lib/navAuth';
import { rememberReturn } from '@/lib/auth/returnTo';
import {
	myGuilds,
	verifyServer,
	type GuildsLoad,
	type OwnedGuild,
} from '@/lib/servers/discordshEdge';
import { useBotPopup } from '@/lib/servers/useBotPopup';
import { ReactSubmitForm } from './ReactSubmitForm';

/**
 * The servers a signed-in visitor owns, read from their Discord sign-in, so
 * listing one is a pick rather than a hunt for an invite.
 */
export function ReactGuildPicker() {
	const [load, setLoad] = useState<GuildsLoad | null>(null);
	const [picked, setPicked] = useState<OwnedGuild | null>(null);
	const [pasting, setPasting] = useState(false);
	const [query, setQuery] = useState('');
	const [refreshing, setRefreshing] = useState(false);

	const refresh = useCallback(async () => {
		setRefreshing(true);
		try {
			setLoad(await myGuilds());
		} finally {
			setRefreshing(false);
		}
	}, []);

	useEffect(() => {
		void refresh();
	}, [refresh]);

	const connect = useCallback(async () => {
		rememberReturn();
		await authBridge.signInWithOAuth('discord');
	}, []);

	const shown = useMemo(() => {
		if (load?.state !== 'ok') return [];
		const q = query.trim().toLowerCase();
		const guilds = q
			? load.guilds.filter((g) => g.name.toLowerCase().includes(q))
			: load.guilds;
		// Unlisted first: those are the ones a visitor came here to list.
		return [...guilds].sort(
			(a, b) =>
				Number(a.listed) - Number(b.listed) ||
				a.name.localeCompare(b.name),
		);
	}, [load, query]);

	if (picked) {
		return (
			<div className="gp-picked">
				<button
					type="button"
					className="gp-back"
					onClick={() => {
						setPicked(null);
						void refresh();
					}}>
					← Pick another server
				</button>
				{picked.listed ? (
					<ClaimGuild key={picked.id} guild={picked} />
				) : (
					<ReactSubmitForm key={picked.id} guild={picked} />
				)}
			</div>
		);
	}

	if (pasting) {
		return (
			<div className="gp-picked">
				<button
					type="button"
					className="gp-back"
					onClick={() => setPasting(false)}>
					← Back to your servers
				</button>
				<ReactSubmitForm />
			</div>
		);
	}

	const paste = (
		<button
			type="button"
			className="gp-back"
			onClick={() => setPasting(true)}>
			Not the owner, or no Discord sign-in? List with an invite link →
		</button>
	);

	if (!load) return <p className="sf-hint">Loading your servers…</p>;

	if (load.state === 'anon') {
		return (
			<Panel title="Sign in with Discord to list a server">
				<p className="sf-hint m-0">
					We list the servers you own, so there is no invite to dig
					out.
				</p>
				<button
					type="button"
					onClick={requestSignIn}
					className="sf-submit">
					Sign in
				</button>
			</Panel>
		);
	}

	if (load.state === 'connect') {
		return (
			<Panel title="Connect Discord to see your servers">
				<p className="sf-hint m-0">
					Discord shares the list of servers you own with discord.sh,
					nothing in them. You come straight back here.
				</p>
				{load.linked ? (
					<p className="sf-hint m-0">
						Use the Discord account linked to this one.
					</p>
				) : (
					<p className="sf-error m-0">
						This account has no Discord linked, so signing in with
						Discord can leave it for a separate one, and your
						listings and votes stay behind. To stay here, list with
						an invite link instead.
					</p>
				)}
				<button
					type="button"
					onClick={() => void connect()}
					className="sf-submit">
					{load.linked ? 'Connect Discord' : 'Sign in with Discord'}
				</button>
				{paste}
			</Panel>
		);
	}

	if (load.state === 'unavailable') {
		return (
			<Panel title="Your servers cannot be loaded">
				<p className="sf-hint m-0">{load.message}</p>
				<button
					type="button"
					onClick={() => void refresh()}
					disabled={refreshing}
					className="sf-submit">
					Try again
				</button>
				{paste}
			</Panel>
		);
	}

	return (
		<section className="gp" aria-label="Your servers">
			<div className="gp-bar">
				<input
					type="search"
					value={query}
					onChange={(e) => setQuery(e.target.value)}
					placeholder="Search your servers"
					aria-label="Search your servers"
					className="sf-input gp-search"
				/>
				<button
					type="button"
					onClick={() => void refresh()}
					disabled={refreshing}
					className="gp-refresh"
					aria-label="Refresh from Discord"
					title="Refresh from Discord">
					<span
						aria-hidden="true"
						className={refreshing ? 'gp-spin' : ''}>
						↻
					</span>
				</button>
			</div>

			{load.guilds.length === 0 ? (
				<Panel title="You do not own any Discord servers">
					<p className="sf-hint m-0">
						Only a server's owner can pick it here. Create one in
						Discord, then refresh.
					</p>
				</Panel>
			) : shown.length === 0 ? (
				<p className="sf-hint">No server matches “{query}”.</p>
			) : (
				<ul className="gp-grid">
					{shown.map((g) => (
						<li key={g.id}>
							<GuildCard guild={g} onPick={() => setPicked(g)} />
						</li>
					))}
				</ul>
			)}
			{paste}
		</section>
	);
}

function GuildCard({
	guild,
	onPick,
}: {
	guild: OwnedGuild;
	onPick: () => void;
}) {
	return (
		<article className={`gp-card ${guild.listed ? 'gp-card-listed' : ''}`}>
			<div className="gp-card-head">
				<GuildIcon guild={guild} />
				<div className="gp-card-text">
					<h3 className="gp-name" title={guild.name}>
						{guild.name}
					</h3>
					{guild.member_count != null && (
						<p className="gp-counts">
							<span>{plural(guild.member_count, 'member')}</span>
							{guild.presence_count != null && (
								<span className="gp-online">
									{guild.presence_count.toLocaleString('en')}{' '}
									online
								</span>
							)}
						</p>
					)}
				</div>
			</div>
			<div className="gp-badges">
				{guild.bot && (
					<span className="gp-badge gp-badge-bot">Bot added</span>
				)}
				{guild.listed && (
					<span className="gp-badge">
						{guild.mine ? 'Listed' : 'Listed by another account'}
					</span>
				)}
			</div>
			{guild.listed && guild.mine ? (
				<a href="/dashboard/" className="gp-action gp-action-quiet">
					Manage in dashboard
				</a>
			) : (
				<button type="button" onClick={onPick} className="gp-action">
					{guild.listed
						? 'Take over this listing'
						: 'List this server'}
				</button>
			)}
		</article>
	);
}

/**
 * A guild the visitor owns, listed under someone else's account. Verifying is
 * what moves it: the bot reads the owner from Discord, so a claim alone cannot
 * keep a guild from the person who runs it.
 */
function ClaimGuild({ guild }: { guild: OwnedGuild }) {
	const bot = useBotPopup(guild.id, guild.bot);
	const [addUrl, setAddUrl] = useState(guild.bot_invite_url);
	const [busy, setBusy] = useState(false);
	const [done, setDone] = useState(false);
	const [error, setError] = useState<string | null>(null);

	const claim = async () => {
		setBusy(true);
		setError(null);
		try {
			const res = await verifyServer(guild.id);
			if (res.success) {
				setDone(true);
				return;
			}
			setError(res.message ?? 'Verification failed.');
			if (res.bot_invite_url) {
				setAddUrl(res.bot_invite_url);
				bot.lost();
			}
		} catch (err: unknown) {
			setError(err instanceof Error ? err.message : 'Unexpected error');
		} finally {
			setBusy(false);
		}
	};

	if (done) {
		return (
			<Panel title={`${guild.name} is yours now`}>
				<p className="sf-hint m-0">
					The listing moved to this account and is verified.
				</p>
				<a href="/dashboard/" className="sf-submit gp-link-button">
					Open dashboard
				</a>
			</Panel>
		);
	}

	return (
		<Panel title={`${guild.name} is listed under another account`}>
			<p className="sf-hint m-0">
				You own this server, so you can take the listing over. The
				discord.sh bot reads who owns it from Discord; the listing keeps
				its votes.
			</p>
			{error && <p className="sf-error m-0">{error}</p>}
			{bot.state === 'arrived' ? (
				<button
					type="button"
					onClick={() => void claim()}
					disabled={busy}
					className="sf-submit">
					{busy ? 'Verifying...' : 'Verify and take over'}
				</button>
			) : bot.state === 'idle' ? (
				addUrl ? (
					<button
						type="button"
						onClick={() => bot.open(addUrl)}
						className="sf-submit">
						Add the bot to {guild.name}
					</button>
				) : (
					<p className="sf-hint m-0">
						The bot link is unavailable right now. Try again
						shortly.
					</p>
				)
			) : (
				<button
					type="button"
					onClick={() => void bot.check()}
					className="sf-submit">
					I've added it, check now
				</button>
			)}
		</Panel>
	);
}

export function GuildIcon({
	guild,
}: {
	guild: Pick<OwnedGuild, 'name' | 'icon_url'>;
}) {
	return guild.icon_url ? (
		<img
			className="gp-icon"
			src={`${guild.icon_url}?size=96`}
			alt=""
			loading="lazy"
		/>
	) : (
		<span className="gp-icon" aria-hidden="true">
			{initials(guild.name)}
		</span>
	);
}

function plural(n: number, word: string): string {
	return `${n.toLocaleString('en')} ${word}${n === 1 ? '' : 's'}`;
}

function initials(name: string): string {
	return (
		name
			.split(/\s+/)
			.filter(Boolean)
			.slice(0, 2)
			.map((w) => w[0]!.toUpperCase())
			.join('') || '?'
	);
}

function Panel({
	title,
	children,
}: {
	title: string;
	children: React.ReactNode;
}) {
	return (
		<section className="sf-step sf-signin gp-panel">
			<h2 className="sf-step-title">{title}</h2>
			{children}
		</section>
	);
}
