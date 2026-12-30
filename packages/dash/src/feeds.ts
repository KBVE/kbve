import type { z } from 'zod';
import {
	ReleasesFeedSchema,
	SecurityFeedSchema,
	type SecurityFeed,
} from '@kbve/proto/feeds-schema';
import type { ReleasesSummary, SecuritySummary } from './cards';
import type { DashGet } from './client';
import { feedStatus } from './feedAge';
import type { ServiceStatus } from './status';

/** Public static files on kbve.com; asked for without a token. */
export const SECURITY_FEED = '/data/dashboard/security.json';
export const RELEASES_FEED = '/data/dashboard/releases.json';

async function readFeed<S extends z.ZodType>(
	get: DashGet,
	path: string,
	schema: S,
): Promise<z.infer<S> | null> {
	try {
		const resp = await get(path);
		if (!resp.ok) return null;
		return schema.safeParse(await resp.json()).data ?? null;
	} catch {
		return null;
	}
}

export const parseSecurityFeed = (raw: unknown): SecurityFeed | null =>
	SecurityFeedSchema.safeParse(raw).data ?? null;

/** Null when the feed was not read, or carries no counts at all. */
export async function fetchSecuritySummary(
	get: DashGet,
): Promise<SecuritySummary | null> {
	const feed = await readFeed(get, SECURITY_FEED, SecurityFeedSchema);
	if (!feed?.summary) return null;
	const { critical = null, high = null, medium = null, low = null, info = null } =
		feed.summary;
	return {
		generated_at: feed.generated_at ?? '',
		critical,
		high,
		medium,
		low,
		total: [critical, high, medium, low, info].reduce(
			(sum, n) => (sum === null || n === null ? null : sum + n),
			0,
		),
	};
}

/** Null when the feed was not read, or carries no counts at all. */
export async function fetchReleasesSummary(
	get: DashGet,
): Promise<ReleasesSummary | null> {
	const feed = await readFeed(get, RELEASES_FEED, ReleasesFeedSchema);
	if (!feed || (feed.total == null && !feed.summary)) return null;
	const by = feed.summary ?? {};
	return {
		generated_at: feed.generated_at ?? '',
		total: feed.total ?? null,
		waiting: feed.waiting ?? null,
		tagPending: by['tag-pending'] ?? null,
		unreleased: by['changes-unreleased'] ?? null,
		behind: by['manifest-behind'] ?? null,
	};
}

/** A critical finding outranks the age of the scan that found it. */
export function securityStatus(
	s: SecuritySummary,
	now = Date.now(),
): ServiceStatus {
	if (s.critical !== null && s.critical > 0) return 'degraded';
	if (s.critical === null || s.high === null) return 'unavailable';
	return feedStatus(s.generated_at, now);
}

export function releasesStatus(
	r: ReleasesSummary,
	now = Date.now(),
): ServiceStatus {
	return r.total === null ? 'unavailable' : feedStatus(r.generated_at, now);
}
