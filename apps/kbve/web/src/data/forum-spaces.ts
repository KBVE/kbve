/**
 * Build-time forum spaces fetch.
 *
 * Astro is SSG; this module is imported from .astro frontmatter and
 * the fetch resolves once during `astro build`. The result is baked
 * into the static output. services/forum serves the live JSON at
 * /api/v1/forum/spaces (cached 5min in-process); we hit prod by
 * default but allow override via KBVE_FORUM_API for local rigs.
 *
 * If the upstream is unreachable we fall back to a hardcoded mirror
 * of the seeded spaces so the build never breaks on a transient
 * outage.
 */

import type { ForumSpaceSummary, ForumSpaces } from '@kbve/proto/forum-schema';

export type ForumSpace = ForumSpaceSummary;

const FALLBACK: ForumSpace[] = [
	{
		id: '',
		slug: 'announcements',
		name: 'Announcements',
		description: 'Site updates and announcements from the KBVE team.',
		status: 'active',
		allowed_types: ['announcement', 'discussion'],
		post_policy: 'staff',
		thread_count: 0,
	},
	{
		id: '',
		slug: 'civics',
		name: 'Civics',
		description: 'How places are run and who decides: governments, elections, laws, cities and public life. Use tags like #elections, #government, #cities, #justice, #health, #education, #climate, #world to filter.',
		status: 'active',
		allowed_types: ['discussion', 'question', 'guide', 'poll', 'megathread'],
		post_policy: 'open',
		thread_count: 0,
	},
	{
		id: '',
		slug: 'gaming',
		name: 'Gaming',
		description: 'General gaming chat — any game, any platform. Use tags like #rareicon, #minecraft, #osrs to filter, or browse /forum/tags for the full list.',
		status: 'active',
		allowed_types: ['discussion', 'question', 'guide', 'lfg', 'showcase', 'poll', 'megathread'],
		post_policy: 'open',
		thread_count: 0,
	},
	{
		id: '',
		slug: 'lounge',
		name: 'Lounge',
		description: 'Everything else: introductions, humor and off-topic. Use tags like #introductions, #satire to filter.',
		status: 'active',
		allowed_types: ['discussion', 'question', 'showcase', 'poll', 'megathread'],
		post_policy: 'open',
		thread_count: 0,
	},
	{
		id: '',
		slug: 'markets',
		name: 'Markets',
		description: 'Money and the economy: companies, stocks, crypto, jobs and the cost of living. Use tags like #economy, #stocks, #crypto to filter. For talking about markets, not for buying and selling here.',
		status: 'active',
		allowed_types: ['discussion', 'question', 'guide', 'poll', 'megathread'],
		post_policy: 'open',
		thread_count: 0,
	},
	{
		id: '',
		slug: 'support',
		name: 'Support',
		description: 'Help, bug reports, and account questions for KBVE projects. Acts as a public ticket system — please search before posting.',
		status: 'active',
		allowed_types: ['question', 'discussion', 'announcement'],
		post_policy: 'open',
		thread_count: 0,
	},
	{
		id: '',
		slug: 'tech',
		name: 'Tech',
		description: 'Code, AI, hardware and self-hosting. Use tags like #rust, #docker, #ai, #unreal to filter. Bugs in KBVE projects go to Support.',
		status: 'active',
		allowed_types: ['discussion', 'question', 'guide', 'showcase', 'poll', 'megathread'],
		post_policy: 'open',
		thread_count: 0,
	},
];

const SOURCE =
	process.env.KBVE_FORUM_API ?? 'https://kbve.com/api/v1/forum/spaces';

let cached: ForumSpace[] | null = null;

export async function getForumSpaces(): Promise<ForumSpace[]> {
	if (cached) return cached;
	try {
		const res = await fetch(SOURCE, {
			signal: AbortSignal.timeout(5000),
			headers: { accept: 'application/json' },
		});
		if (!res.ok) throw new Error(`upstream ${res.status}`);
		const data = (await res.json()) as ForumSpaces;
		cached = data.spaces && data.spaces.length > 0 ? data.spaces : FALLBACK;
	} catch (err) {
		console.warn(
			`[forum-spaces] ${SOURCE} unreachable, using fallback:`,
			err instanceof Error ? err.message : err,
		);
		cached = FALLBACK;
	}
	return cached;
}
