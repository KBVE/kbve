// supabase-js hands back PostgrestError as a plain object, not an Error, so
// String() of it reached the page as "[object Object]" with its code gone.
export function describeError(err: unknown): { error: string; code?: string } {
	if (err && typeof err === 'object') {
		const e = err as { message?: unknown; code?: unknown };
		const message =
			typeof e.message === 'string' && e.message ? e.message : '';
		const code = typeof e.code === 'string' && e.code ? e.code : undefined;
		if (message || code)
			return { error: message || `Request failed (${code})`, ...(code ? { code } : {}) };
	}
	return { error: err instanceof Error ? err.message : String(err) };
}
