// Registers kbve.com as the host for <AstroChatRoom />.
//
// The room needs two things this site owns: droid's SharedWorker carrying the
// ws-worker, and a Supabase AuthBridge holding the session. Both are built
// from Vite `?worker&url` imports and this site's project keys, so neither can
// be resolved from inside @kbve/astro.

import { AuthBridge } from '@kbve/astro';
import { registerChatHost } from '@kbve/astro/components/chat';
import { droid, swRecovery } from '@kbve/droid';
import { SUPABASE_ANON_KEY, SUPABASE_URL, initSupa } from './supa';
import { workerURLs } from './chat-workers';

export const authBridge = new AuthBridge(SUPABASE_URL, SUPABASE_ANON_KEY);

let _boot: Promise<void> | null = null;

// initSupa() is the site's own gateway boot and is already memoized; calling it
// here parallel with droid means the chat page does not serialize the two.
function bootChat(): Promise<void> {
	if (_boot) return _boot;

	_boot = (async () => {
		await swRecovery({ allowedScripts: [], reloadOnCleanup: true });

		const [droidResult] = await Promise.all([
			droid({ workerURLs, initTimeout: 15_000 }),
			initSupa(),
		]);

		if (!droidResult.initialized) {
			throw new Error('Droid worker initialization failed');
		}
	})().catch((e) => {
		_boot = null;
		throw e;
	});

	return _boot;
}

registerChatHost({
	boot: bootChat,
	authBridge,
});
