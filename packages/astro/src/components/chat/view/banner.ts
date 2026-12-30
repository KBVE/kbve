import { $authState, $authToken, $bootError, $swReady } from '../auth';
import { $connectionStatus, $disconnect, reconnect } from '../service';
import { q, show, text, watch } from '../lib/dom';

export function mountBanner(root: HTMLElement, wsUrl: string): void {
	const banner = q(root, 'banner');
	const label = q(root, 'banner-text');
	const btn = q<HTMLButtonElement>(root, 'banner-btn');

	const stalled = () => !!$bootError.get() && !$swReady.get();
	const redial = () => {
		if ($swReady.get()) void reconnect(wsUrl);
	};
	btn.addEventListener('click', () => {
		if (stalled()) window.location.reload();
		else redial();
	});

	watch(
		[$connectionStatus, $disconnect, $authState, $authToken, $swReady, $bootError],
		() => {
			const status = $connectionStatus.get();
			const info = $disconnect.get();
			if ($authState.get() === 'auth' && stalled()) {
				show(banner, true);
				banner.className = 'kbve-chat__banner kbve-chat__banner--error';
				text(
					label,
					'Chat could not start. Close other tabs of this site, then reload.',
				);
				text(btn, 'Reload');
				show(btn, true);
				btn.disabled = false;
				return;
			}
			// Only after a connection was lost: the first connect is shown by the
			// composer's placeholder, not a bar that would push the room up.
			const visible =
				$authState.get() === 'auth' && status !== 'connected' && !!info;
			show(banner, visible);
			if (!visible) return;
			if (status === 'connecting') {
				banner.className = 'kbve-chat__banner kbve-chat__banner--pending';
				text(label, 'Reconnecting…');
				show(btn, false);
				return;
			}
			banner.className = `kbve-chat__banner kbve-chat__banner--${info!.kind === 'idle' ? 'idle' : 'error'}`;
			text(
				label,
				info!.kind === 'idle'
					? 'You were disconnected for inactivity.'
					: info!.kind === 'failed'
						? "Couldn't reconnect after several tries."
						: 'Connection lost.',
			);
			show(btn, true);
			btn.disabled = !$swReady.get() || !$authToken.get();
		},
	);

	// Coming back to the tab is the signal the reader is no longer idle. The
	// worker does not retry an idle close itself: it cannot tell whether
	// anyone is still watching.
	const onVisible = () => {
		if (document.visibilityState !== 'visible') return;
		const gaveUp =
			$connectionStatus.get() === 'error' &&
			$disconnect.get()?.kind === 'failed';
		if ($connectionStatus.get() === 'idle' || gaveUp) redial();
	};
	document.addEventListener('visibilitychange', onVisible);
	window.addEventListener('focus', onVisible);
	window.addEventListener('online', onVisible);
}
