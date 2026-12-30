/**
 * Sitemap-driven weighted route sampler.
 *
 * Pipeline:  sitemap → (core ∪ wsample(N, seed)) → routes
 *
 * - Core routes are always tested.
 * - Remaining sitemap routes are weighted by prefix and sampled
 *   using a deterministic seed (CI_PIPELINE_ID in CI, fixed locally).
 */

// ---------------------------------------------------------------------------
// Config
// ---------------------------------------------------------------------------

/** Routes that are always tested regardless of sampling. */
export const CORE_ROUTES = [
	'/',
	'/guides/getting-started',
	'/auth/callback',
	'/servers/',
];

/** Prefix → weight.  0 = exclude entirely. */
const PREFIX_WEIGHTS: [string, number][] = [
	['/docs/', 5],
	['/guides/', 5],
	['/blog/', 2],
	['/legal/', 1],
	['/api/', 0],
	['/auth/', 0],
];

const DEFAULT_WEIGHT = 1;

/** Listings come from ballot, which the suite does not run: it answers 503. */
const UNFOLLOWED_SITEMAPS = ['/sitemap-listings.xml'];

/** How many non-core routes to sample. */
const DEFAULT_SAMPLE_SIZE = 10;

// ---------------------------------------------------------------------------
// Seeded PRNG  (mulberry32)
// ---------------------------------------------------------------------------

function mulberry32(seed: number): () => number {
	return () => {
		seed |= 0;
		seed = (seed + 0x6d2b79f5) | 0;
		let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
		t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
	};
}

function getSeed(): number {
	const pipelineId = process.env['CI_PIPELINE_ID'];
	return pipelineId ? parseInt(pipelineId, 10) : 42;
}

// ---------------------------------------------------------------------------
// Sitemap fetching
// ---------------------------------------------------------------------------

/**
 * Fetch sitemap-index.xml, resolve child sitemaps, extract all <loc> paths.
 * Returns de-duped relative paths (e.g. "/docs/getting-started").
 */
export async function fetchSitemapRoutes(baseURL: string): Promise<string[]> {
	const indexURL = `${baseURL}/sitemap-index.xml`;
	const sitemapUrls = extractLocs(await fetchText(indexURL));

	const allLocs: string[] = [];
	for (const url of sitemapUrls) {
		// Rewrite absolute sitemap URL to hit the local server
		const path = new URL(url).pathname;
		if (UNFOLLOWED_SITEMAPS.includes(path)) continue;
		const body = await fetchText(`${baseURL}${path}`);
		allLocs.push(...extractLocs(body));
	}
	if (!allLocs.length) throw new Error(`${indexURL} names no pages`);

	// Convert absolute URLs to relative paths, de-dup
	const seen = new Set<string>();
	const routes: string[] = [];
	for (const loc of allLocs) {
		let path: string;
		try {
			path = new URL(loc).pathname;
		} catch {
			path = loc;
		}
		const normalised = normalise(path);
		if (!seen.has(normalised)) {
			seen.add(normalised);
			routes.push(normalised);
		}
	}
	return routes;
}

/** Strips a trailing slash, keeping "/" as-is. */
function normalise(path: string): string {
	return path === '/' ? '/' : path.replace(/\/+$/, '');
}

function extractLocs(xml: string): string[] {
	const matches: string[] = [];
	const re = /<loc>(.*?)<\/loc>/g;
	let m: RegExpExecArray | null;
	while ((m = re.exec(xml)) !== null) {
		matches.push(m[1]);
	}
	return matches;
}

async function fetchText(url: string): Promise<string> {
	const res = await fetch(url).catch((cause) => {
		throw new Error(`${url} could not be fetched`, { cause });
	});
	if (!res.ok) throw new Error(`${url} → ${res.status}`);
	return res.text();
}

// ---------------------------------------------------------------------------
// Weighted sampling  (Efraimidis-Spirakis)
// ---------------------------------------------------------------------------

function weightForRoute(route: string): number {
	for (const [prefix, w] of PREFIX_WEIGHTS) {
		if (route.startsWith(prefix)) return w;
	}
	return DEFAULT_WEIGHT;
}

function weightedSample(
	candidates: string[],
	k: number,
	rng: () => number,
): string[] {
	const keyed = candidates
		.map((route) => ({ route, weight: weightForRoute(route) }))
		.filter((x) => x.weight > 0)
		.map((x) => ({ route: x.route, key: Math.pow(rng(), 1 / x.weight) }));

	keyed.sort((a, b) => b.key - a.key);
	return keyed.slice(0, k).map((x) => x.route);
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/**
 * Returns the final set of routes to smoke-test:
 *   core (always)  ∪  weightedSample(remaining, N, seed)
 */
export async function sampleRoutes(
	baseURL: string,
	sampleSize = DEFAULT_SAMPLE_SIZE,
): Promise<{
	core: string[];
	sampled: string[];
	all: string[];
	seed: number;
}> {
	const seed = getSeed();
	console.log(`route sample seed: CI_PIPELINE_ID=${seed}`);

	const sitemapRoutes = await fetchSitemapRoutes(baseURL);
	const coreSet = new Set(CORE_ROUTES.map(normalise));

	// Only keep core routes that actually exist in the sitemap
	const core = CORE_ROUTES.filter((r) =>
		sitemapRoutes.includes(normalise(r)),
	);

	// Candidates = sitemap routes minus core
	const candidates = sitemapRoutes.filter((r) => !coreSet.has(r));

	const rng = mulberry32(seed);
	const k = Math.min(sampleSize, candidates.length);
	const sampled = weightedSample(candidates, k, rng);

	const allSet = new Set([...core, ...sampled]);
	return { core, sampled, all: [...allSet], seed };
}
