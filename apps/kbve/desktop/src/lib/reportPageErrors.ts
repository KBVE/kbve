import { commands } from '../bindings';

type Send = (kind: string, message: string, stack: string) => Promise<unknown>;

/** Hands every error nothing caught to the backend, which keeps its code places and drops its words. */
export function reportPageErrors(
	send: Send = commands.reportPageError,
	win: Window = window,
): () => void {
	const report = (error: unknown, place = '') => {
		const known = error instanceof Error;
		void send(
			known ? error.name : 'Error',
			known ? error.message : '',
			(known && error.stack) || place,
		).catch(() => {});
	};
	const onError = (e: ErrorEvent) =>
		report(e.error, `${e.filename}:${e.lineno}:${e.colno}`);
	const onRejection = (e: PromiseRejectionEvent) => report(e.reason);
	win.addEventListener('error', onError);
	win.addEventListener('unhandledrejection', onRejection);
	return () => {
		win.removeEventListener('error', onError);
		win.removeEventListener('unhandledrejection', onRejection);
	};
}
