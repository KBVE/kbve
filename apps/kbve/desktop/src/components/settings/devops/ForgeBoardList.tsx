import React, {
	memo,
	useCallback,
	useDeferredValue,
	useMemo,
	useRef,
	useState,
} from 'react';
import { useTranslation } from 'react-i18next';
import { useVirtualizer } from '@tanstack/react-virtual';
import {
	AlertCircle,
	ChevronDown,
	ChevronRight,
	RefreshCcw,
	Search,
	X,
} from 'lucide-react';
import {
	buildRows,
	facetsOf,
	filterItems,
	indexItems,
	type BoardItem,
	type Facet,
	type Indexed,
} from '@/lib/forgeBoard';
import { fetchedAgo } from '@/lib/forgeCache';

interface ForgeBoardListProps<T extends BoardItem> {
	items: T[];
	repo: string;
	noun: 'issues' | 'prs';
	fetchedAt: string | null;
	refreshing: boolean;
	error: string | null;
	onRefresh: () => void;
	onEditRepo: () => void;
	renderItem: (entry: Indexed<T>) => React.ReactNode;
	estimateItem: number;
	working?: ReadonlyMap<number, string>;
	empty: React.ReactNode;
}

const GROUP_HEIGHT = 36;

export function ForgeBoardList<T extends BoardItem>({
	items,
	repo,
	noun,
	fetchedAt,
	refreshing,
	error,
	onRefresh,
	onEditRepo,
	renderItem,
	estimateItem,
	empty,
	working,
}: ForgeBoardListProps<T>) {
	const { t } = useTranslation();
	const [query, setQuery] = useState('');
	const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
	const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(new Set());
	const deferredQuery = useDeferredValue(query);

	const indexed = useMemo(() => indexItems(items), [items]);
	const facets = useMemo(() => facetsOf(indexed), [indexed]);
	const shown = useMemo(
		() => filterItems(indexed, deferredQuery, selected),
		[indexed, deferredQuery, selected],
	);
	const rows = useMemo(
		() => buildRows(shown, collapsed, working),
		[shown, collapsed, working],
	);

	const toggleLabel = useCallback((label: string) => {
		setSelected((prev) => {
			const next = new Set(prev);
			if (!next.delete(label)) next.add(label);
			return next;
		});
	}, []);
	const toggleGroup = useCallback((status: string) => {
		setCollapsed((prev) => {
			const next = new Set(prev);
			if (!next.delete(status)) next.add(status);
			return next;
		});
	}, []);

	const scrollRef = useRef<HTMLDivElement>(null);
	const virtualizer = useVirtualizer({
		count: rows.length,
		getScrollElement: () => scrollRef.current,
		estimateSize: (i) =>
			rows[i].kind === 'group' ? GROUP_HEIGHT : estimateItem,
		getItemKey: (i) => rows[i].key,
		overscan: 6,
	});

	const filtering = selected.size > 0 || deferredQuery.trim() !== '';

	return (
		<div className="flex flex-col gap-3">
			<div className="flex items-center justify-between gap-3">
				<div className="flex min-w-0 items-center gap-2 text-sm">
					<span className="text-mid-gray">
						{t(`devops.${noun}.open`, { count: items.length })}
						{filtering &&
							` · ${t('devops.board.shown', { count: shown.length })}`}
					</span>
					<button
						onClick={onEditRepo}
						className="truncate text-xs text-mid-gray/70 hover:text-mid-gray"
						title={repo}>
						({repo})
					</button>
					{fetchedAt && (
						<span className="shrink-0 text-xs text-mid-gray/50">
							{t('devops.updatedAgo', { ago: fetchedAgo(fetchedAt) })}
						</span>
					)}
				</div>
				<button
					onClick={onRefresh}
					disabled={refreshing}
					className="rounded p-1 transition-colors hover:bg-mid-gray/20"
					title={t('devops.refresh')}>
					<RefreshCcw
						className={`h-4 w-4 ${refreshing ? 'animate-spin' : ''}`}
					/>
				</button>
			</div>

			<label className="flex items-center gap-2 rounded-lg border border-mid-gray/20 bg-mid-gray/10 px-3 py-2 focus-within:border-logo-primary">
				<Search className="h-4 w-4 shrink-0 text-mid-gray/70" />
				<input
					type="search"
					value={query}
					onChange={(e) => setQuery(e.target.value)}
					placeholder={t('devops.board.search')}
					className="min-w-0 flex-1 bg-transparent text-sm focus:outline-none"
				/>
				{query && (
					<button
						onClick={() => setQuery('')}
						className="text-mid-gray/70 hover:text-mid-gray"
						title={t('devops.board.clear')}>
						<X className="h-4 w-4" />
					</button>
				)}
			</label>

			<Facets
				facets={facets}
				selected={selected}
				onToggle={toggleLabel}
				onClear={() => setSelected(new Set())}
			/>

			{error && (
				<div className="flex items-center gap-2 text-xs text-red-400">
					<AlertCircle className="h-3 w-3 shrink-0" />
					<span className="truncate" title={error}>
						{error}
					</span>
				</div>
			)}

			{rows.length === 0 ? (
				filtering ? (
					<p className="p-6 text-center text-sm text-mid-gray">
						{t('devops.board.noMatch')}
					</p>
				) : (
					empty
				)
			) : (
				<div
					ref={scrollRef}
					className="h-[calc(100vh-22rem)] min-h-80 overflow-y-auto overscroll-contain pr-1"
					style={{ contain: 'strict' }}>
					<div
						className="relative w-full"
						style={{ height: virtualizer.getTotalSize() }}>
						{virtualizer.getVirtualItems().map((v) => {
							const row = rows[v.index];
							return (
								<div
									key={v.key}
									data-index={v.index}
									ref={virtualizer.measureElement}
									className="absolute left-0 top-0 w-full pb-2"
									style={{ transform: `translateY(${v.start}px)` }}>
									{row.kind === 'group' ? (
										<GroupHeader
											status={row.status}
											count={row.count}
											open={row.open}
											onToggle={toggleGroup}
										/>
									) : (
										renderItem(row.entry)
									)}
								</div>
							);
						})}
					</div>
				</div>
			)}
		</div>
	);
}

const GroupHeader = memo(function GroupHeader({
	status,
	count,
	open,
	onToggle,
}: {
	status: string;
	count: number;
	open: boolean;
	onToggle: (status: string) => void;
}) {
	const { t } = useTranslation();
	const Icon = open ? ChevronDown : ChevronRight;
	return (
		<button
			onClick={() => onToggle(status)}
			className="flex w-full items-center gap-2 rounded px-1 pt-2 text-sm font-medium text-mid-gray hover:text-ink focus-visible:outline-2 focus-visible:outline-[var(--color-focus)]">
			<Icon className="h-3.5 w-3.5" />
			{t(`devops.board.status.${status.replace('status::', '')}`)}
			<span className="text-mid-gray/60">{count}</span>
		</button>
	);
});

const Facets = memo(function Facets({
	facets,
	selected,
	onToggle,
	onClear,
}: {
	facets: Facet[];
	selected: ReadonlySet<string>;
	onToggle: (label: string) => void;
	onClear: () => void;
}) {
	const { t } = useTranslation();
	if (facets.length === 0) return null;
	return (
		<details className="board-filters" open={selected.size > 0 || undefined}>
			<summary className="board-filters__summary">
				{t('devops.board.filter')}
				{selected.size > 0 && (
					<span className="text-logo-primary">{selected.size}</span>
				)}
			</summary>
			<div className="flex flex-col gap-1.5 pt-2">
				{facets.map((facet) => (
					<div key={facet.scope} className="flex items-center gap-2">
						<span className="w-14 shrink-0 text-xs text-mid-gray">
							{facet.scope}
						</span>
						<div className="flex min-w-0 gap-1.5 overflow-x-auto pb-0.5 [scrollbar-width:thin]">
							{facet.labels.map(({ label, count }) => {
								const on = selected.has(label);
								const name = label.includes('::')
									? label.slice(label.indexOf('::') + 2)
									: label;
								return (
									<button
										key={label}
										onClick={() => onToggle(label)}
										aria-pressed={on}
										className={`shrink-0 rounded-full border px-2 py-0.5 text-xs transition-colors ${
											on
												? 'border-logo-primary bg-logo-primary/20 text-ink'
												: 'border-mid-gray/20 text-mid-gray hover:border-mid-gray/40'
										}`}>
										{name}
										<span className="ml-1 text-mid-gray/60">{count}</span>
									</button>
								);
							})}
						</div>
					</div>
				))}
				{selected.size > 0 && (
					<button
						onClick={onClear}
						className="self-start text-xs text-logo-primary hover:underline">
						{t('devops.board.clearFilters')}
					</button>
				)}
			</div>
		</details>
	);
});
