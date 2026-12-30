import { useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import GraphNeighborhood from './GraphNeighborhood';
import {
	buildGraphIndex,
	type GraphEntity,
	type GraphifyOverviewInput,
	type ProjectGraphInput,
	type SiteGraphInput,
} from '../../lib/graph/buildGraphIndex';
import {
	docRowVisible,
	scopeMatch,
	score,
	type Scope,
} from '../../lib/graph/graphList';

const GRAPH_URL = '/graph/';
const SCOPES: Scope[] = ['all', 'moon', 'graphify', 'site'];

// services/graph serves the first two; the site serves its own link graph. A
// feed that fails leaves its gap in the index rather than failing the page.
const feed = <T,>(url: string): Promise<T | null> =>
	fetch(url)
		.then((r) => (r.ok ? (r.json() as Promise<T>) : null))
		.catch(() => null);

/**
 * Enhances the server-written hub (`GraphHubShell.astro`): it enables the
 * controls, filters the doc rows already in the page by toggling `hidden`, and
 * portals the moon/Graphify entities and the detail card into their slots. It
 * never replaces or removes the server's markup, so a failed feed leaves the
 * rows a crawler saw.
 */
export default function GraphHub() {
	const anchorRef = useRef<HTMLSpanElement>(null);
	const [root, setRoot] = useState<HTMLElement | null>(null);
	const [entities, setEntities] = useState<GraphEntity[]>([]);
	const [loading, setLoading] = useState(true);
	const [error, setError] = useState<string | null>(null);
	const [query, setQuery] = useState('');
	const [scope, setScope] = useState<Scope>('all');
	const [selectedId, setSelectedId] = useState<string | null>(null);
	const [docsShown, setDocsShown] = useState(0);

	useEffect(() => {
		const el = anchorRef.current?.closest<HTMLElement>('[data-graph-hub]');
		if (!el) return;
		const input = el.querySelector<HTMLInputElement>('[data-ghub-search]');
		const buttons = [
			...el.querySelectorAll<HTMLButtonElement>('[data-ghub-scope]'),
		];
		const onInput = () => setQuery(input?.value ?? '');
		input?.addEventListener('input', onInput);
		const clicks = buttons.map((b) => {
			const fn = () => setScope(b.dataset.ghubScope as Scope);
			b.addEventListener('click', fn);
			return fn;
		});
		// Typing before hydration would be dropped, so the controls ship
		// disabled; whatever was typed in a restored form is picked up here.
		if (input) {
			input.disabled = false;
			setQuery(input.value);
		}
		for (const b of buttons) b.disabled = false;
		el.setAttribute('data-ready', '');
		setRoot(el);
		return () => {
			input?.removeEventListener('input', onInput);
			buttons.forEach((b, i) => b.removeEventListener('click', clicks[i]));
		};
	}, []);

	useEffect(() => {
		let alive = true;
		Promise.all([
			feed<ProjectGraphInput>('/graphify/projects.json'),
			feed<GraphifyOverviewInput>('/graphify/overview.json'),
			feed<SiteGraphInput>('/api/sitegraph.json'),
		])
			.then(([moon, graphify, site]) => {
				if (!alive) return;
				const index = buildGraphIndex({ moon, graphify, site });
				if (!index.entities.length) throw new Error('no graph data');
				setEntities(index.entities);
				setLoading(false);
			})
			.catch((e: unknown) => {
				if (!alive) return;
				setError(e instanceof Error ? e.message : 'load failed');
				setLoading(false);
			});
		return () => {
			alive = false;
		};
	}, []);

	const byId = useMemo(() => {
		const m = new Map<string, GraphEntity>();
		for (const e of entities) m.set(e.id, e);
		return m;
	}, [entities]);

	const results = useMemo(() => {
		const q = query.trim().toLowerCase();
		return entities
			.filter((e) => scopeMatch(e, scope))
			.map((e) => ({ e, s: score(e, q) }))
			.filter((r) => r.s > 0)
			.sort((a, b) => b.s - a.s || a.e.name.localeCompare(b.e.name))
			.slice(0, 50)
			.map((r) => r.e);
	}, [entities, query, scope]);

	const selected = selectedId ? byId.get(selectedId) : undefined;

	const recenter = (name: string) => {
		if (byId.has(name)) setSelectedId(name);
	};

	useEffect(() => {
		if (!root) return;
		const q = query.trim().toLowerCase();
		let shown = 0;
		for (const li of root.querySelectorAll<HTMLElement>('[data-ghub-doc]')) {
			const visible = docRowVisible(
				{ slug: li.dataset.slug ?? '', title: li.dataset.title ?? '' },
				q,
				scope,
			);
			li.hidden = !visible;
			if (visible) shown++;
		}
		setDocsShown(shown);
		for (const b of root.querySelectorAll<HTMLButtonElement>(
			'[data-ghub-scope]',
		)) {
			const on = b.dataset.ghubScope === scope;
			b.setAttribute('aria-selected', String(on));
			b.classList.toggle('is-active', on);
		}
	}, [root, query, scope]);

	useEffect(() => {
		const msg = root?.querySelector<HTMLElement>('[data-ghub-msg]');
		if (!msg) return;
		msg.textContent = loading
			? 'Loading graph index…'
			: error
				? `Failed to load: ${error}`
				: '';
		msg.classList.toggle('ghub__msg--err', !!error);
	}, [root, loading, error]);

	const noMatches = !loading && !docsShown && !results.length;
	useEffect(() => {
		const empty = root?.querySelector<HTMLElement>('[data-ghub-empty]');
		if (!empty) return;
		const q = query.trim();
		empty.textContent = `No matches${q ? ` for “${q}”` : ''}.`;
		empty.hidden = !noMatches;
	}, [root, query, noMatches]);

	useEffect(() => {
		const hint = root?.querySelector<HTMLElement>('[data-ghub-hint]');
		if (hint) hint.hidden = !!selected;
	}, [root, selected]);

	const liveSlot = root?.querySelector<HTMLElement>('[data-ghub-live]');
	const cardSlot = root?.querySelector<HTMLElement>('[data-ghub-card]');

	return (
		<>
			<span ref={anchorRef} hidden />
			{liveSlot &&
				results.length > 0 &&
				createPortal(
					<>
						<h3 className="ghub__group">Projects and directories</h3>
						<ul>
							{results.map((e) => (
								<li key={e.id}>
									<button
										type="button"
										className={
											selectedId === e.id ? 'is-active' : ''
										}
										onClick={() => setSelectedId(e.id)}>
										<span
											className={`ghub__kind ghub__kind--${e.kind}`}>
											{e.type ?? e.kind}
										</span>
										<span className="ghub__name">{e.name}</span>
										<span className="ghub__facets">
											{e.moon && <i title="moon">◆</i>}
											{e.graphify && (
												<i title="Graphify">◈</i>
											)}
											{e.docs?.length && (
												<i title="Docs">▤</i>
											)}
										</span>
									</button>
								</li>
							))}
						</ul>
					</>,
					liveSlot,
				)}
			{cardSlot &&
				selected &&
				createPortal(
					<article className="ghub__card">
						<header>
									<span
										className={`ghub__kind ghub__kind--${selected.kind}`}>
										{selected.type ?? selected.kind}
									</span>
									<h2>{selected.name}</h2>
									{selected.root && (
										<code>{selected.root}</code>
									)}
								</header>

								{selected.moon && (
									<section>
										<h3>
											moon · {selected.moon.deps.length}{' '}
											deps ·{' '}
											{selected.moon.dependents.length}{' '}
											dependents
										</h3>
										<GraphNeighborhood
											center={selected.name}
											deps={selected.moon.deps}
											dependents={selected.moon.dependents}
											onSelect={recenter}
										/>
										<a
											className="ghub__link"
											href={GRAPH_URL}>
											Open in the graph →
										</a>
									</section>
								)}

								{selected.graphify && (
									<section>
										<h3>
											Graphify · {selected.graphify.label}
										</h3>
										<a
											className="ghub__link"
											href={GRAPH_URL}>
											Open in the graph →
										</a>
									</section>
								)}

								{selected.docs?.length ? (
									<section>
										<h3>Docs · {selected.docs.length}</h3>
										<ul className="ghub__docs">
											{selected.docs.map((d) => (
												<li key={d.slug}>
													<a href={`/${d.slug}/`}>
														{d.title}
													</a>
												</li>
											))}
										</ul>
									</section>
								) : null}
						</article>,
						cardSlot,
					)}
		</>
	);
}
