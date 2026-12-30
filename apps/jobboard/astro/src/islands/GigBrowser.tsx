import { useInfiniteQuery, useQuery } from '@tanstack/react-query';
import { fetchGigs, fetchTaxonomy } from '@web/api/client';
import type {
	GigList,
	GigQuery,
	LocationPref,
	TaxonomyItem,
} from '@web/api/types';
import { GigCard } from './GigCard';
import { EmptyState, ErrorNote, More } from '@web/components/ui';
import { LOCATION_LABELS } from '@web/lib/format';
import { NoGigs } from './empty';
import { useHydrated, withQuery } from './query';
import { num, str, useUrlSearch } from './urlSearch';

const GAME_DEV_ID = 1;

const parse = (p: URLSearchParams): GigQuery => ({
	q: str(p.get('q')),
	discipline: str(p.get('discipline')),
	tool: str(p.get('tool')),
	skill: str(p.get('skill')),
	location_pref: num(p.get('location_pref')) as LocationPref | undefined,
	budget_min: num(p.get('budget_min')),
});

export const GigBrowser = withQuery(function GigBrowser() {
	const [search, setSearch, ready] = useUrlSearch(parse);
	const unfiltered = !Object.values(search).some((v) => v !== undefined);

	const { data: taxCache, isLoadingError: taxFailed } = useQuery({
		queryKey: ['taxonomy', GAME_DEV_ID],
		queryFn: () => fetchTaxonomy(GAME_DEV_ID),
	});
	const query = useInfiniteQuery({
		queryKey: ['gigs', 'browse', search],
		queryFn: ({ pageParam }) => fetchGigs({ ...search, cursor: pageParam }),
		initialPageParam: undefined as string | undefined,
		getNextPageParam: (last: GigList) => last.next_cursor ?? undefined,
		enabled: ready,
	});

	const taxData = useHydrated(taxCache);
	const gigs = useHydrated(query.data)?.pages.flatMap((p) => p.gigs);
	const tax = taxData?.taxonomy ?? [];
	const taxLoading = !taxData && !taxFailed;
	const disciplines = tax.filter((t) => t.kind === 1);
	const tools = tax.filter((t) => t.kind === 2);
	const skills = tax.filter((t) => t.kind === 3);

	const patch = (next: Partial<GigQuery>) => setSearch({ ...search, ...next });

	const activeCount = Object.values(search).filter(
		(v) => v !== undefined && v !== '',
	).length;

	return (
		<div className="mx-auto grid min-h-svh max-w-6xl content-start gap-8 lg:grid-cols-[16rem_1fr]">
			<aside className="min-w-0 space-y-6">
				<div>
					<input
						type="search"
						value={search.q ?? ''}
						onChange={(e) => patch({ q: e.target.value || undefined })}
						placeholder="Search gigs…"
						className="w-full rounded-lg border border-zinc-700 bg-zinc-900/60 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 focus:border-quest-500 focus:outline-none"
					/>
				</div>

				<div>
					<h4 className="mb-2 text-xs font-semibold uppercase tracking-wide text-zinc-500">
						Location
					</h4>
					<div className="flex flex-wrap gap-1.5">
						{([0, 1, 2] as LocationPref[]).map((lp) => (
							<button
								key={lp}
								type="button"
								onClick={() =>
									patch({
										location_pref: search.location_pref === lp ? undefined : lp,
									})
								}
								className={`rounded-full border px-3 py-1 text-xs ${
									search.location_pref === lp
										? 'border-quest-500 bg-quest-500/15 text-quest-200'
										: 'border-zinc-700 text-zinc-400 hover:border-zinc-500'
								}`}>
								{LOCATION_LABELS[lp]}
							</button>
						))}
					</div>
				</div>

				{activeCount > 0 && (
					<button
						type="button"
						onClick={() => setSearch({})}
						className="text-xs text-zinc-400 underline hover:text-zinc-200">
						Clear all filters
					</button>
				)}

				<FacetGroup
					label="Discipline"
					loading={taxLoading}
					items={disciplines}
					selected={search.discipline}
					onToggle={(name) =>
						patch({ discipline: search.discipline === name ? undefined : name })
					}
				/>
				<FacetGroup
					label="Engine / Tool"
					loading={taxLoading}
					items={tools}
					selected={search.tool}
					onToggle={(name) =>
						patch({ tool: search.tool === name ? undefined : name })
					}
				/>
				<FacetGroup
					label="Skill"
					loading={taxLoading}
					items={skills}
					selected={search.skill}
					onToggle={(name) =>
						patch({ skill: search.skill === name ? undefined : name })
					}
				/>
			</aside>

			<section>
				<header className="mb-5 flex items-end justify-between">
					<div>
						<h1 className="font-display text-2xl font-bold">Open gigs</h1>
						<p className="text-sm text-zinc-400">
							Curated game-dev work · both sides vetted
						</p>
					</div>
					{gigs?.length ? (
						<span className="text-sm text-zinc-500">
							{gigs.length}
							{query.hasNextPage ? '+' : ''} result
							{gigs.length === 1 ? '' : 's'}
						</span>
					) : null}
				</header>

				{!gigs && (!ready || query.isLoading) ? (
					<div className="grid gap-4" aria-busy="true">
						{Array.from({ length: 5 }, (_, i) => (
							<div key={i} aria-hidden className="panel h-44 animate-pulse" />
						))}
					</div>
				) : !gigs ? (
					<ErrorNote error={query.error} />
				) : gigs.length > 0 ? (
					<div className="grid gap-4">
						{gigs.map((gig) => (
							<GigCard key={gig.id} gig={gig} />
						))}
						<More query={query} />
					</div>
				) : unfiltered ? (
					<NoGigs />
				) : (
					<EmptyState
						title="No gigs match those filters"
						hint="Try clearing a filter or widening your search."
					/>
				)}
			</section>
		</div>
	);
});

function FacetGroup({
	label,
	loading,
	items,
	selected,
	onToggle,
}: {
	label: string;
	loading: boolean;
	items: TaxonomyItem[];
	selected: string | undefined;
	onToggle: (name: string) => void;
}) {
	if (!items.length && !loading) return null;
	// Beside the list a group fills in below the rest; above it, on a phone, its row is held.
	return (
		<div className={loading ? 'max-lg:visible invisible' : ''} aria-busy={loading}>
			<h4 className="mb-2 text-xs font-semibold uppercase tracking-wide text-zinc-500">
				{label}
			</h4>
			<div className="flex h-7 gap-1.5 overflow-x-auto [scrollbar-width:none] lg:h-auto lg:flex-wrap">
				{items.map((t) => {
					const active = selected === t.name;
					return (
						<button
							key={t.id}
							type="button"
							onClick={() => onToggle(t.name)}
							className={`shrink-0 self-start rounded-full border px-2.5 py-0.5 text-xs ${
								active
									? 'border-quest-500 bg-quest-500/15 text-quest-200'
									: 'border-zinc-700 text-zinc-400 hover:border-zinc-500'
							}`}>
							{t.label}
						</button>
					);
				})}
			</div>
		</div>
	);
}
