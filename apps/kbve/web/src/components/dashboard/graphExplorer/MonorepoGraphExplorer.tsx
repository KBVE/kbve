import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Canvas } from '@react-three/fiber';
import {
	useMonorepoGraph,
	REL_COLORS,
	REL_LABELS,
	TIERS,
	tierSwatch,
} from './useMonorepoGraph';
import TieredGraphScene, {
	type ColorMode,
	type HoverInfo,
} from './TieredGraphScene';
import { writeTooltip } from './graphTooltip';

interface Props {
	base?: string;
	// A monorepo folder to fly to once the overview loads.
	focusDir?: string;
	// Monorepo folders kbve.com/git publishes -> their public copy.
	published?: Record<string, string>;
}

// The published folder a directory bubble falls under, or that falls under it:
// a bubble is a project root or two path segments, either side of the folder.
export function publicCopy(
	label: string,
	published: Record<string, string> = {},
): { path: string; href: string } | null {
	for (const [path, href] of Object.entries(published)) {
		if (
			label === path ||
			label.startsWith(`${path}/`) ||
			path.startsWith(`${label}/`)
		)
			return { path, href };
	}
	return null;
}

export function dirFor<T extends { label: string }>(
	dirs: T[],
	folder: string,
): T | undefined {
	return (
		dirs.find((d) => d.label === folder) ??
		dirs
			.filter((d) => folder.startsWith(`${d.label}/`))
			.sort((a, b) => b.label.length - a.label.length)[0] ??
		dirs.find((d) => d.label.startsWith(`${folder}/`))
	);
}

interface PickedDir {
	id: string;
	label: string;
	n: number;
	files: number;
	ref?: string;
	moon?: { projects: { name: string; type?: string }[] };
}

const rgb = (c: readonly [number, number, number]) =>
	`rgb(${Math.round(c[0] * 255)},${Math.round(c[1] * 255)},${Math.round(
		c[2] * 255,
	)})`;

const TREE_URL = 'https://github.com/KBVE/kbve/tree/main/';

function age(iso?: string): string | null {
	if (!iso) return null;
	const ms = Date.now() - Date.parse(iso);
	if (!Number.isFinite(ms) || ms < 0) return null;
	const h = Math.floor(ms / 3.6e6);
	if (h < 1) return 'just now';
	if (h < 48) return `${h}h ago`;
	return `${Math.floor(h / 24)}d ago`;
}

/**
 * Tiered monorepo explorer: a directory overview on mount, drilling lazily
 * into files and symbols as you zoom. The HUD is one grid -- top bar, middle,
 * bottom bar -- so no two panels can sit on the same spot at any width.
 */
export default function MonorepoGraphExplorer({
	base,
	focusDir,
	published,
}: Props) {
	const { overview, loading, error, loadDir, getChunk } =
		useMonorepoGraph(base);
	const root = useRef<HTMLDivElement>(null);
	const zoomReadout = useRef<HTMLSpanElement>(null);
	const showTooltip = useCallback((h: HoverInfo | null) => writeTooltip(h), []);
	useEffect(() => () => writeTooltip(null), []);
	const [colorMode, setColorMode] = useState<ColorMode>('dir');
	const [picked, setPicked] = useState<PickedDir | null>(null);
	const [query, setQuery] = useState('');
	const [focusRequest, setFocusRequest] = useState<{
		id: string;
		seq: number;
	} | null>(null);
	const seq = useRef(0);
	const [labelHost, setLabelHost] = useState<HTMLDivElement | null>(null);
	const [zoomTrigger, setZoomTrigger] = useState<{
		delta: number;
		seq: number;
	} | null>(null);
	const [resetTrigger, setResetTrigger] = useState(0);
	const [helpOpen, setHelpOpen] = useState(false);
	const [isFullscreen, setIsFullscreen] = useState(false);

	const matches = useMemo(() => {
		if (!overview || query.trim().length < 2) return [];
		const q = query.toLowerCase();
		return overview.dirs
			.filter((d) => d.label.toLowerCase().includes(q))
			.slice(0, 8);
	}, [overview, query]);

	const focus = (d: PickedDir) => {
		seq.current += 1;
		setFocusRequest({ id: d.id, seq: seq.current });
		setPicked(d);
		setQuery('');
	};

	const zoomBy = (delta: number) => {
		seq.current += 1;
		setZoomTrigger({ delta, seq: seq.current });
	};

	const resetView = () => {
		setResetTrigger((r) => r + 1);
		setPicked(null);
	};

	const toggleFullscreen = () => {
		const el = root.current;
		if (!el) return;
		if (!document.fullscreenElement) el.requestFullscreen?.()?.catch(() => {});
		else document.exitFullscreen?.()?.catch(() => {});
	};

	const focusedOnce = useRef(false);
	useEffect(() => {
		if (!overview || !focusDir || focusedOnce.current) return;
		focusedOnce.current = true;
		const d = dirFor(overview.dirs as PickedDir[], focusDir);
		if (d) focus(d);
	}, [overview, focusDir]);

	const pickedPublic = picked ? publicCopy(picked.label, published) : null;

	useEffect(() => {
		const sync = () => setIsFullscreen(!!document.fullscreenElement);
		document.addEventListener('fullscreenchange', sync);
		return () => document.removeEventListener('fullscreenchange', sync);
	}, []);

	useEffect(() => {
		const onKey = (e: KeyboardEvent) => {
			if (
				e.target instanceof HTMLInputElement ||
				e.target instanceof HTMLTextAreaElement
			) {
				if (e.key === 'Escape') setQuery('');
				return;
			}
			if (e.metaKey || e.ctrlKey || e.altKey) return;
			switch (e.key) {
				case '+':
				case '=':
					e.preventDefault();
					zoomBy(1.3);
					break;
				case '-':
				case '_':
					e.preventDefault();
					zoomBy(0.7);
					break;
				case 'r':
				case 'R':
					e.preventDefault();
					resetView();
					break;
				case 'f':
				case 'F':
					e.preventDefault();
					toggleFullscreen();
					break;
				case '?':
					e.preventDefault();
					setHelpOpen((o) => !o);
					break;
				case 'Escape':
					setHelpOpen(false);
					setPicked(null);
					break;
			}
		};
		window.addEventListener('keydown', onKey);
		return () => window.removeEventListener('keydown', onKey);
	}, []);

	const built = age(overview?.meta.built_at);

	return (
		<div className="mgx" data-monorepo-graph ref={root}>
			{loading && <div className="mgx__msg">Loading monorepo graph…</div>}
			{error && (
				<div className="mgx__msg mgx__msg--err">
					Failed to load graph: {error}
				</div>
			)}
			{overview && (
				<>
					<Canvas
						orthographic
						camera={{
							position: [0, 0, 100],
							zoom: 1,
							near: 0.1,
							far: 1000,
						}}
						flat
						gl={{ alpha: true, antialias: true }}
						dpr={[1, 2]}>
						<TieredGraphScene
							overview={overview}
							loadDir={loadDir}
							getChunk={getChunk}
							colorMode={colorMode}
							labelHost={labelHost}
							focusRequest={focusRequest}
							zoomTrigger={zoomTrigger}
							resetTrigger={resetTrigger}
							onHover={showTooltip}
							onPickDir={setPicked}
							zoomReadout={zoomReadout}
						/>
					</Canvas>

					<div className="mgx__labels" ref={setLabelHost} />

					<div className="mgx__hud">
						<div className="mgx__top">
							<div className="mgx__search">
								<input
									type="search"
									placeholder="Search directory…"
									aria-label="Search directory"
									value={query}
									onChange={(e) => setQuery(e.target.value)}
								/>
								{matches.length > 0 && (
									<ul>
										{matches.map((d) => (
											<li key={d.id}>
												<button type="button" onClick={() => focus(d)}>
													{d.label}
													<span>{d.n.toLocaleString()}</span>
												</button>
											</li>
										))}
									</ul>
								)}
							</div>
							<div className="mgx__tools">
								<div className="mgx__seg" role="group" aria-label="Color by">
									<button
										type="button"
										className={colorMode === 'dir' ? 'is-active' : ''}
										aria-pressed={colorMode === 'dir'}
										onClick={() => setColorMode('dir')}>
										Tier
									</button>
									<button
										type="button"
										className={colorMode === 'community' ? 'is-active' : ''}
										aria-pressed={colorMode === 'community'}
										onClick={() => setColorMode('community')}>
										Community
									</button>
								</div>
								<button
									type="button"
									className={`mgx__icon ${helpOpen ? 'is-active' : ''}`}
									onClick={() => setHelpOpen((o) => !o)}
									aria-expanded={helpOpen}
									aria-label="Help"
									title="Help (?)">
									?
								</button>
								<button
									type="button"
									className="mgx__icon mgx__fs"
									onClick={toggleFullscreen}
									aria-label={isFullscreen ? 'Exit fullscreen' : 'Fullscreen'}
									title="Fullscreen (F)">
									<svg
										viewBox="0 0 24 24"
										fill="none"
										stroke="currentColor"
										strokeWidth="2"
										strokeLinecap="round">
										{isFullscreen ? (
											<path d="M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5" />
										) : (
											<path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" />
										)}
									</svg>
								</button>
							</div>
						</div>

						<div className="mgx__mid">
							{helpOpen && (
								<div
									className="mgx__card mgx__help"
									role="dialog"
									aria-label="Help">
									<div className="mgx__card-title">Getting around</div>
									<ul>
										<li>Scroll or pinch to zoom, drag to pan.</li>
										<li>
											Click a bubble to open it; keep zooming for its files,
											then symbols.
										</li>
										<li>Click a symbol to open its source.</li>
									</ul>
									<div className="mgx__keys">
										<kbd>+</kbd>
										<kbd>−</kbd> zoom <kbd>R</kbd> reset <kbd>F</kbd> fullscreen{' '}
										<kbd>?</kbd> help <kbd>Esc</kbd> close
									</div>
									<div className="mgx__help-legend">
										<Legend />
									</div>
								</div>
							)}
							{picked && (
								<aside
									className="mgx__card mgx__panel"
									aria-label={picked.label}>
									<button
										type="button"
										className="mgx__panel-close"
										onClick={() => setPicked(null)}
										aria-label="Close panel">
										✕
									</button>
									<div className="mgx__panel-title">{picked.label}</div>
									<div className="mgx__panel-sub">
										{picked.n.toLocaleString()} symbols · {picked.files} files
									</div>
									{pickedPublic && (
										<div className="mgx__panel-public">
											<span className="mgx__public-chip">Public</span>
											Published read-only
										</div>
									)}
									{picked.moon && picked.moon.projects.length > 0 && (
										<div className="mgx__panel-moon">
											{picked.moon.projects.slice(0, 8).map((p) => (
												<span
													key={p.name}
													className="mgx__moon-chip"
													data-type={p.type}>
													{p.name}
												</span>
											))}
											{picked.moon.projects.length > 8 && (
												<span className="mgx__moon-chip">
													+{picked.moon.projects.length - 8}
												</span>
											)}
										</div>
									)}
									<div className="mgx__panel-links">
										{picked.ref && <a href={picked.ref}>Read the docs →</a>}
										{pickedPublic && (
											<a href={pickedPublic.href}>Public copy →</a>
										)}
										<a
											href={`${TREE_URL}${picked.label}`}
											target="_blank"
											rel="noopener">
											Source →
										</a>
									</div>
								</aside>
							)}
						</div>

						<div className="mgx__bottom">
							<div className="mgx__bottom-start">
								<div className="mgx__zoom" role="group" aria-label="Zoom">
									<button
										type="button"
										onClick={() => zoomBy(0.7)}
										aria-label="Zoom out"
										title="Zoom out (−)">
										<svg
											viewBox="0 0 24 24"
											fill="none"
											stroke="currentColor"
											strokeWidth="2"
											strokeLinecap="round">
											<path d="M6 12h12" />
										</svg>
									</button>
									<button
										type="button"
										onClick={resetView}
										aria-label="Reset view"
										title="Reset view (R)">
										<svg
											viewBox="0 0 24 24"
											fill="none"
											stroke="currentColor"
											strokeWidth="2"
											strokeLinecap="round">
											<path d="M4 12a8 8 0 1 0 2.3-5.6M4 4v4h4" />
										</svg>
									</button>
									<button
										type="button"
										onClick={() => zoomBy(1.3)}
										aria-label="Zoom in"
										title="Zoom in (+)">
										<svg
											viewBox="0 0 24 24"
											fill="none"
											stroke="currentColor"
											strokeWidth="2"
											strokeLinecap="round">
											<path d="M6 12h12M12 6v12" />
										</svg>
									</button>
								</div>
								<div className="mgx__card mgx__meta">
									<span>
										<strong>{overview.meta.dirs}</strong> dirs
									</span>
									<span>
										<strong>{overview.meta.files.toLocaleString()}</strong>{' '}
										files
									</span>
									<span className="mgx__meta-wide">
										<strong>{overview.meta.symbols.toLocaleString()}</strong>{' '}
										symbols
									</span>
									<span
										className="mgx__meta-wide"
										title={overview.meta.built_at_commit}>
										<code>{overview.meta.built_at_commit.slice(0, 8)}</code>
										{built && ` · ${built}`}
									</span>
									<span className="mgx__meta-zoom" ref={zoomReadout}>
										1.0×
									</span>
								</div>
							</div>
							<div className="mgx__card mgx__legend">
								<Legend />
							</div>
						</div>
					</div>

				</>
			)}

			<style>{styles}</style>
		</div>
	);
}

function Legend() {
	return (
		<>
			<div className="mgx__legend-row">
				{TIERS.map((t, i) => (
					<span key={t.key} className="mgx__swatch">
						<i
							className="mgx__dot"
							style={{ background: rgb(tierSwatch(i)) }}
						/>
						{t.key}
					</span>
				))}
			</div>
			<div className="mgx__legend-row">
				{REL_LABELS.map((r, i) => (
					<span key={r} className="mgx__swatch">
						<i
							className="mgx__line"
							style={{ background: rgb(REL_COLORS[i]) }}
						/>
						{r}
					</span>
				))}
			</div>
		</>
	);
}

const styles = `
	/* Additive glow and edges vanish on a light surface, so the stage stays dark
	   in both themes: brand tokens here, not the theme-flipping --sl-* ones. */
	.mgx {
		--mgx-bg: var(--color-bg-sunken);
		--mgx-card: color-mix(in srgb, var(--color-bg-raised) 82%, transparent);
		--mgx-line: color-mix(in srgb, var(--color-gold) 20%, transparent);
		--mgx-line-hi: color-mix(in srgb, var(--color-gold) 38%, transparent);
		--mgx-text: var(--color-parchment);
		--mgx-soft: color-mix(in srgb, var(--color-parchment) 82%, transparent);
		--mgx-dim: color-mix(in srgb, var(--color-parchment) 60%, transparent);
		--mgx-acc: var(--color-gold-light);
		--mgx-gut: 14px;
		position: relative;
		width: 100%;
		height: 100%;
		min-height: 420px;
		overflow: hidden;
		color: var(--mgx-text);
		font-family: var(--kbve-font-body);
		background:
			radial-gradient(circle at 1px 1px, color-mix(in srgb, var(--color-gold) 9%, transparent) 1px, transparent 0) 0 0 / 28px 28px,
			radial-gradient(ellipse 70% 60% at 50% 45%, var(--color-bg-raised) 0%, var(--color-bg) 55%, var(--mgx-bg) 100%);
	}
	.mgx:fullscreen { --mgx-gut: 18px; }
	.mgx canvas { display: block; }
	.mgx__msg {
		position: absolute; inset: 0; display: flex; align-items: center;
		justify-content: center; color: var(--mgx-dim); font-size: 0.9rem;
	}
	.mgx__msg--err { color: #f87171; }

	.mgx__labels { position: absolute; inset: 0; pointer-events: none; overflow: hidden; }
	.mgx__label {
		position: absolute; top: 0; left: 0; height: 20px; line-height: 20px;
		white-space: nowrap; pointer-events: none; user-select: none;
		font: 500 11px/20px ui-monospace, SFMono-Regular, Menlo, monospace;
		color: var(--mgx-soft); padding: 0 8px;
		text-shadow: 0 1px 2px color-mix(in srgb, var(--color-bg-sunken) 90%, transparent);
		will-change: transform;
	}
	.mgx__label--dir, .mgx__label--file {
		color: var(--mgx-text); border-radius: 6px;
		background: color-mix(in srgb, var(--color-bg-sunken) 72%, transparent);
		border: 1px solid color-mix(in srgb, var(--color-gold) 14%, transparent);
		text-shadow: none;
	}
	.mgx__label--file { color: var(--mgx-text); background: color-mix(in srgb, var(--color-bg-sunken) 84%, transparent); }

	.mgx__hud {
		position: absolute; inset: var(--mgx-gut); pointer-events: none;
		display: grid; grid-template-rows: auto minmax(0, 1fr) auto; gap: 10px;
	}
	.mgx__hud button, .mgx__hud input, .mgx__card { pointer-events: auto; }
	.mgx__card {
		background: var(--mgx-card); border: 1px solid var(--mgx-line);
		border-radius: var(--bento-radius); backdrop-filter: blur(10px);
		-webkit-backdrop-filter: blur(10px);
		box-shadow: 0 8px 24px rgba(0, 0, 0, 0.25);
	}
	.mgx__card-title { font-family: var(--sl-font); font-weight: 600; font-size: 0.82rem; margin-bottom: 6px; }

	.mgx__top { display: flex; flex-wrap: wrap; gap: 8px; align-items: flex-start; justify-content: space-between; }
	.mgx__tools { display: flex; gap: 6px; align-items: center; }
	.mgx__search { position: relative; flex: 0 1 300px; min-width: 0; }
	.mgx__search input {
		width: 100%; height: 36px; padding: 0 12px; border-radius: 9px;
		border: 1px solid var(--mgx-line-hi); background: var(--mgx-card);
		color: var(--mgx-text); font-size: 0.82rem; backdrop-filter: blur(10px);
		-webkit-backdrop-filter: blur(10px);
	}
	.mgx__search input:focus { outline: none; border-color: var(--mgx-acc); }
	.mgx__search ul {
		position: absolute; top: 42px; left: 0; right: 0; z-index: 5; margin: 0;
		padding: 4px; list-style: none; border-radius: 9px;
		background: color-mix(in srgb, var(--color-bg-sunken) 97%, transparent); border: 1px solid var(--mgx-line-hi);
		box-shadow: 0 12px 32px rgba(0, 0, 0, 0.4);
	}
	.mgx__search li { margin: 0; }
	.mgx__search li button {
		display: flex; justify-content: space-between; gap: 8px; width: 100%;
		padding: 7px 10px; border: 0; border-radius: 6px; background: none;
		color: var(--mgx-soft); font: inherit; font-size: 0.8rem; text-align: left; cursor: pointer;
	}
	.mgx__search li button:hover { background: color-mix(in srgb, var(--color-gold) 16%, transparent); color: var(--mgx-text); }
	.mgx__search li button span { color: var(--mgx-dim); font-size: 0.72rem; }

	.mgx__seg {
		display: inline-flex; height: 36px; padding: 3px; gap: 2px; border-radius: 9px;
		background: var(--mgx-card); border: 1px solid var(--mgx-line-hi);
		backdrop-filter: blur(10px); -webkit-backdrop-filter: blur(10px);
	}
	.mgx__seg button {
		padding: 0 12px; border: 0; border-radius: 6px; background: none;
		color: var(--mgx-dim); font: inherit; font-size: 0.78rem; cursor: pointer;
	}
	.mgx__seg button.is-active { background: var(--color-gold-light); color: var(--color-bg-sunken); }
	.mgx__icon, .mgx__zoom button {
		display: inline-flex; align-items: center; justify-content: center;
		width: 36px; height: 36px; padding: 0; border-radius: 9px;
		border: 1px solid var(--mgx-line-hi); background: var(--mgx-card);
		color: var(--mgx-soft); font-family: inherit; font-size: 0.9rem; font-weight: 600; cursor: pointer;
		backdrop-filter: blur(10px); -webkit-backdrop-filter: blur(10px);
		transition: border-color 0.15s ease, color 0.15s ease;
	}
	.mgx__icon svg, .mgx__zoom svg { width: 18px; height: 18px; }
	.mgx__icon:hover, .mgx__zoom button:hover, .mgx__seg button:not(.is-active):hover { color: var(--mgx-text); border-color: var(--mgx-acc); }
	.mgx__icon.is-active { border-color: var(--mgx-acc); color: var(--mgx-text); }

	.mgx__mid { display: flex; justify-content: space-between; align-items: flex-start; gap: 10px; min-height: 0; }
	.mgx__help, .mgx__panel { max-height: 100%; overflow: auto; padding: 12px 14px; font-size: 0.8rem; }
	.mgx__help { max-width: 360px; }
	.mgx__help ul { margin: 0 0 8px; padding-left: 16px; color: var(--mgx-soft); }
	.mgx__help li { margin: 2px 0; }
	.mgx__keys { color: var(--mgx-dim); font-size: 0.74rem; line-height: 2; }
	.mgx__keys kbd {
		display: inline-block; min-width: 20px; padding: 0 5px; margin-right: 2px;
		text-align: center; font: 0.7rem/18px ui-monospace, monospace; color: var(--mgx-text);
		background: color-mix(in srgb, var(--color-gold) 14%, transparent); border: 1px solid var(--mgx-line-hi); border-radius: 4px;
	}
	.mgx__help-legend { display: none; margin-top: 8px; }
	.mgx__panel { position: relative; width: 320px; margin-left: auto; padding-right: 40px; }
	.mgx__panel-title { font: 600 0.9rem ui-monospace, SFMono-Regular, Menlo, monospace; word-break: break-all; }
	.mgx__panel-sub { color: var(--mgx-dim); font-size: 0.74rem; margin: 3px 0 8px; }
	.mgx__panel-close {
		position: absolute; top: 8px; right: 8px; width: 28px; height: 28px; border: 0;
		border-radius: 6px; background: none; color: var(--mgx-dim); cursor: pointer; font-size: 0.9rem;
	}
	.mgx__panel-close:hover { color: var(--mgx-text); background: color-mix(in srgb, var(--color-gold) 12%, transparent); }
	.mgx__panel-moon { display: flex; flex-wrap: wrap; gap: 4px; margin-bottom: 8px; }
	.mgx__moon-chip {
		font: 0.68rem ui-monospace, monospace; padding: 2px 7px; border-radius: 5px;
		background: color-mix(in srgb, var(--color-red) 24%, transparent); color: var(--color-parchment);
		border: 1px solid color-mix(in srgb, var(--color-red) 55%, transparent);
	}
	.mgx__moon-chip[data-type='application'] {
		background: color-mix(in srgb, var(--color-gold) 18%, transparent); color: var(--color-gold-light);
		border-color: var(--mgx-line-hi);
	}
	.mgx__panel-public { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-bottom: 8px; color: var(--mgx-dim); font-size: 0.72rem; }
	.mgx__public-chip {
		font: 0.66rem ui-monospace, monospace; padding: 1px 7px; border-radius: 999px;
		background: color-mix(in srgb, var(--sl-color-green, #3fb950) 20%, transparent);
		border: 1px solid color-mix(in srgb, var(--sl-color-green, #3fb950) 55%, transparent);
		color: var(--color-parchment);
	}
	.mgx__panel-links { display: flex; flex-wrap: wrap; gap: 14px; }
	.mgx__panel-links a { color: var(--mgx-acc); font-size: 0.76rem; text-decoration: none; }
	.mgx__panel-links a:hover { text-decoration: underline; }

	.mgx__bottom { display: flex; flex-wrap: wrap-reverse; gap: 8px; align-items: flex-end; justify-content: space-between; }
	.mgx__bottom-start { display: flex; gap: 8px; align-items: flex-end; flex-wrap: wrap; }
	.mgx__zoom { display: flex; gap: 4px; }
	.mgx__meta {
		display: flex; flex-wrap: wrap; align-items: center; gap: 4px 12px;
		min-height: 36px; padding: 6px 12px; font-size: 0.76rem; color: var(--mgx-dim);
	}
	.mgx__meta strong { color: var(--mgx-text); font-weight: 600; }
	.mgx__meta code { font-size: 0.72rem; color: var(--mgx-soft); }
	.mgx__meta-zoom { font: 0.72rem ui-monospace, monospace; color: var(--mgx-acc); min-width: 3.5em; text-align: right; }
	.mgx__legend { padding: 8px 12px; display: grid; gap: 4px; }
	.mgx__legend-row { display: flex; flex-wrap: wrap; gap: 4px 12px; }
	.mgx__swatch { display: inline-flex; align-items: center; gap: 6px; color: var(--mgx-soft); font-size: 0.72rem; }
	.mgx__dot { width: 9px; height: 9px; border-radius: 50%; box-shadow: 0 0 6px currentColor; }
	.mgx__line { width: 14px; height: 3px; border-radius: 2px; }

	/* The shared tip lives outside .mgx, so it carries the two colours it reads. */
	.mgx-tip {
		--mgx-dim: color-mix(in srgb, var(--color-parchment) 60%, transparent);
		max-width: 300px; padding: 9px 12px; border-radius: 9px; color: var(--color-parchment);
		background: color-mix(in srgb, var(--color-bg-sunken) 95%, transparent);
		border: 1px solid color-mix(in srgb, var(--color-gold) 38%, transparent);
		box-shadow: 0 10px 30px rgba(0, 0, 0, 0.4);
	}
	.mgx-tip > .kb-tip__body { display: flex; flex-direction: column; gap: 4px; }
	.mgx__kind {
		align-self: flex-start; padding: 2px 7px; border-radius: 4px; font-size: 0.62rem;
		font-weight: 700; letter-spacing: 0.05em; text-transform: uppercase;
		color: var(--color-bg-sunken); background: var(--color-gold-light);
	}
	.mgx__kind--file { background: var(--color-parchment); }
	.mgx__kind--symbol { background: var(--color-red); color: var(--color-parchment); }
	.mgx__tip-label { font: 500 0.82rem ui-monospace, SFMono-Regular, Menlo, monospace; word-break: break-word; }
	.mgx__tip-sub { color: var(--mgx-dim); font-size: 0.72rem; word-break: break-word; }

	@media (max-width: 1100px) {
		.mgx__legend { display: none; }
		.mgx__help-legend { display: grid; gap: 4px; }
	}
	@media (max-width: 640px) {
		.mgx { --mgx-gut: 10px; }
		.mgx__search { flex: 1 1 100%; }
		.mgx__tools { flex: 1 1 100%; justify-content: space-between; }
		.mgx__fs { display: none; }
		.mgx__meta-wide { display: none; }
		.mgx__mid { flex-direction: column; justify-content: flex-end; align-items: stretch; }
		.mgx__help, .mgx__panel { width: auto; max-width: none; margin-left: 0; }
		.mgx__zoom button, .mgx__icon { width: 44px; height: 44px; }
		.mgx__seg { height: 44px; }
		.mgx__search input { height: 44px; font-size: 16px; }
	}
`;
