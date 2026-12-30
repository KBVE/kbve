import { useInfiniteQuery, useQuery } from '@tanstack/react-query';
import { fetchTalent, fetchTaxonomy } from '@web/api/client';
import type {
	Availability,
	TalentList,
	TalentQuery,
} from '@web/api/types';
import { TalentCard } from './TalentCard';
import { EmptyState, ErrorNote, More } from '@web/components/ui';
import { AVAILABILITY_LABELS } from '@web/lib/format';
import { NoTalent } from './empty';
import { useHydrated, withQuery } from './query';
import { num, str, useUrlSearch } from './urlSearch';

const GAME_DEV_ID = 1;

const parse = (p: URLSearchParams): TalentQuery => ({
	q: str(p.get('q')),
	discipline: str(p.get('discipline')),
	tool: str(p.get('tool')),
	availability: num(p.get('availability')) as Availability | undefined,
});

export const TalentBrowser = withQuery(function TalentBrowser() {
	const [search, setSearch, ready] = useUrlSearch(parse);
	const unfiltered = !Object.values(search).some((v) => v !== undefined);

	const { data: taxCache } = useQuery({
		queryKey: ['taxonomy', GAME_DEV_ID],
		queryFn: () => fetchTaxonomy(GAME_DEV_ID),
	});
	const query = useInfiniteQuery({
		queryKey: ['talent-list', 'browse', search],
		queryFn: ({ pageParam }) => fetchTalent({ ...search, cursor: pageParam }),
		initialPageParam: undefined as string | undefined,
		getNextPageParam: (last: TalentList) => last.next_cursor ?? undefined,
		enabled: ready,
	});

	const taxData = useHydrated(taxCache);
	const talent = useHydrated(query.data)?.pages.flatMap(
		(p) => p.talent,
	);
	const disciplines = (taxData?.taxonomy ?? []).filter((t) => t.kind === 1);
	const patch = (next: Partial<TalentQuery>) =>
		setSearch({ ...search, ...next });

	return (
		<div className="mx-auto min-h-svh max-w-6xl">
			<header className="mb-5">
				<h1 className="font-display text-2xl font-bold">Browse talent</h1>
				<p className="text-sm text-zinc-400">
					Vetted game-dev specialists · hired by their work, not their résumé
				</p>
			</header>

			<div className="mb-6 flex flex-wrap items-center gap-3">
				<input
					type="search"
					value={search.q ?? ''}
					onChange={(e) => patch({ q: e.target.value || undefined })}
					placeholder="Search talent…"
					className="min-w-56 flex-1 rounded-lg border border-zinc-700 bg-zinc-900/60 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 focus:border-quest-500 focus:outline-none"
				/>
				<select
					value={search.discipline ?? ''}
					onChange={(e) => patch({ discipline: e.target.value || undefined })}
					className="w-[calc(50%-0.375rem)] rounded-lg border border-zinc-700 bg-zinc-900/60 px-3 py-2 text-sm text-zinc-200 sm:w-48 focus:border-quest-500 focus:outline-none">
					<option value="">All disciplines</option>
					{disciplines.map((d) => (
						<option key={d.id} value={d.name}>
							{d.label}
						</option>
					))}
				</select>
				<select
					value={search.availability ?? ''}
					onChange={(e) =>
						patch({
							availability: e.target.value
								? (Number(e.target.value) as Availability)
								: undefined,
						})
					}
					className="w-[calc(50%-0.375rem)] rounded-lg border border-zinc-700 bg-zinc-900/60 px-3 py-2 text-sm text-zinc-200 sm:w-48 focus:border-quest-500 focus:outline-none">
					<option value="">Any availability</option>
					{([0, 1, 2] as Availability[]).map((a) => (
						<option key={a} value={a}>
							{AVAILABILITY_LABELS[a]}
						</option>
					))}
				</select>
			</div>

			{!talent && (!ready || query.isLoading) ? (
				<div
					className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3"
					aria-busy="true">
					{Array.from({ length: 6 }, (_, i) => (
						<div key={i} aria-hidden className="panel h-40 animate-pulse" />
					))}
				</div>
			) : !talent ? (
				<ErrorNote error={query.error} />
			) : talent.length > 0 ? (
				<div className="space-y-6">
					<div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
						{talent.map((t) => (
							<TalentCard key={t.user_id} talent={t} />
						))}
					</div>
					<More query={query} />
				</div>
			) : unfiltered ? (
				<NoTalent />
			) : (
				<EmptyState title="No talent match those filters" />
			)}
		</div>
	);
});
