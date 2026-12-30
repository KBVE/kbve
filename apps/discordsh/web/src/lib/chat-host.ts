// Registers discord.sh as the host for <AstroChatRoom />: the same room, the
// same #general and the same Discord relay as kbve.com/chat, booted from this
// site's own droid workers and session.

import { registerChatHost } from '@kbve/astro/components/chat';
import { withDeadline } from '@kbve/astro/auth/deadline';
import { droid, swRecovery } from '@kbve/droid';
import { authBridge, initSupa } from './supa';
import { workerURLs } from './workers';

let _boot: Promise<void> | null = null;

function bootChat(): Promise<void> {
	if (_boot) return _boot;

	_boot = (async () => {
		// The caches belong to /sw.js, which retires its own; clearing them here
		// would refill, clear and reload forever.
		// Cleanup is a courtesy: a browser that never answers must not hold the room.
		await withDeadline(
			swRecovery({
				allowedScripts: ['/sw.js'],
				clearCaches: false,
				reloadOnCleanup: true,
			}),
		).catch((err) => console.warn('[chat] sw cleanup skipped:', err));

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
