import { z } from 'zod';
import { ProfileLinkSchema } from '../api/types';

// Client mirror of jobboard.is_valid_profile_draft / is_valid_profile_links
// (packages/data/sql/dbmate/migrations/20260617200000_jobboard_profile_details.sql
// + the host lock in 20260618000000_jobboard_link_host_lock.sql). The SQL CHECK
// is the source of truth; this is the pre-flight so a bad shape surfaces on the
// client instead of as a server rejection.
//
// Authored with the workspace zod (NOT by extending the generated
// ProfileDraftSchema): the codegen bundle resolves a separate zod module
// instance, and zod v4 rejects schemas from a foreign instance at runtime
// ("expected a Zod schema"). Only LINK_KINDS is read off the generated schema
// (plain data, no cross-instance schema composition).

export const LINK_KINDS = ProfileLinkSchema.shape.kind.options;

// Per-kind host lock. A kind absent here (website/other) accepts any https host.
// Apex + subdomains are allowed (user.itch.io, gist.github.com).
const ALLOWED_HOSTS: Partial<Record<(typeof LINK_KINDS)[number], string[]>> = {
	github: ['github.com'],
	linkedin: ['linkedin.com'],
	itch: ['itch.io'],
	artstation: ['artstation.com'],
	x: ['x.com', 'twitter.com'],
};

export function hostMessage(kind: string): string {
	const hosts = ALLOWED_HOSTS[kind as (typeof LINK_KINDS)[number]];
	return hosts
		? `${kind} link must be on ${hosts.join(' or ')}`
		: 'Invalid URL';
}

export function hostOk(kind: string, url: string): boolean {
	const allowed = ALLOWED_HOSTS[kind as (typeof LINK_KINDS)[number]];
	if (!allowed) return true;
	// Same rule as jobboard.link_host_ok: userinfo or a backslash in the
	// authority lets the shown host differ from where a browser goes.
	const authority = url.replace(/^[a-z][a-z0-9+.-]*:\/\//i, '').split(/[/?#]/)[0];
	if (/[@\\]/.test(authority)) return false;
	let host: string;
	try {
		host = new URL(url).hostname.toLowerCase();
	} catch {
		return false;
	}
	return allowed.some((d) => host === d || host.endsWith(`.${d}`));
}

const httpsUrl = z
	.string()
	.trim()
	.regex(/^https:\/\//i, { message: 'Must be an https:// URL' })
	.max(2048, { message: 'URL too long' });

export const profileLinkCheck = z
	.object({ kind: z.enum(LINK_KINDS), url: httpsUrl })
	.strict()
	.superRefine((link, ctx) => {
		if (!hostOk(link.kind, link.url)) {
			ctx.addIssue({
				code: 'custom',
				path: ['url'],
				message: hostMessage(link.kind),
			});
		}
	});

export const profileDraftSchema = z
	.object({
		headline: z.string().max(200).optional(),
		bio: z.string().max(5000).optional(),
		years_experience: z.number().int().min(0).max(100).optional(),
		location: z.string().max(120).optional(),
		links: z.array(profileLinkCheck).max(20).optional(),
		discipline_ids: z.array(z.number().int().positive()).max(20).optional(),
	})
	.strict();

export type ProfileDraftChecked = z.infer<typeof profileDraftSchema>;
