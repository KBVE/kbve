import { parseSecurityFeed } from '@kbve/dash';
import type { SecurityAdvisory, SeverityCounts } from '@kbve/proto/feeds-schema';

export const SEVERITIES = ['critical', 'high', 'medium', 'low', 'info'] as const;
export type Severity = (typeof SEVERITIES)[number];

export interface Advisory {
	id: string;
	title: string;
	severity: Severity;
	package: string;
	url: string;
	/** Locked versions the advisory was found at. */
	versions: string[];
	/** The audit's fixed range, when it names one. */
	fix: string;
	/** unmaintained, unsound or yanked, for a cargo notice. */
	kind: string;
}

/** Null where the feed did not carry the count. */
export type Counts = Record<Severity, number | null>;

export interface SecurityGroup {
	eco: string;
	total: number;
	severities: Counts;
	advisories: Advisory[];
}

export interface SecurityView {
	generatedAt: string;
	summary: Counts;
	urgent: number | null;
	groups: SecurityGroup[];
}

const isSeverity = (s: unknown): s is Severity =>
	(SEVERITIES as readonly unknown[]).includes(s);

const counts = (c: SeverityCounts | null | undefined) =>
	Object.fromEntries(SEVERITIES.map((s) => [s, c?.[s] ?? null])) as Counts;

/** The counts added up; null when any was not read. */
export const sumOf = (c: Counts, of: readonly Severity[]): number | null =>
	of.reduce<number | null>((n, s) => (n === null || c[s] === null ? null : n + c[s]), 0);

function advisory(a: SecurityAdvisory): Advisory | null {
	if (!a.package || !isSeverity(a.severity)) return null;
	return {
		id: a.id ?? '',
		title: a.title ?? '',
		severity: a.severity,
		package: a.package,
		url: a.url ?? '',
		versions: a.version ? [a.version] : [],
		fix: a.fix ?? '',
		kind: a.kind ?? '',
	};
}

// The feed lists one row per affected version; the page lists one per
// advisory and package, since the fix is the same move either way.
function distinct(rows: Advisory[]): Advisory[] {
	const seen = new Map<string, Advisory>();
	for (const a of rows) {
		const k = `${a.id}\0${a.package}`;
		const had = seen.get(k);
		if (!had) {
			seen.set(k, { ...a, versions: [...a.versions] });
			continue;
		}
		for (const v of a.versions) if (!had.versions.includes(v)) had.versions.push(v);
		had.fix ||= a.fix;
	}
	return [...seen.values()];
}

export function securityView(raw: unknown): SecurityView | null {
	const feed = parseSecurityFeed(raw);
	if (!feed?.ecosystems) return null;
	const groups = Object.entries(feed.ecosystems).map(([eco, g]) => {
		const rows = (g.advisories ?? [])
			.map(advisory)
			.filter((a): a is Advisory => a !== null);
		const advisories = distinct(rows).sort(
			(a, b) =>
				SEVERITIES.indexOf(a.severity) - SEVERITIES.indexOf(b.severity) ||
				a.package.localeCompare(b.package),
		);
		return {
			eco,
			total: g.total ?? rows.length,
			severities: counts(g.severities),
			advisories,
		};
	});
	const summary = counts(feed.summary);
	return {
		generatedAt: feed.generated_at ?? '',
		summary,
		urgent: sumOf(summary, ['critical', 'high']),
		groups,
	};
}

export function vulnerabilities(g: SecurityGroup): Advisory[] {
	return g.advisories.filter((a) => a.severity !== 'info');
}

export function warnings(g: SecurityGroup): Advisory[] {
	return g.advisories.filter((a) => a.severity === 'info');
}

export interface PackageGroup {
	package: string;
	worst: Severity;
	versions: string[];
	fixes: string[];
	advisories: Advisory[];
}

// One fix per package is the unit of work: five rustls-webpki advisories are
// one bump, so they read as one entry, worst first.
export function byPackage(rows: readonly Advisory[]): PackageGroup[] {
	const groups = new Map<string, PackageGroup>();
	for (const a of rows) {
		const g = groups.get(a.package) ?? {
			package: a.package,
			worst: a.severity,
			versions: [],
			fixes: [],
			advisories: [],
		};
		if (SEVERITIES.indexOf(a.severity) < SEVERITIES.indexOf(g.worst)) g.worst = a.severity;
		for (const v of a.versions) if (!g.versions.includes(v)) g.versions.push(v);
		if (a.fix && !g.fixes.includes(a.fix)) g.fixes.push(a.fix);
		g.advisories.push(a);
		groups.set(a.package, g);
	}
	return [...groups.values()].sort(
		(a, b) =>
			SEVERITIES.indexOf(a.worst) - SEVERITIES.indexOf(b.worst) ||
			b.advisories.length - a.advisories.length ||
			a.package.localeCompare(b.package),
	);
}

export const NOTICE_KINDS = ['unmaintained', 'unsound', 'yanked', 'informational'] as const;
export type NoticeKind = (typeof NOTICE_KINDS)[number];

// Feeds before the kind field carried it only in the id or title.
export function noticeKind(a: Advisory): NoticeKind {
	const k = a.kind || (a.id.startsWith('yanked:') ? 'yanked' : '');
	if ((NOTICE_KINDS as readonly string[]).includes(k)) return k as NoticeKind;
	if (/\bunmaintained\b/i.test(a.title)) return 'unmaintained';
	if (/\bunsound\b/i.test(a.title)) return 'unsound';
	if (/\byanked\b/i.test(a.title)) return 'yanked';
	return 'informational';
}

export function notices(groups: readonly SecurityGroup[]): Record<NoticeKind, Advisory[]> {
	const out = Object.fromEntries(NOTICE_KINDS.map((k) => [k, [] as Advisory[]])) as Record<
		NoticeKind,
		Advisory[]
	>;
	// A crate with three informational advisories is still one crate to look
	// at, so each kind lists a package once.
	for (const g of groups)
		for (const a of warnings(g)) {
			const list = out[noticeKind(a)];
			if (!list.some((b) => b.package === a.package)) list.push(a);
		}
	for (const k of NOTICE_KINDS) out[k].sort((a, b) => a.package.localeCompare(b.package));
	return out;
}
