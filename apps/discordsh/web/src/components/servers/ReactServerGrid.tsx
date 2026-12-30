import { useEffect, useCallback, useRef, useState } from 'react';
import {
	QueryClientProvider,
	keepPreviousData,
	useInfiniteQuery,
	useQuery,
	useQueryClient,
} from '@tanstack/react-query';
import type { InfiniteData } from '@tanstack/react-query';
import { X } from 'lucide-react';
import { requestSignIn } from '@/lib/navAuth';
import { authBridge } from '@/lib/authBridge';
import { ReactServerCard, type VoteResult } from './ReactServerCard';
import {
	SIGN_IN_TO_VOTE,
	alreadyVoted,
	describeVoteRefusal,
	isSignInRefusal,
} from '@/lib/servers/voteMessage';
import { lockedFor, rememberVote } from '@/lib/servers/voteLock';
import {
	CATEGORIES,
	LANGUAGES,
	castVote,
	fetchListings,
	popularTags,
} from '@/lib/servers';
import type { ListingKind, ListingsPage, SortOption } from '@/lib/servers';
import { queryClient } from '@/lib/servers/queryClient';
import { categoryHref } from '@/lib/servers/categoryPages';
import { useHCaptcha } from '@/lib/servers/useHCaptcha';

const PAGE_SIZE = 24;
const SKELETON_CARDS = 6;
const NSFW_OK = 'dsh-nsfw-ok';
const TAG_RE = /^[a-z0-9-]{1,32}$/;

const SORTS: SortOption[] = [
	'votes',
	'top',
	'members',
	'online',
	'newest',
	'bumped',
];

function sortOptions(
	kind: ListingKind,
	live: boolean,
	searching: boolean,
): { value: SortOption; label: string }[] {
	// The old /servers route sorts three ways and counts all time.
	if (!live) {
		return [
			{ value: 'votes', label: 'Top Voted' },
			{ value: 'members', label: 'Most Members' },
			{ value: 'newest', label: 'Newest' },
		];
	}
	return [
		...(searching
			? [{ value: 'relevance' as const, label: 'Best Match' }]
			: []),
		{ value: 'votes', label: 'Top This Month' },
		{ value: 'top', label: 'Top All Time' },
		{
			value: 'members',
			label: kind === 'bot' ? 'Most Servers' : 'Most Members',
		},
		...(kind === 'bot'
			? []
			: [{ value: 'online' as const, label: 'Most Online' }]),
		{ value: 'newest', label: 'Newest' },
		{ value: 'bumped', label: 'Recently Bumped' },
	];
}

function nsfwAllowed(): boolean {
	try {
		return localStorage.getItem(NSFW_OK) === '1';
	} catch {
		return false;
	}
}

function param(name: string): string | null {
	return new URLSearchParams(window.location.search).get(name);
}

function categoryFromUrl(): string | null {
	const id = param('category');
	if (id === 'nsfw' && !nsfwAllowed()) return null;
	return CATEGORIES.some((c) => c.id === id) ? id : null;
}

function tagFromUrl(): string | null {
	const tag = param('tag')?.toLowerCase() ?? null;
	return tag && TAG_RE.test(tag) ? tag : null;
}

function languageFromUrl(): string | null {
	const lang = param('lang');
	return LANGUAGES.some((l) => l.code === lang) ? lang : null;
}

function sortFromUrl(): SortOption | null {
	const sort = param('sort') as SortOption | null;
	return sort && SORTS.includes(sort) ? sort : null;
}

/** State mirrored into the query string: a filtered directory is a link. */
function useParam<T extends string>(name: string, read: () => T | null) {
	const [value, setState] = useState<T | null>(read);
	const set = useCallback(
		(next: T | null) => {
			setState(next);
			const url = new URL(window.location.href);
			if (next) url.searchParams.set(name, next);
			else url.searchParams.delete(name);
			history.replaceState(history.state, '', url);
		},
		[name],
	);
	return [value, set] as const;
}

interface GridProps {
	kind?: ListingKind;
	/** Off where the page has its own strip of tags. */
	tags?: boolean;
	/** A category's own page: picking another goes to its page. */
	category?: string;
}

function GridInner({
	kind = 'server',
	tags: showTags = true,
	category: fixed,
}: GridProps) {
	const [category, setCategory] = useParam(
		'category',
		fixed ? () => fixed : categoryFromUrl,
	);
	const [tag, setTag] = useParam('tag', tagFromUrl);
	const [language, setLanguage] = useParam('lang', languageFromUrl);
	const [sortParam, setSortParam] = useParam('sort', sortFromUrl);
	const [q, setQ] = useParam('q', () => param('q')?.trim() || null);
	const [qInput, setQInput] = useState(() => q ?? '');
	const [searchSort, setSearchSort] = useState<SortOption>('relevance');
	const [nsfwGate, setNsfwGate] = useState(
		() => param('category') === 'nsfw' && !nsfwAllowed(),
	);
	// Unknown until the first page says which route answered it.
	const [live, setLive] = useState<boolean | null>(null);
	const qc = useQueryClient();
	// The server's own list already holds the place of the cards until the
	// first page lands; skeletons under it would be removed with it.
	const [serverCopy] = useState(
		() => !!document.querySelector('[data-category-ssr]:not(:empty)'),
	);

	useEffect(() => {
		const next = qInput.trim() || null;
		if (next === q) return;
		const t = setTimeout(() => {
			if (next && !q) setSearchSort('relevance');
			setQ(next);
		}, 300);
		return () => clearTimeout(t);
	}, [qInput, q, setQ]);

	const sort: SortOption = q && live ? searchSort : (sortParam ?? 'votes');
	const key = ['listings', kind, category, sort, q, tag, language] as const;
	const keyRef = useRef(key);
	keyRef.current = key;

	const query = useInfiniteQuery({
		queryKey: key,
		queryFn: ({ pageParam }) =>
			fetchListings({
				kind,
				category: category ?? undefined,
				sort,
				q: q ?? undefined,
				tag: tag ?? undefined,
				language: language ?? undefined,
				nsfw: category === 'nsfw',
				page: pageParam,
				limit: PAGE_SIZE,
			}),
		initialPageParam: 1,
		placeholderData: keepPreviousData,
		getNextPageParam: (last: ListingsPage, pages: ListingsPage[]) => {
			const loaded = pages.reduce((n, p) => n + p.servers.length, 0);
			return loaded < last.total ? pages.length + 1 : undefined;
		},
	});

	const first = query.data?.pages[0];
	useEffect(() => {
		if (first && !query.isPlaceholderData) setLive(!first.legacy);
	}, [first, query.isPlaceholderData]);

	useEffect(() => {
		if (first || query.isError)
			document.querySelector('[data-category-ssr]')?.remove();
	}, [first, query.isError]);

	const tagsQuery = useQuery({
		queryKey: ['tags', kind],
		queryFn: () => popularTags(kind, 20),
		enabled: showTags && live === true,
	});

	const servers = query.data?.pages.flatMap((p) => p.servers) ?? [];
	const total = first?.total ?? 0;
	const loading = query.isLoading || query.isFetchingNextPage;
	const noun = kind === 'bot' ? 'bot' : 'server';

	const {
		containerRef: captchaRef,
		execute: executeCaptcha,
		reset: resetCaptcha,
	} = useHCaptcha();

	const applyVote = useCallback(
		(serverId: string) => {
			qc.setQueryData<InfiniteData<ListingsPage>>(
				keyRef.current,
				(data) =>
					data && {
						...data,
						pages: data.pages.map((p) => ({
							...p,
							servers: p.servers.map((s) =>
								s.server_id === serverId
									? {
											...s,
											vote_count: s.vote_count + 1,
											month_votes:
												s.month_votes == null
													? s.month_votes
													: s.month_votes + 1,
										}
									: s,
							),
						})),
					},
			);
		},
		[qc],
	);

	const handleVote = useCallback(
		async (serverId: string): Promise<VoteResult> => {
			// Before the captcha, so nobody solves one only to be told to sign in.
			const session = await authBridge.getSession().catch(() => null);
			if (!session?.access_token) {
				requestSignIn();
				return SIGN_IN_TO_VOTE;
			}
			const user = session.user.id;
			const left = lockedFor(user, serverId);
			if (left > 0) return alreadyVoted(left);
			try {
				const captchaToken = await executeCaptcha();
				const result = await castVote(serverId, captchaToken);
				if (result.success) {
					rememberVote(user, serverId);
					applyVote(serverId);
					return true;
				}
				if (isSignInRefusal(result.message)) {
					requestSignIn();
					return SIGN_IN_TO_VOTE;
				}
				rememberVote(user, serverId, result.message);
				return describeVoteRefusal(result.message);
			} catch {
				return 'The captcha could not be completed. Try again.';
			} finally {
				resetCaptcha();
			}
		},
		[executeCaptcha, resetCaptcha, applyVote],
	);

	const pickCategory = useCallback(
		(id: string | null) => {
			if (fixed) {
				window.location.href = id ? categoryHref(id) : '/#directory';
				return;
			}
			if (id === 'nsfw' && !nsfwAllowed()) {
				setNsfwGate(true);
				return;
			}
			setNsfwGate(false);
			setCategory(id);
		},
		[fixed, setCategory],
	);

	const confirmAdult = useCallback(() => {
		try {
			localStorage.setItem(NSFW_OK, '1');
		} catch {
			// Storage refused: it asks again on the next visit.
		}
		setNsfwGate(false);
		setCategory('nsfw');
	}, [setCategory]);

	const sentinelRef = useRef<HTMLDivElement>(null);

	useEffect(() => {
		const el = sentinelRef.current;
		if (!el) return;

		const observer = new IntersectionObserver(
			(entries) => {
				if (
					entries[0]?.isIntersecting &&
					query.hasNextPage &&
					!query.isFetchingNextPage
				) {
					query.fetchNextPage();
				}
			},
			{ rootMargin: '200px' },
		);

		observer.observe(el);
		return () => observer.disconnect();
	}, [query.hasNextPage, query.isFetchingNextPage, query.fetchNextPage]);

	const popular = tagsQuery.data ?? [];
	const filtered = !!(category || tag || language);

	return (
		<div>
			<div ref={captchaRef} className="hidden" />

			{live && (
				<div className="dsg-search">
					<input
						type="search"
						className="dsg-search-input"
						placeholder={`Search ${noun}s`}
						aria-label={`Search ${noun}s`}
						value={qInput}
						maxLength={100}
						onChange={(e) => setQInput(e.target.value)}
					/>
					<select
						value={language ?? ''}
						onChange={(e) => setLanguage(e.target.value || null)}
						aria-label="Language"
						className="sg-select">
						<option value="">Any language</option>
						{LANGUAGES.map((l) => (
							<option key={l.code} value={l.code}>
								{l.label}
							</option>
						))}
					</select>
				</div>
			)}

			<div className="flex flex-wrap items-center gap-2 mb-4">
				<button
					onClick={() => pickCategory(null)}
					className={`sg-pill ${!category ? 'sg-pill-active' : 'sg-pill-inactive'}`}>
					All
				</button>
				{CATEGORIES.map((cat) => (
					<button
						key={cat.id}
						onClick={() =>
							pickCategory(category === cat.id ? null : cat.id)
						}
						className={`sg-pill ${category === cat.id ? 'sg-pill-active' : 'sg-pill-inactive'}`}>
						{cat.label}
					</button>
				))}
			</div>

			{nsfwGate && (
				<div
					className="dsg-gate"
					role="alertdialog"
					aria-label="Age check">
					<p>
						NSFW listings are for adults only. Are you 18 or older?
					</p>
					<div className="dsg-gate-actions">
						<button
							type="button"
							className="sg-load-more"
							onClick={confirmAdult}>
							I am 18 or older
						</button>
						<button
							type="button"
							className="sg-load-more"
							onClick={() => setNsfwGate(false)}>
							Cancel
						</button>
					</div>
				</div>
			)}

			{live && showTags && popular.length > 0 && (
				<div className="dsg-tags" aria-label="Popular tags">
					{popular.map((t) => (
						<button
							key={t.tag}
							type="button"
							aria-pressed={tag === t.tag}
							className={`dsg-tag ${tag === t.tag ? 'dsg-tag-on' : ''}`}
							onClick={() =>
								setTag(tag === t.tag ? null : t.tag)
							}>
							#{t.tag}
						</button>
					))}
				</div>
			)}

			{live && tag && (
				<div className="dsg-chips">
					<button
						type="button"
						className="dsg-chip"
						aria-label={`Clear tag ${tag}`}
						onClick={() => setTag(null)}>
						#{tag} <X size={12} />
					</button>
				</div>
			)}

			<div className="flex items-center justify-between mb-4">
				<span className="sg-muted text-sm">
					{total} {noun}
					{total !== 1 ? 's' : ''}
				</span>
				<select
					value={sort}
					aria-label="Sort"
					onChange={(e) => {
						const next = e.target.value as SortOption;
						if (q && live) setSearchSort(next);
						else setSortParam(next === 'votes' ? null : next);
					}}
					className="sg-select">
					{sortOptions(kind, live === true, !!q).map((opt) => (
						<option key={opt.value} value={opt.value}>
							{opt.label}
						</option>
					))}
				</select>
			</div>

			<div className="grid gap-4 sg-grid-cols">
				{query.isLoading &&
					!serverCopy &&
					Array.from({ length: SKELETON_CARDS }, (_, i) => (
						<div
							key={i}
							className="dsg-skel-card"
							aria-hidden="true"
						/>
					))}
				{servers.map((server) => (
					<ReactServerCard
						key={server.server_id}
						server={server}
						onVote={handleVote}
						linked={live === true}
					/>
				))}
			</div>

			{query.isError && (
				<div className="text-center py-12 px-4 sg-muted">
					<p className="text-lg m-0">
						The directory cannot be reached right now.
					</p>
					<button
						type="button"
						onClick={() => query.refetch()}
						className="sg-load-more mt-4">
						Try again
					</button>
				</div>
			)}

			{!loading && !query.isError && servers.length === 0 && (
				<div className="text-center py-12 px-4 sg-muted">
					<img
						src="/images/mascot-face.webp"
						alt=""
						width={124}
						height={124}
						loading="lazy"
						className="sg-empty-mascot"
					/>
					<p className="text-lg m-0">
						{q
							? `No ${noun}s match that search.`
							: filtered
								? 'Nothing listed in this category yet.'
								: `No ${noun}s listed yet.`}
					</p>
					<p className="text-sm mt-2">
						<a
							href={
								kind === 'bot'
									? '/bots/submit/'
									: '/servers/submit/'
							}
							className="sg-link">
							List yours
						</a>
						.
					</p>
				</div>
			)}

			<div ref={sentinelRef} className="h-1" />

			{loading && servers.length > 0 && (
				<div className="flex justify-center p-6 sg-muted text-sm">
					Loading…
				</div>
			)}
		</div>
	);
}

export function ReactServerGrid(props: GridProps) {
	return (
		<QueryClientProvider client={queryClient}>
			<GridInner {...props} />
		</QueryClientProvider>
	);
}
