/**
 * The one shape every `/api/*.json` route answers in.
 *
 * The headers are the contract -- a wrong charset or a missing `Cache-Control`
 * is invisible until a CDN caches the first one forever -- and four routes
 * restating them was four places for one to drift.
 */
const CACHE_CONTROL = 'public, max-age=300, s-maxage=3600';

export interface JsonOptions {
	/**
	 * Indented output. On for the documented public endpoints, which are read
	 * by people, and off for `browse.json`, which is megabytes a browser parses.
	 */
	pretty?: boolean;
}

export function json<T>(body: T, options: JsonOptions = {}): Response {
	return new Response(JSON.stringify(body, null, options.pretty ? 2 : 0), {
		status: 200,
		headers: {
			'Content-Type': 'application/json; charset=utf-8',
			'Cache-Control': CACHE_CONTROL,
		},
	});
}

/** Wraps a listing in the envelope the public endpoints document. */
export function listing<T>(key: string, items: T[]): Record<string, unknown> {
	return {
		generatedAt: new Date().toISOString(),
		count: items.length,
		[key]: items,
	};
}
