import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { getListing, recordEvent } from '@/lib/servers';
import type { ListingDetail, ListingLoad } from '@/lib/servers';
import { authBridge } from '@/lib/authBridge';
import { lockedSince } from '@/lib/servers/voteLock';
import {
	AboutHint,
	ReportLink,
	Status,
	Tools,
	VerifiedPill,
	VoteButton,
	useListingActions,
} from './ListingActions';
import { Gone, ListingView } from './ListingView';
import {
	ago,
	keyFromPath,
	loaded,
	number,
	readSeed,
	setListingState,
	ssrRoot,
	useIsoLayoutEffect,
	useListingState,
	useSlot,
} from './listingModel';

// discordsh-web writes the listing into [data-listing-ssr], and that markup is
// the page. This island only fills the slots in it that do something. When the
// server could not write it -- no ballot, a slow one, or a listing only its
// owner may see -- the island writes the same markup there itself.

let viewed = false;

function withLock(load: ListingLoad, user: string | null): ListingLoad {
	if (load.state !== 'ok' || !user) return load;
	const l = load.listing;
	return {
		state: 'ok',
		listing: {
			...l,
			my_vote_at: l.my_vote_at ?? lockedSince(user, l.listing_id),
		},
	};
}

function ask(): Promise<ListingLoad> {
	const key = keyFromPath();
	return key
		? getListing(key)
		: Promise.resolve<ListingLoad>({ state: 'missing' });
}

async function start() {
	const seed = readSeed(ssrRoot());
	if (!seed) setListingState({ source: 'client' });
	const [session, fetched] = await Promise.all([
		authBridge.getSession().catch(() => null),
		seed ? null : ask(),
	]);
	const user = session?.access_token ? session.user.id : null;
	let load: ListingLoad = fetched ?? seed?.load ?? { state: 'missing' };
	let source: 'server' | 'client' = seed ? 'server' : 'client';
	// The server asked as nobody. What a viewer voted for, saved or owns --
	// hidden listings included -- is only theirs to see.
	if (seed && user) {
		const mine = await ask();
		if (mine.state === 'ok') {
			if (load.state !== 'ok') source = 'client';
			load = mine;
		}
	}
	setListingState({
		user,
		load: withLock(load, user),
		source,
		reviews: seed?.reviews ?? null,
	});
}

async function retry() {
	setListingState({ source: 'client', load: 'loading' });
	const load = await ask();
	setListingState((s) => ({ load: withLock(load, s.user) }));
}

/** The figures a vote or a bump moves, in markup the server wrote. */
function syncServerCopy(l: ListingDetail) {
	const page = ssrRoot();
	if (!page) return;
	const text = (stat: string, value: string) => {
		const dd = page.querySelector(`[data-stat="${stat}"] > dd`);
		if (dd && dd.textContent !== value) dd.textContent = value;
	};
	text('month', number.format(l.month_votes));
	text('votes', number.format(l.vote_count));
	const bumped = page.querySelector<HTMLElement>('[data-stat="bumped"]');
	if (bumped) {
		bumped.hidden = !l.bumped_at;
		if (l.bumped_at) text('bumped', ago(l.bumped_at, Date.now()));
	}
	const pills = page.querySelector<HTMLElement>('.dsl-pills');
	if (pills && l.verified) pills.hidden = false;
}

function Live({
	l,
	user,
	root,
	server,
}: {
	l: ListingDetail;
	user: string | null;
	/** Where to write the listing, when the server did not. */
	root: HTMLElement | null;
	server: boolean;
}) {
	const a = useListingActions(l, user);
	const verified = useSlot('verified', true);
	const vote = useSlot('vote', true);
	const tools = useSlot('tools', true);
	const status = useSlot('status', true);
	const hint = useSlot('about-hint', true);
	const report = useSlot('report', true);

	useEffect(() => {
		setListingState({ voteOther: a.voteOther });
	}, [a.voteOther]);

	useEffect(() => {
		if (server) syncServerCopy(l);
	}, [server, l]);

	useEffect(() => {
		document.title = `${l.name} | Discord.sh`;
		const canonical = `/s/${l.slug || l.listing_id}`;
		if (window.location.pathname.replace(/\/$/, '') !== canonical) {
			history.replaceState(
				history.state,
				'',
				canonical + window.location.search,
			);
		}
		if (!viewed) {
			viewed = true;
			recordEvent(l.listing_id, 'view');
		}
	}, [l.name, l.slug, l.listing_id]);

	useEffect(() => {
		const join = ssrRoot()?.querySelector('[data-join]');
		if (!join) return;
		const onClick = () => recordEvent(l.listing_id, 'join');
		join.addEventListener('click', onClick);
		return () => join.removeEventListener('click', onClick);
	}, [l.listing_id, root]);

	const at = (el: HTMLElement | null, node: ReactNode) =>
		el && createPortal(node, el);
	return (
		<>
			{root && createPortal(<ListingView l={l} now={Date.now()} />, root)}
			{at(verified, <VerifiedPill l={l} />)}
			{at(vote, <VoteButton l={l} a={a} />)}
			{at(tools, <Tools l={l} a={a} />)}
			{at(status, <Status l={l} a={a} />)}
			{at(hint, <AboutHint l={l} />)}
			{at(report, <ReportLink l={l} a={a} />)}
		</>
	);
}

export function ReactListingPage() {
	const s = useListingState();
	const [root, setRoot] = useState<HTMLElement | null>(null);
	const shape = useRef('');

	useEffect(() => {
		void start();
	}, []);

	useIsoLayoutEffect(() => {
		if (s.source !== 'client' || root) return;
		const el = ssrRoot();
		if (!el) return;
		el.replaceChildren();
		setRoot(el);
	}, [s.source, root]);

	// The reviews and related islands look for their slots again when the
	// page's set of slots changes.
	useIsoLayoutEffect(() => {
		const names = Array.from(
			ssrRoot()?.querySelectorAll<HTMLElement>('[data-slot]') ?? [],
			(el) => el.dataset['slot'],
		).join();
		if (names === shape.current) return;
		shape.current = names;
		setListingState((x) => ({ slots: x.slots + 1 }));
	});

	// A "cannot be shown" the server wrote still answers its button.
	useEffect(() => {
		if (s.source !== 'server' || s.load === 'loading') return;
		if (s.load.state !== 'unavailable') return;
		const button = ssrRoot()?.querySelector('[data-retry]');
		const onClick = () => void retry();
		button?.addEventListener('click', onClick);
		return () => button?.removeEventListener('click', onClick);
	}, [s.source, s.load]);

	const l = loaded(s);
	if (l && s.source) {
		return (
			<Live
				l={l}
				user={s.user}
				root={s.source === 'client' ? root : null}
				server={s.source === 'server'}
			/>
		);
	}
	if (!root || s.source !== 'client') return null;
	if (s.load === 'loading') {
		return createPortal(
			<p className="dsl-quiet dsl-loading">Loading…</p>,
			root,
		);
	}
	return createPortal(
		s.load.state === 'missing' ? (
			<Gone
				title="Nothing listed here"
				body="This listing does not exist, or it is not live."
			/>
		) : (
			<Gone
				title="This listing cannot be shown right now"
				body="The directory did not answer. It may be back in a moment."
				retry={() => void retry()}
			/>
		),
		root,
	);
}
