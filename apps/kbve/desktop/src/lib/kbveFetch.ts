import type { DashGet, MetricsGet } from '@kbve/dash';
import { commands, type KbveAnswer, type Result } from '@/bindings';
import { access, freshAccess, useAuthStore } from '@/stores/auth';
import { WaitingError } from './waiting';

const ORIGIN = 'https://kbve.com';

function pathOf(input: RequestInfo | URL): string {
	const raw =
		typeof input === 'string'
			? input
			: input instanceof URL
				? input.href
				: input.url;
	return raw.startsWith(`${ORIGIN}/`) ? raw.slice(ORIGIN.length) : raw;
}

/** Null when the native side held no usable token, so nothing was sent. */
async function answered(
	asked: Promise<Result<KbveAnswer, string>>,
): Promise<Response | null> {
	const result = await asked;
	if (result.status === 'error')
		throw useAuthStore.getState().waiting
			? new WaitingError()
			: new Error(result.error);
	if (result.data.kind === 'waiting') return null;
	return new Response(result.data.body, { status: result.data.status });
}

/**
 * Asks with the session's token; once more after a refresh on 401.
 * Throws a WaitingError instead of sending a token that has run out.
 */
async function signedIn(
	ask: () => Promise<Result<KbveAnswer, string>>,
): Promise<Response> {
	const { kind } = await access();
	if (kind === 'waiting') throw new WaitingError();
	if (kind === 'out') throw new Error('Sign in first');
	const first = await answered(ask());
	if (first && first.status !== 401) return first;
	const answer = (await freshAccess(true)) ? await answered(ask()) : first;
	if (!answer || useAuthStore.getState().waiting) throw new WaitingError();
	return answer;
}

/** kbve.com through the Rust backend. */
export const kbveFetch = (
	input: RequestInfo | URL,
	init?: RequestInit,
): Promise<Response> => {
	const path = pathOf(input);
	return signedIn(() =>
		commands.kbveRequest(
			init?.method ?? 'GET',
			path,
			typeof init?.body === 'string' ? init.body : null,
			new Headers(init?.headers).get('Content-Type'),
		),
	);
};

export const dashGet: DashGet = (path, init) => kbveFetch(path, init);

/** metrics.kbve.com through the Rust backend, which allows the Frontend health card's two reads. */
export const metricsGet: MetricsGet = (path) =>
	signedIn(() => commands.metricsRead(path));

/** kbve.com's public weekly feeds through the Rust backend, which allows two and sends no token. */
export const feedGet: DashGet = async (path) => {
	const answer = await answered(commands.feedRead(path));
	if (!answer) throw new WaitingError();
	return answer;
};
