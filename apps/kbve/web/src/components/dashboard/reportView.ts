export interface ToolchainEntry {
	name: string;
	version: string;
}

export interface LangRow {
	language: string;
	files: number;
	code: number;
	comment: number;
	blank: number;
}

export interface ProjectRow {
	id: string;
	root: string;
	files: number;
	code: number;
	language: string | null;
}

export interface HistoryPoint {
	date: string;
	commit: string;
	projects: number;
	tasks: number;
	files: number;
	code: number;
}

export interface ReportView {
	generatedAt: string;
	commit: string;
	toolchain: ToolchainEntry[];
	projects: number;
	tasks: number;
	byLanguage: [string, number][];
	totals: { files: number; code: number; comment: number; blank: number };
	languages: LangRow[];
	byProject: ProjectRow[];
	history: HistoryPoint[];
}

// The graph rebuilds this daily; the committed copy is what a build bakes in
// and what the page shows if the graph cannot be reached.
export const LIVE_URL = '/graphify/report.json';
export const FALLBACK_URL = '/data/dashboard/report.json';

const num = (v: unknown): number =>
	typeof v === 'number' && Number.isFinite(v) ? v : 0;
const str = (v: unknown): string => (typeof v === 'string' ? v : '');
const list = (v: unknown): Record<string, unknown>[] =>
	Array.isArray(v)
		? v.filter((x): x is Record<string, unknown> => !!x && typeof x === 'object')
		: [];

export function reportView(raw: unknown): ReportView | null {
	if (!raw || typeof raw !== 'object') return null;
	const r = raw as Record<string, unknown>;
	if (r['schema'] !== 2) return null;
	const ws = (r['workspace'] ?? {}) as Record<string, unknown>;
	const t = (r['totals'] ?? {}) as Record<string, unknown>;
	const byLang = (ws['by_language'] ?? {}) as Record<string, unknown>;
	return {
		generatedAt: str(r['generated_at']),
		commit: str(r['commit']),
		toolchain: list(r['toolchain'])
			.map((e) => ({ name: str(e['name']), version: str(e['version']) }))
			.filter((e) => e.name),
		projects: num(ws['projects']),
		tasks: num(ws['tasks']),
		byLanguage: Object.entries(byLang)
			.map(([k, v]): [string, number] => [k, num(v)])
			.sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])),
		totals: {
			files: num(t['files']),
			code: num(t['code']),
			comment: num(t['comment']),
			blank: num(t['blank']),
		},
		languages: list(r['languages']).map((l) => ({
			language: str(l['language']),
			files: num(l['files']),
			code: num(l['code']),
			comment: num(l['comment']),
			blank: num(l['blank']),
		})),
		byProject: list(r['by_project']).map((p) => ({
			id: str(p['id']),
			root: str(p['root']),
			files: num(p['files']),
			code: num(p['code']),
			language: typeof p['language'] === 'string' ? p['language'] : null,
		})),
		history: list(r['history'])
			.map((h) => ({
				date: str(h['date']),
				commit: str(h['commit']),
				projects: num(h['projects']),
				tasks: num(h['tasks']),
				files: num(h['files']),
				code: num(h['code']),
			}))
			.filter((h) => h.date)
			.sort((a, b) => a.date.localeCompare(b.date)),
	};
}

const DAY = 86_400_000;

// The point a week-on-week change is measured from: the newest one at least
// six days older than the latest, else the oldest there is.
export function baseline(history: HistoryPoint[]): HistoryPoint | null {
	if (history.length < 2) return null;
	const last = Date.parse(history[history.length - 1].date);
	const older = history
		.slice(0, -1)
		.filter((h) => last - Date.parse(h.date) >= 6 * DAY);
	return older.length ? older[older.length - 1] : history[0];
}

export function isNewer(a: ReportView, b: ReportView | null): boolean {
	return !b || a.generatedAt > b.generatedAt;
}

async function get(url: string): Promise<ReportView | null> {
	try {
		const resp = await fetch(url, { signal: AbortSignal.timeout(8000) });
		return resp.ok ? reportView(await resp.json()) : null;
	} catch {
		return null;
	}
}

export async function fetchReport(): Promise<ReportView | null> {
	return (await get(LIVE_URL)) ?? (await get(FALLBACK_URL));
}

export const LANG_COLORS: Record<string, string> = {
	TypeScript: '#3178c6',
	'C#': '#9b4dca',
	Rust: '#dea584',
	YAML: '#ef4444',
	JSON: '#64748b',
	Astro: '#ff5d01',
	'C/C++ Header': '#94a3b8',
	SQL: '#0891b2',
	Markdown: '#e2e8f0',
	Python: '#3776ab',
	TOML: '#a78bfa',
	JavaScript: '#f7df1e',
	C: '#a8b9cc',
	'C++': '#00599c',
	Java: '#ed8b00',
	HTML: '#e34c26',
	CSS: '#663399',
	'Bourne Shell': '#4eaa25',
	'Protocol Buffers': '#4285f4',
	GDScript: '#478cbf',
	WGSL: '#005a9c',
};

export const colorForLanguage = (lang: string) =>
	LANG_COLORS[lang] ?? '#475569';
