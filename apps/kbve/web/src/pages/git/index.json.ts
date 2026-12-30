import type { APIRoute } from 'astro';

import { archiveHref, cloneUrl, mirrorRepos } from '@/lib/git-mirror';

// What kbve.com/git publishes, for machines: each repo's head, clone and
// archive, so a consumer can pin or fetch one without scraping the pages.
export const GET: APIRoute = () =>
	new Response(
		JSON.stringify({
			repos: mirrorRepos().map((r) => ({
				repo: r.repo,
				description: r.description,
				license: r.license,
				head: r.head,
				date: r.date,
				clone: cloneUrl(r),
				archive: archiveHref(r) && `https://kbve.com${archiveHref(r)}`,
			})),
		}),
		{ headers: { 'Content-Type': 'application/json' } },
	);
