export class ApiError extends Error {
	status: number;
	code?: string;
	body?: unknown;
	constructor(message: string, status: number, code?: string, body?: unknown) {
		super(message);
		this.name = 'ApiError';
		this.status = status;
		this.code = code;
		this.body = body;
	}
}

async function parseApiError(res: Response): Promise<ApiError> {
	let detail = '';
	let code: string | undefined;
	let body: unknown;
	try {
		const txt = await res.text();
		try {
			const parsed = JSON.parse(txt) as {
				message?: string;
				error?: string;
				detail?: string;
			};
			detail = parsed.message || parsed.error || parsed.detail || txt;
			code = parsed.error;
			body = parsed;
		} catch {
			detail = txt;
		}
	} catch {
	}
	return new ApiError(detail || res.statusText, res.status, code, body);
}

export interface ApiFetchOptions extends RequestInit {
	token?: string | null;
	apiBase?: string;
}

export async function apiFetch<T>(
	path: string,
	opts: ApiFetchOptions = {},
): Promise<T> {
	const { token, apiBase = '', ...init } = opts;
	const headers = new Headers(init.headers);
	if (token) headers.set('Authorization', `Bearer ${token}`);
	if (!headers.has('Accept')) headers.set('Accept', 'application/json');
	if (init.body && !headers.has('Content-Type')) {
		headers.set('Content-Type', 'application/json');
	}
	const res = await fetch(`${apiBase}${path}`, { ...init, headers });
	if (!res.ok) throw await parseApiError(res);
	if (res.status === 204) return undefined as T;
	return (await res.json()) as T;
}
