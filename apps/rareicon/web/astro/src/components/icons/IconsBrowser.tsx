import { useEffect, useMemo, useState } from 'react';
import type { TermSummary } from '@/lib/icons/terms';
import { Bind, useActions, useScope, useScopeState } from '@/lib/scope';

const PAGE_SIZE = 60;
const SETTLE_MS = 200;

interface Props {
	/** How many terms the catalog holds, for the count before the fetch lands. */
	totalCount: number;
	/** Where the full catalog lives. */
	catalogUrl: string;
	/** Synonym map keyed by base ref to its search aliases. */
	synonyms: Record<string, string[]>;
	/** Base path for term detail links (no trailing slash). */
	basePath?: string;
	featuredLimit?: number;
}

type Facet = 'category' | 'theme' | 'source';
type Toggle = 'multi' | 'cc';

interface Filters {
	style: string | null;
	category: string | null;
	theme: string | null;
	source: string | null;
	multi: boolean;
	cc: boolean;
}

const NONE: Filters = {
	style: null,
	category: null,
	theme: null,
	source: null,
	multi: false,
	cc: false,
};

const FACET_NAMES: Record<Facet, string> = {
	category: 'Category',
	theme: 'Theme',
	source: 'Source',
};

/// Every base ref whose alias list contains the query, so "blade" finds
/// `sword` when the ledger carries `{ sword: ["blade", ...] }`.
function refsMatchingSynonym(q: string, synonyms: Record<string, string[]>): Set<string> {
	const out = new Set<string>();
	if (!q) return out;
	for (const [baseRef, aliases] of Object.entries(synonyms)) {
		if (baseRef.toLowerCase().includes(q)) out.add(baseRef);
		for (const a of aliases) {
			if (a.toLowerCase().includes(q)) {
				out.add(baseRef);
				break;
			}
		}
	}
	return out;
}

/// Filters live in the URL, so a filtered view can be linked to and the term
/// pages' tag links land on one.
function fromUrl(): { query: string; filters: Filters } {
	const p = new URLSearchParams(location.search);
	return {
		query: p.get('q') ?? '',
		filters: {
			style: p.get('style'),
			category: p.get('category'),
			theme: p.get('theme'),
			source: p.get('source'),
			multi: p.get('multi') === '1',
			cc: p.get('cc') === '1',
		},
	};
}

function toUrl(query: string, f: Filters) {
	const p = new URLSearchParams();
	if (query) p.set('q', query);
	for (const k of ['style', 'category', 'theme', 'source'] as const) {
		const v = f[k];
		if (v) p.set(k, v);
	}
	if (f.multi) p.set('multi', '1');
	if (f.cc) p.set('cc', '1');
	const search = p.toString();
	const next = `${location.pathname}${search ? `?${search}` : ''}${location.hash}`;
	if (next !== `${location.pathname}${location.search}${location.hash}`) {
		history.replaceState(history.state, '', next);
	}
}

function Tile({ t, basePath }: { t: TermSummary; basePath: string }) {
	return (
		<li className="ri-icon-tile__item">
			<a href={`${basePath}/${t.ref}/`} className="ri-icon-tile ri-icons-browser__card">
				<span
					className="ri-icon-tile__well"
					aria-hidden="true"
					dangerouslySetInnerHTML={{ __html: t.previewSvg ?? '' }}
				/>
				<span className="ri-icon-tile__name">{t.name}</span>
			</a>
		</li>
	);
}

export default function IconsBrowser({
	totalCount,
	catalogUrl,
	synonyms,
	basePath = '/icons',
	featuredLimit = 12,
}: Props) {
	const { anchor, root } = useScope();
	const [initial] = useState(fromUrl);
	const [terms, setTerms] = useState<TermSummary[] | null>(null);
	const [catalog, setCatalog] = useState<'loading' | 'ready' | 'error'>('loading');
	const [attempt, setAttempt] = useState(0);
	const [typed, setTyped] = useState(initial.query);
	const [query, setQuery] = useState(initial.query);
	const [filters, setFilters] = useState<Filters>(initial.filters);
	const [filtersOpen, setFiltersOpen] = useState(false);
	const [visibleCount, setVisibleCount] = useState(PAGE_SIZE);

	useEffect(() => {
		let cancelled = false;
		setCatalog('loading');
		fetch(catalogUrl)
			.then((r) => (r.ok ? r.json() : Promise.reject(new Error(String(r.status)))))
			.then((data: { terms?: TermSummary[] }) => {
				if (cancelled) return;
				if (data?.terms?.length) {
					setTerms(data.terms);
					setCatalog('ready');
				} else setCatalog('error');
			})
			.catch(() => {
				// The printed first screen stays browsable; its links still work.
				if (!cancelled) setCatalog('error');
			});
		return () => {
			cancelled = true;
		};
	}, [catalogUrl, attempt]);

	// Search settles before it filters, so the count is announced once rather
	// than on every keystroke.
	useEffect(() => {
		const id = setTimeout(() => setQuery(typed.trim().toLowerCase()), SETTLE_MS);
		return () => clearTimeout(id);
	}, [typed]);

	useEffect(() => {
		toUrl(typed.trim(), filters);
	}, [typed, filters]);

	useEffect(() => {
		setVisibleCount(PAGE_SIZE);
	}, [query, filters]);

	const panelCount =
		Number(!!filters.category) +
		Number(!!filters.theme) +
		Number(!!filters.source) +
		Number(filters.multi) +
		Number(filters.cc);
	const narrowed = !!query || !!filters.style || panelCount > 0;

	const featured = useMemo(
		() => (terms ?? []).filter((t) => t.featured).slice(0, featuredLimit),
		[terms, featuredLimit],
	);

	const filtered = useMemo(() => {
		if (!terms) return [];
		const synonymHits = refsMatchingSynonym(query, synonyms);
		return terms.filter((t) => {
			if (filters.category && !t.categories.includes(filters.category)) return false;
			if (filters.style && !t.styles.includes(filters.style)) return false;
			if (filters.theme && !t.themes.includes(filters.theme)) return false;
			if (filters.source && !t.sourcePacks.includes(filters.source)) return false;
			if (filters.multi && !t.multiSource) return false;
			if (filters.cc && !t.attributionRequired) return false;
			if (!query) return true;
			if (synonymHits.has(t.ref)) return true;
			const haystack = [
				t.ref,
				t.name,
				t.description ?? '',
				...t.categories,
				...t.tags,
				...t.variantTags,
				...t.themes,
				...t.sourcePacks,
				...t.keywords,
			]
				.join(' ')
				.toLowerCase();
			return haystack.includes(query);
		});
	}, [terms, query, filters, synonyms]);

	const rest = useMemo(() => {
		const shown = new Set(featured.map((t) => t.ref));
		return filtered.filter((t) => !shown.has(t.ref));
	}, [filtered, featured]);

	const list = narrowed ? filtered : rest;
	const shown = list.slice(0, narrowed ? visibleCount : visibleCount - featured.length);
	const ready = catalog === 'ready';
	const total = terms?.length ?? totalCount;

	useScopeState(root, {
		catalog,
		list: ready && narrowed && filtered.length === 0 ? 'empty' : 'full',
		more: ready && shown.length < list.length ? 'yes' : 'no',
		filters: filtersOpen ? 'open' : 'closed',
		active: panelCount > 0 ? 'yes' : 'no',
	});

	const setFacet = (facet: Facet, value: string | null) =>
		setFilters((f) => ({ ...f, [facet]: f[facet] === value ? null : value }));
	const flip = (key: Toggle) => setFilters((f) => ({ ...f, [key]: !f[key] }));
	const clearAll = () => {
		setFilters(NONE);
		setTyped('');
	};

	useActions(root, {
		filters: () => setFiltersOpen((open) => !open),
		clear: clearAll,
		more: () => setVisibleCount((c) => c + PAGE_SIZE),
		retry: () => setAttempt((n) => n + 1),
	});

	// The field, the style radios and the facet values are printed by Astro;
	// the island listens to them and mirrors its state back onto them.
	useEffect(() => {
		if (!root) return;
		const field = root.querySelector<HTMLInputElement>('[data-ri-search]');
		const onInput = () => setTyped(field?.value ?? '');
		const onKey = (e: KeyboardEvent) => {
			if (e.key === 'Escape' && field?.value) {
				e.preventDefault();
				setTyped('');
			}
		};
		const onChange = (e: Event) => {
			const el = e.target as HTMLInputElement;
			if (el.name === 'ri-style') setFilters((f) => ({ ...f, style: el.value || null }));
		};
		const onClick = (e: MouseEvent) => {
			const el = (e.target as Element).closest<HTMLElement>('[data-facet]');
			if (!el || el.closest('[data-scope]') !== root) return;
			// A category is also a page: a modified click opens it as one.
			if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
			e.preventDefault();
			const facet = el.dataset.facet;
			if (facet === 'multi' || facet === 'cc') flip(facet);
			else if (facet === 'category' || facet === 'theme' || facet === 'source')
				setFacet(facet, el.dataset.value ?? null);
		};
		field?.addEventListener('input', onInput);
		field?.addEventListener('keydown', onKey);
		root.addEventListener('change', onChange);
		root.addEventListener('click', onClick);
		return () => {
			field?.removeEventListener('input', onInput);
			field?.removeEventListener('keydown', onKey);
			root.removeEventListener('change', onChange);
			root.removeEventListener('click', onClick);
		};
	}, [root]);

	useEffect(() => {
		const field = root?.querySelector<HTMLInputElement>('[data-ri-search]');
		if (field && field.value !== typed) field.value = typed;
	}, [root, typed]);

	useEffect(() => {
		if (!root) return;
		const style = root.querySelector<HTMLInputElement>(
			`input[name="ri-style"][value="${CSS.escape(filters.style ?? '')}"]`,
		);
		if (style) style.checked = true;
		for (const el of root.querySelectorAll<HTMLElement>('[data-facet]')) {
			const facet = el.dataset.facet as Facet | Toggle;
			const on =
				facet === 'multi' || facet === 'cc'
					? filters[facet]
					: filters[facet] === el.dataset.value;
			if (el.tagName === 'A') {
				if (on) el.setAttribute('aria-current', 'true');
				else el.removeAttribute('aria-current');
			} else el.setAttribute('aria-pressed', String(on));
		}
	}, [root, filters]);

	useEffect(() => {
		root?.querySelector('[data-action="filters"]')?.setAttribute('aria-expanded', String(filtersOpen));
	}, [root, filtersOpen]);

	// Paging runs ahead of the reader, as it always has; the button stays for
	// keyboards and for anyone the observer misses.
	const hasMore = ready && shown.length < list.length;
	useEffect(() => {
		const more = root?.querySelector('[data-action="more"]');
		if (!more || !hasMore) return;
		const obs = new IntersectionObserver(
			(entries) => {
				if (entries[0]?.isIntersecting) setVisibleCount((c) => c + PAGE_SIZE);
			},
			{ rootMargin: '600px 0px' },
		);
		obs.observe(more);
		return () => obs.disconnect();
	}, [root, hasMore, visibleCount]);

	const tokens: { key: string; label: string; value: string; remove: () => void }[] = [];
	for (const facet of ['category', 'theme', 'source'] as const) {
		const v = filters[facet];
		if (v) tokens.push({ key: facet, label: FACET_NAMES[facet], value: v, remove: () => setFacet(facet, null) });
	}
	if (filters.multi) tokens.push({ key: 'multi', label: 'Sources', value: 'multi-source only', remove: () => flip('multi') });
	if (filters.cc) tokens.push({ key: 'cc', label: 'Licence', value: 'attribution required', remove: () => flip('cc') });

	return (
		<>
			{anchor}
			<Bind root={root} name="count">
				{ready && narrowed ? `${filtered.length} / ${total} terms` : `${total} terms`}
			</Bind>
			<Bind root={root} name="filter-count">
				{panelCount > 0 && (
					<>
						<span className="visually-hidden">, </span>
						{panelCount}
						<span className="visually-hidden"> active</span>
					</>
				)}
			</Bind>
			<Bind root={root} name="tokens">
				{tokens.map((t) => (
					<button
						key={t.key}
						type="button"
						className="ri-icons__token"
						aria-label={`Clear the ${t.label.toLowerCase()} filter`}
						onClick={t.remove}>
						<span className="ri-icons__token-facet">{t.label}</span> {t.value}
						<svg className="ri-icons__token-x" viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
							<path d="M4 4l8 8M12 4l-8 8" stroke="currentColor" strokeWidth="1.5" fill="none" />
						</svg>
					</button>
				))}
				{tokens.length > 1 && (
					<button type="button" className="ri-icons__token ri-icons__token--all" onClick={clearAll}>
						Clear all
					</button>
				)}
			</Bind>
			{ready && (
				<Bind root={root} name="cards">
					{!narrowed && featured.length > 0 && (
						<section className="ri-icons__group" aria-labelledby="ri-icons-featured">
							<h2 className="ri-icons__group-name" id="ri-icons-featured">
								Featured
							</h2>
							<ul className="ri-icon-grid">
								{featured.map((t) => (
									<Tile key={t.ref} t={t} basePath={basePath} />
								))}
							</ul>
						</section>
					)}
					{shown.length > 0 && (
						<section className="ri-icons__group" aria-labelledby="ri-icons-all">
							<h2 className={narrowed ? 'visually-hidden' : 'ri-icons__group-name'} id="ri-icons-all">
								{narrowed ? 'Matching icons' : 'All icons'}
							</h2>
							<ul className="ri-icon-grid">
								{shown.map((t) => (
									<Tile key={t.ref} t={t} basePath={basePath} />
								))}
							</ul>
						</section>
					)}
				</Bind>
			)}
		</>
	);
}
