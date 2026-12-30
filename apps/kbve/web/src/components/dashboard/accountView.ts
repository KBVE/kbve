import type {
	ForumComment,
	ForumSpace,
	ForumThread as ProtoThread,
} from '@kbve/proto/forum-schema';
import type { LedgerRow } from '@kbve/proto/wallet-schema';
import { esc } from './html';
import { ALL_PROVIDERS, type OAuthProvider } from '@kbve/astro/auth/providers';
export const DASH = '—';

export type { GetBalanceResponse as Balance, LedgerRow } from '@kbve/proto/wallet-schema';

export function formatDelta(delta: number): string {
	return `${delta > 0 ? '+' : ''}${delta.toLocaleString()}`;
}

export function describeRow(row: LedgerRow): string {
	return row.reason || row.source_kind.replace(/_/g, ' ');
}

// Ledger reasons carry the job's 32-hex id, which crowded the words out of a
// narrow row; the id keeps its first seven characters, set apart as a ref.
const LONG_ID = /\b[0-9a-f]{16,}\b/i;

export function ledgerLabel(row: LedgerRow): { text: string; ref: string } {
	const raw = describeRow(row).replace(/_/g, ' ');
	const id = raw.match(LONG_ID)?.[0] ?? '';
	const text = (id ? raw.replace(id, '') : raw).replace(/\s+/g, ' ').trim();
	const lead = text.charAt(0).toUpperCase() + text.slice(1).toLowerCase();
	return { text: lead || DASH, ref: id.slice(0, 7).toLowerCase() };
}

// Oldest first, so the line reads left to right as the balance moved.
export function balanceSeries(
	rows: readonly LedgerRow[],
	currency: string,
): number[] {
	return rows
		.filter(
			(r) =>
				r.currency === currency && Number.isFinite(Date.parse(r.created_at)),
		)
		.sort(
			(a, b) =>
				Date.parse(a.created_at) - Date.parse(b.created_at) ||
				a.ledger_id - b.ledger_id,
		)
		.map((r) => r.balance_after);
}

const shortDate = (iso: string) =>
	new Date(iso).toLocaleDateString(undefined, {
		month: 'short',
		day: 'numeric',
		year: 'numeric',
	});

export function ledgerRowHtml(row: LedgerRow): string {
	const up = row.delta >= 0;
	const cur = row.currency === 'credits' ? 'credits' : 'khash';
	const { text, ref } = ledgerLabel(row);
	return `<li class="ac-row" data-cur="${cur}"><span class="ac-row__what">${esc(text)}${ref ? ` <code class="ac-row__ref">${esc(ref)}</code>` : ''}</span><span class="ac-row__delta" data-tone="${up ? 'ok' : 'crit'}">${esc(formatDelta(row.delta))}<span class="ac-row__unit"> ${cur}</span></span><span class="ac-row__when">${esc(shortDate(row.created_at))}</span></li>`;
}

/** A thread row as PostgREST embeds it: kbve.forum.v1 fields, null where unset. */
export type ForumThread = Pick<
	ProtoThread,
	'id' | 'title' | 'status' | 'comment_count' | 'last_activity_at'
> & {
	slug: string | null;
	space?: Pick<ForumSpace, 'slug' | 'name'> | null;
};

export type ForumReply = Pick<
	ForumComment,
	'id' | 'thread_id' | 'body' | 'score' | 'created_at'
> & {
	thread?: (Pick<ProtoThread, 'title'> & { slug: string | null }) | null;
};

export const threadHref = (t: Pick<ForumThread, 'id' | 'slug'>) =>
	`/forum/t/${encodeURIComponent(t.id)}${t.slug ? `/${encodeURIComponent(t.slug)}` : ''}`;

export const replyHref = (r: Pick<ForumReply, 'id' | 'thread_id'>) =>
	`/forum/t/${encodeURIComponent(r.thread_id)}#c${encodeURIComponent(r.id)}`;

// Bodies are markdown; a row has room for one plain line of it.
export function excerpt(body: string, max = 90): string {
	const plain = body
		.replace(/```[\s\S]*?```/g, ' ')
		.replace(/!\[[^\]]*\]\([^)]*\)/g, ' ')
		.replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
		.replace(/^\s*(?:[-*+>#]+|\d+\.)\s*/gm, ' ')
		.replace(/[`*_~|]+/g, ' ')
		.replace(/\s+/g, ' ')
		.trim();
	return plain.length > max ? `${plain.slice(0, max - 1).trimEnd()}…` : plain;
}

export function threadRowHtml(t: ForumThread): string {
	const state =
		t.status !== 'active'
			? `<span class="ac-post__state">${esc(t.status)}</span>`
			: '';
	const replies = `${t.comment_count} ${t.comment_count === 1 ? 'reply' : 'replies'}`;
	return `<li><a class="ac-post" href="${esc(threadHref(t))}"><span class="ac-post__title">${esc(t.title)}</span>${state}<span class="ac-post__meta"><span>${esc(t.space?.name ?? 'Forum')}</span><span>${esc(replies)}</span><span>${esc(shortDate(t.last_activity_at))}</span></span></a></li>`;
}

export function replyRowHtml(r: ForumReply): string {
	return `<li><a class="ac-post" href="${esc(replyHref(r))}"><span class="ac-post__title">${esc(excerpt(r.body) || DASH)}</span><span class="ac-post__meta"><span>in ${esc(r.thread?.title ?? 'a thread')}</span><span>${esc(shortDate(r.created_at))}</span></span></a></li>`;
}

export function formatBytes(n: number): string {
	if (!Number.isFinite(n) || n <= 0) return '0 B';
	const u = ['B', 'KB', 'MB', 'GB', 'TB'];
	const i = Math.min(u.length - 1, Math.floor(Math.log(n) / Math.log(1024)));
	const v = n / 1024 ** i;
	return `${v >= 100 || i === 0 ? Math.round(v) : v.toFixed(1)} ${u[i]}`;
}

export interface NavLike {
	userAgent?: string;
	platform?: string;
	language?: string;
	hardwareConcurrency?: number;
	deviceMemory?: number;
	onLine?: boolean;
}

export function browserName(ua: string | undefined): string {
	if (!ua) return DASH;
	const pick = (re: RegExp, name: string) => {
		const m = ua.match(re);
		return m ? `${name} ${m[1].split('.')[0]}` : null;
	};
	return (
		pick(/Edg\/([\d.]+)/, 'Edge') ??
		pick(/OPR\/([\d.]+)/, 'Opera') ??
		pick(/Firefox\/([\d.]+)/, 'Firefox') ??
		pick(/Chrome\/([\d.]+)/, 'Chrome') ??
		(/Safari\//.test(ua)
			? (pick(/Version\/([\d.]+)/, 'Safari') ?? 'Safari')
			: null) ??
		ua.slice(0, 40)
	);
}

export function deviceRows(nav: NavLike): [string, string][] {
	return [
		['Browser', browserName(nav.userAgent)],
		['Platform', nav.platform || DASH],
		['Language', nav.language || DASH],
		[
			'CPU / memory',
			[
				typeof nav.hardwareConcurrency === 'number'
					? `${nav.hardwareConcurrency} cores`
					: '',
				typeof nav.deviceMemory === 'number' ? `${nav.deviceMemory} GB` : '',
			]
				.filter(Boolean)
				.join(' · ') || DASH,
		],
		['Network', nav.onLine === false ? 'Offline' : 'Online'],
	];
}

export const PROVIDERS = ALL_PROVIDERS;
export type Provider = OAuthProvider;
