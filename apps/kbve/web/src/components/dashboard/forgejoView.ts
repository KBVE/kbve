import { esc } from './html';

// Only the fields of Forgejo's /repos/search answer this page reads.
export interface RawRepo {
	full_name?: string;
	name?: string;
	description?: string;
	private?: boolean;
	fork?: boolean;
	mirror?: boolean;
	archived?: boolean;
	size?: number;
	default_branch?: string;
	updated_at?: string;
	open_issues_count?: number;
	open_pr_counter?: number;
	html_url?: string;
	language?: string;
}

export interface Repo {
	full: string;
	desc: string;
	private: boolean;
	mirror: boolean;
	archived: boolean;
	sizeKb: number;
	branch: string;
	updated: string;
	issues: number;
	pulls: number;
	url: string;
	language: string;
}

export type RepoFilter = 'all' | 'private' | 'public' | 'mirror' | 'archived';

export const FILTERS: ReadonlyArray<readonly [RepoFilter, string]> = [
	['all', 'All'],
	['private', 'Private'],
	['public', 'Public'],
	['mirror', 'Mirrors'],
	['archived', 'Archived'],
];

const n = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) && v > 0 ? v : 0);

export function toRepo(r: RawRepo): Repo {
	return {
		full: r.full_name || r.name || '',
		desc: (r.description ?? '').trim(),
		private: !!r.private,
		mirror: !!r.mirror,
		archived: !!r.archived,
		sizeKb: n(r.size),
		branch: r.default_branch || '',
		updated: r.updated_at || '',
		issues: n(r.open_issues_count),
		pulls: n(r.open_pr_counter),
		// Anything but an https link to the forge would be a link this page did not mean to make.
		url: /^https:\/\//.test(r.html_url ?? '') ? r.html_url! : '',
		language: r.language || '',
	};
}

const time = (iso: string) => {
	const t = Date.parse(iso);
	return Number.isFinite(t) ? t : 0;
};

export const byUpdated = (a: Repo, b: Repo) => time(b.updated) - time(a.updated);

export function summary(repos: readonly Repo[]) {
	let pulls = 0;
	let issues = 0;
	let sizeKb = 0;
	let priv = 0;
	let mirrors = 0;
	for (const r of repos) {
		pulls += r.pulls;
		issues += r.issues;
		sizeKb += r.sizeKb;
		if (r.private) priv++;
		if (r.mirror) mirrors++;
	}
	const pullRepos = repos.filter((r) => r.pulls > 0).length;
	const issueRepos = repos.filter((r) => r.issues > 0).length;
	return { pulls, issues, sizeKb, priv, mirrors, pullRepos, issueRepos };
}

const matches = (r: Repo, f: RepoFilter) =>
	f === 'all' ||
	(f === 'private' && r.private) ||
	(f === 'public' && !r.private) ||
	(f === 'mirror' && r.mirror) ||
	(f === 'archived' && r.archived);

export function counts(repos: readonly Repo[]): Record<RepoFilter, number> {
	const out = { all: 0, private: 0, public: 0, mirror: 0, archived: 0 };
	for (const r of repos) for (const [f] of FILTERS) if (matches(r, f)) out[f]++;
	return out;
}

export function filterRepos(repos: readonly Repo[], f: RepoFilter, query: string): Repo[] {
	const q = query.trim().toLowerCase();
	return repos.filter(
		(r) =>
			matches(r, f) &&
			(!q || r.full.toLowerCase().includes(q) || r.desc.toLowerCase().includes(q)),
	);
}

// Forgejo reports repository size in KiB.
export function sizeOf(kb: number): string {
	if (kb < 1) return '0 KB';
	const units = ['KB', 'MB', 'GB', 'TB'];
	let v = kb;
	let i = 0;
	while (v >= 1024 && i < units.length - 1) {
		v /= 1024;
		i++;
	}
	return `${v >= 100 || i === 0 ? Math.round(v) : Number(v.toFixed(1))} ${units[i]}`;
}

export function ago(iso: string, now: number): string {
	const t = time(iso);
	if (!t) return 'never';
	const s = Math.max(0, Math.round((now - t) / 1000));
	if (s < 60) return 'just now';
	const m = Math.round(s / 60);
	if (m < 60) return `${m} min ago`;
	const h = Math.round(m / 60);
	if (h < 24) return `${h} h ago`;
	const d = Math.round(h / 24);
	if (d < 30) return `${d} d ago`;
	return new Date(t).toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: 'numeric' });
}

const name = (r: Repo) =>
	r.url
		? `<a class="fj-repo__name" href="${esc(r.url)}" target="_blank" rel="noopener noreferrer">${esc(r.full)}</a>`
		: `<span class="fj-repo__name">${esc(r.full)}</span>`;

function tags(r: Repo): string {
	const out: string[] = [];
	if (r.private) out.push('<span class="bd-pill" data-tone="info">Private</span>');
	if (r.mirror) out.push('<span class="bd-pill" data-tone="info">Mirror</span>');
	if (r.archived) out.push('<span class="bd-pill" data-tone="warn">Archived</span>');
	return out.join('');
}

function open(r: Repo): string {
	const bits: string[] = [];
	if (r.pulls) bits.push(`${r.pulls} open PR${r.pulls === 1 ? '' : 's'}`);
	if (r.issues) bits.push(`${r.issues} open issue${r.issues === 1 ? '' : 's'}`);
	return bits.join(', ');
}

export function repoRowHtml(r: Repo, now: number): string {
	const meta = [r.branch && `<span class="fj-repo__branch">${esc(r.branch)}</span>`, r.language && esc(r.language), open(r)]
		.filter(Boolean)
		.join('<span aria-hidden="true"> · </span>');
	return `<li class="fj-repo"><div class="fj-repo__main"><div class="fj-repo__head">${name(r)}${tags(r)}</div>${r.desc ? `<p class="fj-repo__desc">${esc(r.desc)}</p>` : ''}${meta ? `<p class="fj-repo__meta">${meta}</p>` : ''}</div><span class="fj-repo__size">${esc(sizeOf(r.sizeKb))}</span><time class="fj-repo__when" datetime="${esc(r.updated)}">${esc(ago(r.updated, now))}</time></li>`;
}

export function latestHtml(repos: readonly Repo[], now: number, take = 4): string {
	const top = [...repos].sort(byUpdated).slice(0, take);
	if (!top.length) return '<p class="fj-latest__none">No repositories yet.</p>';
	return `<ul class="fj-latest__list">${top
		.map(
			(r) =>
				`<li class="fj-latest__row">${name(r)}<time class="fj-latest__when" datetime="${esc(r.updated)}">${esc(ago(r.updated, now))}</time></li>`,
		)
		.join('')}</ul>`;
}

// Share of the forge's git data per repository, largest first, so the
// repository worth pruning is the first one read.
export function storageHtml(repos: readonly Repo[], take = 6): string {
	const total = repos.reduce((s, r) => s + r.sizeKb, 0);
	if (!total) return '';
	return [...repos]
		.filter((r) => r.sizeKb > 0)
		.sort((a, b) => b.sizeKb - a.sizeKb)
		.slice(0, take)
		.map((r) => {
			const pct = (r.sizeKb / total) * 100;
			const shown = pct >= 10 ? Math.round(pct) : Math.round(pct * 10) / 10;
			return `<li class="fj-share"><span class="fj-share__name">${esc(r.full)}</span><span class="fj-share__size">${esc(sizeOf(r.sizeKb))}</span><span class="fj-share__bar" aria-hidden="true"><span style="width:${Math.max(pct, 0.5).toFixed(1)}%"></span></span><span class="fj-share__pct">${shown}%</span></li>`;
		})
		.join('');
}
