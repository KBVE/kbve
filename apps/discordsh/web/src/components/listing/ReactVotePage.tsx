import { useCallback, useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { ArrowBigUp } from 'lucide-react';
import { castVote, getListing, safeImageUrl } from '@/lib/servers';
import type { ListingDetail, ListingLoad } from '@/lib/servers';
import { authBridge } from '@/lib/authBridge';
import { requestSignIn } from '@/lib/navAuth';
import { useHCaptcha } from '@/lib/servers/useHCaptcha';
import {
	SIGN_IN_TO_VOTE,
	describeVoteRefusal,
	isSignInRefusal,
	voteWait,
} from '@/lib/servers/voteMessage';
import { lockedSince, rememberVote } from '@/lib/servers/voteLock';
import { toast } from '@/lib/toast';
import { bannerHue } from '../servers/ReactServerCard';
import { copyText } from './Stars';
import { useIsoLayoutEffect } from './listingModel';

// discordsh-web writes the card into [data-vote-ssr] (page.rs `vote`), and
// that markup is the page. This island fills its two slots, the vote button
// and the copy button, and writes the card itself only when the server could
// not.

const SITE = 'https://discord.sh';
const KEY_RE = /^[a-z0-9-]{1,32}$/;

const number = new Intl.NumberFormat('en');

type Seed = { load: ListingLoad };
type Source = 'server' | 'client';

function keyFromPath(): string | null {
	const m = window.location.pathname.match(/^\/v\/([^/]+)\/?$/);
	if (!m?.[1]) return null;
	let key: string;
	try {
		key = decodeURIComponent(m[1]).toLowerCase();
	} catch {
		return null;
	}
	return KEY_RE.test(key) ? key : null;
}

function ssrRoot(): HTMLElement | null {
	return document.querySelector<HTMLElement>('[data-vote-ssr]');
}

function readSeed(root: HTMLElement | null): Seed | null {
	const text = root?.querySelector('script[data-vote-json]')?.textContent;
	if (!text) return null;
	try {
		const load = (JSON.parse(text) as Partial<Seed> | null)?.load;
		if (
			load?.state === 'ok' &&
			typeof load.listing?.listing_id === 'string'
		)
			return { load };
		if (load?.state === 'missing') return { load };
		return null;
	} catch {
		return null;
	}
}

/** The slot's stand-in is cleared in the commit that fills it. */
function useSlot(name: string, enabled: boolean): HTMLElement | null {
	const [el, setEl] = useState<HTMLElement | null>(null);
	useIsoLayoutEffect(() => {
		const found = enabled
			? (ssrRoot()?.querySelector<HTMLElement>(`[data-slot="${name}"]`) ??
				null)
			: null;
		if (found === el) return;
		if (found && found.dataset['claimed'] === undefined) {
			found.replaceChildren();
			found.dataset['claimed'] = '';
		}
		setEl(found);
	});
	return el;
}

function withLock(l: ListingDetail, user: string | null): ListingDetail {
	return user
		? { ...l, my_vote_at: l.my_vote_at ?? lockedSince(user, l.listing_id) }
		: l;
}

function useVote(initial: ListingDetail, user: string | null) {
	const [l, setL] = useState(initial);
	const [busy, setBusy] = useState(false);
	const [refused, setRefused] = useState<string | null>(null);
	const [, setNow] = useState(() => Date.now());
	const { containerRef, execute, reset } = useHCaptcha();
	const wait = voteWait(l.my_vote_at);

	useEffect(() => setL(initial), [initial]);

	useEffect(() => {
		if (!wait) return;
		const t = setInterval(() => setNow(Date.now()), 30_000);
		return () => clearInterval(t);
	}, [wait]);

	const vote = useCallback(async () => {
		if (!user) {
			toast(SIGN_IN_TO_VOTE, 'info');
			return requestSignIn();
		}
		if (busy || wait) return;
		setBusy(true);
		try {
			const res = await castVote(l.listing_id, await execute());
			rememberVote(
				user,
				l.listing_id,
				res.success ? undefined : res.message,
			);
			if (res.success) {
				setL((x) => ({
					...x,
					vote_count: x.vote_count + 1,
					month_votes: x.month_votes + 1,
					my_vote_at: new Date().toISOString(),
				}));
				toast(`Vote counted for ${l.name}. Thank you!`, 'success');
				return;
			}
			if (isSignInRefusal(res.message)) return requestSignIn();
			const since = lockedSince(user, l.listing_id);
			if (since) setL((x) => ({ ...x, my_vote_at: since }));
			else setRefused(describeVoteRefusal(res.message));
		} catch {
			toast('The captcha could not be completed. Try again.', 'error');
		} finally {
			reset();
			setBusy(false);
		}
	}, [user, busy, wait, execute, reset, l.listing_id, l.name]);

	return { l, busy, wait, refused, vote, containerRef };
}

type Vote = ReturnType<typeof useVote>;

function VoteControls({ v }: { v: Vote }) {
	return (
		<>
			<div ref={v.containerRef} className="hidden" />
			<button
				type="button"
				className="dsl-btn dsl-btn-lg dsl-vote dsv-vote"
				onClick={() => void v.vote()}
				disabled={v.busy || !!v.wait || !!v.refused}
				data-voted={v.wait ? true : undefined}>
				<ArrowBigUp size={22} fill={v.wait ? 'currentColor' : 'none'} />
				{v.wait ? 'Voted' : 'Vote'}
			</button>
			<p className="dsl-cooldown" aria-live="polite">
				{v.wait
					? `You can vote again in ${v.wait}.`
					: (v.refused ?? 'One vote every 12 hours.')}
			</p>
		</>
	);
}

function ShareButton({ l }: { l: ListingDetail }) {
	const [copied, setCopied] = useState(false);
	return (
		<button
			type="button"
			className="dsl-btn"
			onClick={async () => {
				if (await copyText(`${SITE}/v/${l.slug || l.listing_id}`))
					setCopied(true);
			}}>
			{copied ? 'Copied' : 'Copy vote link'}
		</button>
	);
}

/** The card, as page.rs writes it. A change here is a change there. */
function VoteCard({ v }: { v: Vote }) {
	const l = v.l;
	const icon = safeImageUrl(l.icon_url);
	return (
		<article className="dsv-card dsl-panel" data-vote-page={l.listing_id}>
			<span
				className="dsv-icon"
				style={{ background: `hsl(${bannerHue(l.name)} 55% 35%)` }}>
				{icon ? <img src={icon} alt="" /> : l.name.charAt(0)}
			</span>
			<p className="dsv-kicker">Vote for this {l.kind}</p>
			<h1 className="dsv-name">{l.name}</h1>
			{l.summary && <p className="dsv-summary">{l.summary}</p>}
			<dl className="dsv-stats">
				<div data-stat="month">
					<dt>This month</dt>
					<dd>{number.format(l.month_votes)}</dd>
				</div>
				<div data-stat="total">
					<dt>All time</dt>
					<dd>{number.format(l.vote_count)}</dd>
				</div>
			</dl>
			{l.status === 1 ? (
				<div data-slot="vote">
					<VoteControls v={v} />
				</div>
			) : (
				<p className="dsl-quiet">This listing is not taking votes.</p>
			)}
			<div className="dsv-links">
				<a className="dsl-btn" href={`/s/${l.slug || l.listing_id}/`}>
					View listing
				</a>
				<div data-slot="share">
					<ShareButton l={l} />
				</div>
			</div>
		</article>
	);
}

/** The counts a vote moves, in markup the server wrote. */
function syncServerCopy(l: ListingDetail) {
	const text = (stat: string, value: string) => {
		const dd = ssrRoot()?.querySelector(`[data-stat="${stat}"] > dd`);
		if (dd && dd.textContent !== value) dd.textContent = value;
	};
	text('month', number.format(l.month_votes));
	text('total', number.format(l.vote_count));
}

function Live({
	initial,
	user,
	source,
}: {
	initial: ListingDetail;
	user: string | null;
	source: Source;
}) {
	const v = useVote(initial, user);
	const server = source === 'server';
	const vote = useSlot('vote', server);
	const share = useSlot('share', server);
	const [root, setRoot] = useState<HTMLElement | null>(null);

	useIsoLayoutEffect(() => {
		if (server || root) return;
		const el = ssrRoot();
		if (!el) return;
		el.replaceChildren();
		setRoot(el);
	}, [server, root]);

	useEffect(() => {
		if (server) syncServerCopy(v.l);
	}, [server, v.l]);

	useEffect(() => {
		document.title = `Vote for ${v.l.name} | Discord.sh`;
		const canonical = `/v/${v.l.slug || v.l.listing_id}`;
		if (window.location.pathname.replace(/\/$/, '') !== canonical) {
			history.replaceState(
				history.state,
				'',
				canonical + window.location.search,
			);
		}
	}, [v.l.name, v.l.slug, v.l.listing_id]);

	if (!server) return root && createPortal(<VoteCard v={v} />, root);
	return (
		<>
			{vote && createPortal(<VoteControls v={v} />, vote)}
			{share && createPortal(<ShareButton l={v.l} />, share)}
		</>
	);
}

function Gone({ load, retry }: { load: ListingLoad; retry: () => void }) {
	const root = ssrRoot();
	if (!root) return null;
	const missing = load.state === 'missing';
	return createPortal(
		<div className="dsl-panel dsl-gone">
			<h1>
				{missing
					? 'Nothing to vote for here'
					: 'Voting is not available right now'}
			</h1>
			<p>
				{missing
					? 'This listing does not exist, or it is not live.'
					: 'The directory did not answer. It may be back in a moment.'}
			</p>
			<div className="dsl-row">
				<a className="dsl-btn dsl-btn-primary" href="/#directory">
					Back to the directory
				</a>
				{!missing && (
					<button type="button" className="dsl-btn" onClick={retry}>
						Try again
					</button>
				)}
			</div>
		</div>,
		root,
	);
}

function ask(): Promise<ListingLoad> {
	const key = keyFromPath();
	return key
		? getListing(key)
		: Promise.resolve<ListingLoad>({ state: 'missing' });
}

type State =
	| { phase: 'loading' }
	| {
			phase: 'ready';
			load: ListingLoad;
			user: string | null;
			source: Source;
	  };

export function ReactVotePage() {
	const [s, setS] = useState<State>({ phase: 'loading' });

	const start = useCallback(async () => {
		const seed = readSeed(ssrRoot());
		const [session, fetched] = await Promise.all([
			authBridge.getSession().catch(() => null),
			seed ? null : ask(),
		]);
		const user = session?.access_token ? session.user.id : null;
		let load: ListingLoad = fetched ?? seed?.load ?? { state: 'missing' };
		// The server asked as nobody; when this viewer last voted is theirs.
		if (seed?.load.state === 'ok' && user) {
			const mine = await ask();
			if (mine.state === 'ok') load = mine;
		}
		if (load.state === 'ok')
			load = { state: 'ok', listing: withLock(load.listing, user) };
		setS({
			phase: 'ready',
			load,
			user,
			source: seed ? 'server' : 'client',
		});
	}, []);

	useEffect(() => {
		void start();
	}, [start]);

	if (s.phase === 'loading') return null;
	if (s.load.state === 'ok') {
		return (
			<Live initial={s.load.listing} user={s.user} source={s.source} />
		);
	}
	// What the server wrote for a missing listing already says so.
	if (s.source === 'server') return null;
	return (
		<Gone
			load={s.load}
			retry={() => {
				setS({ phase: 'loading' });
				void start();
			}}
		/>
	);
}
