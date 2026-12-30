import {
	ErrorGroupsResponseSchema,
	type ErrorGroup,
} from '@kbve/proto/clickhouse-schema';
import type { DashGet } from './client';
import type { ServiceStatus } from './status';

export type { ErrorGroup };

export const ERROR_GROUPS = '/dashboard/clickhouse/v1/errors';
export const ERROR_WINDOW_MINUTES = 60;
const MAX_GROUPS = 50;

/** The last hour's error groups from ClickHouse, the busiest first. */
export interface ErrorDigest {
	minutes: number;
	groups: ErrorGroup[];
	/** As many groups as were asked for, so there may be more. */
	capped: boolean;
}

/** kbve.clickhouse.v1.ErrorGroupsResponse for the last hour, parsed by its generated schema. */
export async function fetchErrorGroups(
	get: DashGet,
): Promise<ErrorDigest | null> {
	try {
		const resp = await get(ERROR_GROUPS, {
			method: 'POST',
			headers: { 'Content-Type': 'application/json' },
			body: JSON.stringify({ minutes: ERROR_WINDOW_MINUTES, limit: MAX_GROUPS }),
		});
		if (!resp.ok) return null;
		const parsed = ErrorGroupsResponseSchema.safeParse(await resp.json());
		if (!parsed.success) return null;
		const groups = [...parsed.data.rows].sort((a, b) => b.cnt - a.cnt);
		return {
			minutes: ERROR_WINDOW_MINUTES,
			groups,
			capped: groups.length >= MAX_GROUPS,
		};
	} catch {
		return null;
	}
}

/** ClickHouse writes times as UTC without a zone: "2026-12-16 10:00:00.000". */
export function clickhouseTime(t: string): number {
	const iso = t.includes('T') ? t : t.replace(' ', 'T');
	return Date.parse(/[zZ]|[+-]\d\d:?\d\d$/.test(iso) ? iso : `${iso}Z`);
}

/** First seen inside the window: a group that was not there before. */
export function isNewGroup(
	g: ErrorGroup,
	minutes: number,
	now = Date.now(),
): boolean {
	const first = clickhouseTime(g.first_seen);
	return Number.isFinite(first) && now - first <= minutes * 60_000;
}

/** Errors are always arriving somewhere; only a group new this hour degrades the card. */
export function errorsStatus(d: ErrorDigest, now = Date.now()): ServiceStatus {
	return d.groups.some((g) => isNewGroup(g, d.minutes, now)) ? 'degraded' : 'ok';
}

/** The card's figures; lower bounds when the answer was cut. */
export function errorFigures(
	d: ErrorDigest,
	now = Date.now(),
): { label: string; value: string }[] {
	const least = (n: number) => `${n}${d.capped ? '+' : ''}`;
	return [
		{
			label: 'errors this hour',
			value: least(d.groups.reduce((n, g) => n + g.cnt, 0)),
		},
		{ label: 'kinds', value: least(d.groups.length) },
		{
			label: 'new',
			value: least(d.groups.filter((g) => isNewGroup(g, d.minutes, now)).length),
		},
	];
}

/** met triage's key for a pod-log group: namespace and the FNV-1a of namespace, NUL, signature. */
export function triageKey(g: Pick<ErrorGroup, 'pod_namespace' | 'signature'>): string {
	let h = 0xcbf29ce484222325n;
	const bytes = new TextEncoder().encode(`${g.pod_namespace}\0${g.signature}`);
	for (const b of bytes) {
		h ^= BigInt(b);
		h = (h * 0x100000001b3n) & 0xffffffffffffffffn;
	}
	return `${g.pod_namespace}/${h.toString(16).padStart(16, '0')}`;
}

/** The key in an issue's `<!-- metrics-fingerprint: … -->` line, read above its first fence only. */
export function triageKeyOf(body: string): string | null {
	for (const raw of body.split('\n')) {
		const line = raw.trim();
		if (line.startsWith('```')) return null;
		const m = /^<!-- metrics-fingerprint: (\S+) -->$/.exec(line);
		if (m) return m[1];
	}
	return null;
}
