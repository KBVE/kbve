import { droid } from '@kbve/droid';
import { setAuthTokenGetter } from '@web/api/client';
import { accessToken, initAuth } from '@web/lib/session';
import { workerURLs } from '@web/lib/workers';

let started = false;

export async function signedIn(): Promise<boolean> {
	bootSession();
	return (await accessToken()) !== null;
}

export function bootSession(): void {
	if (started) return;
	started = true;
	setAuthTokenGetter(accessToken);
	void droid({ workerURLs }).catch((e) =>
		console.warn('[jobboard] droid failed to start', e),
	);
	void initAuth().catch((e) =>
		console.warn('[jobboard] auth failed to start', e),
	);
}
