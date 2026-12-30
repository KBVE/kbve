import { useCallback, useEffect, useRef, useState } from 'react';

export interface DirNode {
	id: string;
	label: string;
	x: number;
	y: number;
	r: number;
	n: number;
	files: number;
	c: number;
	/** Doc reference for this code area (e.g. ``/application/rust/``). */
	ref?: string;
	/** moon projects rooted in this directory (unified-graph overlay). */
	moon?: { projects: { name: string; type?: string }[] };
}

/** Edge as emitted by graphify_tiered.py: [source, target, weight, relIdx]. */
export type Edge = [number, number, number, number];

/** Builds before graph 0.1.8 wrote the overlay as `nx`. */
type LegacyDir = DirNode & { nx?: DirNode['moon'] };

export interface Overview {
	meta: {
		dirs: number;
		files: number;
		symbols: number;
		dirEdges: number;
		built_at_commit: string;
		built_at?: string;
		scale: number;
		relations: string[];
	};
	dirs: DirNode[];
	dirEdges: Edge[];
}

export interface FileNode {
	i: number;
	label: string;
	path: string;
	x: number;
	y: number;
	n: number;
}

export interface SymbolNode {
	i: number;
	f: number;
	label: string;
	x: number;
	y: number;
	c: number;
	loc: string;
}

export interface DirChunk {
	dir: string;
	center: [number, number];
	r: number;
	files: FileNode[];
	symbols: SymbolNode[];
	fileEdges: Edge[];
	symbolEdges: Edge[];
}

/** Palette for edge relation buckets (index matches meta.relations order). */
export const REL_COLORS: [number, number, number][] = [
	[0.5, 0.9, 1.0], // imports    — bright cyan
	[1.0, 0.8, 0.4], // calls     — bright amber
	[0.75, 0.75, 0.85], // references — brighter grey
	[0.6, 0.95, 0.65], // contains  — bright green
	[1.0, 0.6, 0.95], // extends   — bright magenta
	[0.65, 0.7, 0.8], // other     — lighter slate
	[0.8, 0.5, 1.0], // depends   — bright violet (NX project deps)
];

export const REL_LABELS = [
	'imports',
	'calls',
	'references',
	'contains',
	'extends',
	'other',
	'depends',
];

interface State {
	overview: Overview | null;
	loading: boolean;
	error: string | null;
}

/**
 * Loads the tiered monorepo graph. The small ``overview.json`` (one bubble per
 * directory) is fetched on mount; per-directory chunks — carrying that
 * directory's files, symbols and intra edges — are fetched lazily via
 * ``loadDir`` and cached, so panning across the graph never re-downloads.
 */
export function useMonorepoGraph(base = '/graphify') {
	const [state, setState] = useState<State>({
		overview: null,
		loading: true,
		error: null,
	});
	const chunks = useRef(new Map<string, DirChunk>());
	const inflight = useRef(new Map<string, Promise<DirChunk | null>>());
	const [, force] = useState(0);

	useEffect(() => {
		let alive = true;
		fetch(`${base}/overview.json`)
			.then((r) => {
				if (!r.ok) throw new Error(`HTTP ${r.status}`);
				return r.json();
			})
			.then((overview: Overview) => {
				for (const d of overview.dirs as LegacyDir[]) d.moon ??= d.nx;
				if (alive) setState({ overview, loading: false, error: null });
			})
			.catch((e: unknown) => {
				if (alive)
					setState({
						overview: null,
						loading: false,
						error: e instanceof Error ? e.message : 'load failed',
					});
			});
		return () => {
			alive = false;
		};
	}, [base]);

	const loadDir = useCallback(
		(slug: string): Promise<DirChunk | null> => {
			if (chunks.current.has(slug))
				return Promise.resolve(chunks.current.get(slug)!);
			if (inflight.current.has(slug)) return inflight.current.get(slug)!;
			const p = fetch(`${base}/dir/${slug}.json`)
				.then((r) => {
					if (!r.ok) throw new Error(`HTTP ${r.status}`);
					return r.json();
				})
				.then((chunk: DirChunk) => {
					chunks.current.set(slug, chunk);
					inflight.current.delete(slug);
					force((n) => n + 1);
					return chunk;
				})
				.catch(() => {
					inflight.current.delete(slug);
					return null;
				});
			inflight.current.set(slug, p);
			return p;
		},
		[base],
	);

	const getChunk = useCallback(
		(slug: string) => chunks.current.get(slug) ?? null,
		[],
	);

	return { ...state, loadDir, getChunk };
}

/** Deterministic HSL→RGB color for a community id (stable across renders). */
export function communityColor(id: number): [number, number, number] {
	const hue = (id * 137.508) % 360;
	return hslToRgb(hue / 360, 0.75, 0.68);
}

// A bubble's hue says which tier it lives in, so the legend means something;
// lightness varies within a tier only to tell neighbours apart.
export const TIERS = [
	{ key: 'apps', hue: 40 },
	{ key: 'services', hue: 352 },
	{ key: 'crates', hue: 190 },
	{ key: 'packages', hue: 150 },
	{ key: 'tools', hue: 270 },
	{ key: 'schemas', hue: 310 },
] as const;

export function tierOf(label: string): number {
	const top = label.split('/', 1)[0];
	return TIERS.findIndex((t) => t.key === top);
}

export function tierColor(label: string): [number, number, number] {
	const t = tierOf(label);
	if (t < 0) return hslToRgb(0, 0, 0.62);
	let h = 0;
	for (let i = 0; i < label.length; i++) h = (h * 31 + label.charCodeAt(i)) | 0;
	const jitter = ((h >>> 0) % 1000) / 1000 - 0.5;
	return hslToRgb(TIERS[t].hue / 360, 0.72, 0.64 + jitter * 0.14);
}

export function tierSwatch(index: number): [number, number, number] {
	return hslToRgb(TIERS[index].hue / 360, 0.72, 0.64);
}

function hslToRgb(h: number, s: number, l: number): [number, number, number] {
	if (s === 0) return [l, l, l];
	const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
	const p = 2 * l - q;
	return [hue(p, q, h + 1 / 3), hue(p, q, h), hue(p, q, h - 1 / 3)];
}

function hue(p: number, q: number, t: number): number {
	if (t < 0) t += 1;
	if (t > 1) t -= 1;
	if (t < 1 / 6) return p + (q - p) * 6 * t;
	if (t < 1 / 2) return q;
	if (t < 2 / 3) return p + (q - p) * (2 / 3 - t) * 6;
	return p;
}
