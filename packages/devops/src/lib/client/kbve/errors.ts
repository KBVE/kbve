export class KbveApiError extends Error {
	readonly status: number;
	readonly body: unknown;

	constructor(message: string, status: number, body: unknown) {
		super(message);
		this.name = 'KbveApiError';
		this.status = status;
		this.body = body;
	}
}

export function extractErrorMessage(value: unknown): string {
	if (value == null) return 'Unknown error';

	if (typeof value === 'string') return value;

	if (value instanceof Error) return value.message;

	if (typeof value === 'object') {
		const obj = value as Record<string, unknown>;
		if (typeof obj['error'] === 'string') return obj['error'];
		if (typeof obj['message'] === 'string') return obj['message'];
		if (typeof obj['statusText'] === 'string' && obj['statusText'])
			return obj['statusText'];
	}

	return String(value);
}

interface ApiResult<TData, TError> {
	data?: TData;
	error?: TError;
	response: Response;
}

export async function unwrap<TData, TError>(
	resultPromise: Promise<ApiResult<TData, TError>>,
): Promise<TData> {
	const result = await resultPromise;
	if (result.error !== undefined || !result.response.ok) {
		const message = extractErrorMessage(result.error ?? result.response);
		throw new KbveApiError(
			message,
			result.response?.status ?? 0,
			result.error,
		);
	}
	return result.data as TData;
}
