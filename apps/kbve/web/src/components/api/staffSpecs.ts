export interface Source {
	url: string;
	slug?: string;
	title: string;
	default?: boolean;
	/** Served behind the staff proxy, so it is fetched with the session. */
	staff?: boolean;
	/** Where "Try it" sends requests, when the spec's own servers are not it. */
	server?: string;
}

export interface LoadedSource {
	slug?: string;
	title: string;
	default?: boolean;
	content: Record<string, unknown>;
}

const TIMEOUT_MS = 15_000;

/** The specs this session may read; one it may not, or that fails, is left out. */
export async function loadSpecs(
	sources: readonly Source[],
	token: string | null,
	base: string,
	get: typeof fetch = fetch,
): Promise<LoadedSource[]> {
	const loaded = await Promise.all(
		sources.map(async (s) => {
			try {
				const res = await get(`${base}${s.url}`, {
					headers: token ? { Authorization: `Bearer ${token}` } : {},
					signal: AbortSignal.timeout(TIMEOUT_MS),
				});
				if (!res.ok) return null;
				const spec = (await res.json()) as Record<string, unknown>;
				return {
					slug: s.slug,
					title: s.title,
					...(s.default ? { default: true } : {}),
					content: s.server
						? { ...spec, servers: [{ url: `${base}${s.server}` }] }
						: spec,
				};
			} catch {
				return null;
			}
		}),
	);
	return loaded.filter((s) => s !== null);
}

export function staffNote(
	asked: readonly Source[],
	got: readonly LoadedSource[] | null,
): string {
	if (!asked.length) return '';
	if (!got)
		return `Sign in with a staff account for ${asked.map((s) => s.title).join(' and ')}.`;
	const missing = asked.filter((s) => !got.some((g) => g.title === s.title));
	return missing.length
		? `Not available to this account, or not answering: ${missing.map((s) => s.title).join(', ')}.`
		: '';
}
