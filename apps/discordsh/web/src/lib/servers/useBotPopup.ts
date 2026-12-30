import { useCallback, useEffect, useRef, useState } from 'react';
import { botPresent } from './discordshEdge';

const POLL_MS = 2000;
/** Long enough to pick a guild and pass a captcha; past it, the visitor checks by hand. */
const GIVE_UP_MS = 3 * 60_000;

export type BotPopupState = 'idle' | 'waiting' | 'arrived' | 'timeout';

/**
 * Adds our bot in a popup and watches for it from here, so the form the
 * visitor has half filled in never unloads. `closed` is not trusted to end
 * the watch: Discord's opener policy can sever the handle, which then reads
 * as closed while the window is still open. Focus coming back is a hint to
 * look again rather than a signal that it is done.
 */
export function useBotPopup(guildId: string, initiallyPresent: boolean) {
	const [state, setState] = useState<BotPopupState>(
		initiallyPresent ? 'arrived' : 'idle',
	);
	const timer = useRef<number | null>(null);
	const started = useRef(0);
	const popup = useRef<Window | null>(null);
	// Already in the guild and short of a permission: presence says nothing
	// about the re-add, and polling it would shut the popup mid-consent.
	const regrant = useRef(false);

	const stop = useCallback(() => {
		if (timer.current !== null) window.clearInterval(timer.current);
		timer.current = null;
	}, []);

	const check = useCallback(async () => {
		const present = regrant.current || (await botPresent(guildId));
		if (present) {
			regrant.current = false;
			stop();
			setState('arrived');
			try {
				popup.current?.close();
			} catch {
				// A severed handle cannot close it; the visitor can.
			}
			return true;
		}
		if (
			timer.current !== null &&
			Date.now() - started.current > GIVE_UP_MS
		) {
			stop();
			setState('timeout');
		}
		return false;
	}, [guildId, stop]);

	const open = useCallback(
		(url: string) => {
			const w = 500;
			const h = 780;
			const left =
				window.screenX + Math.max(0, (window.outerWidth - w) / 2);
			const top =
				window.screenY + Math.max(0, (window.outerHeight - h) / 2);
			popup.current = window.open(
				url,
				'dsh-add-bot',
				`popup,width=${w},height=${h},left=${left},top=${top}`,
			);
			// A blocked popup still gets the visitor there, in a tab.
			if (!popup.current) window.open(url, '_blank');
			stop();
			started.current = Date.now();
			setState('waiting');
			if (regrant.current) return;
			timer.current = window.setInterval(() => void check(), POLL_MS);
		},
		[check, stop],
	);

	useEffect(() => {
		const onFocus = () => {
			if (regrant.current) return;
			if (state === 'waiting' || state === 'timeout') void check();
		};
		window.addEventListener('focus', onFocus);
		return () => window.removeEventListener('focus', onFocus);
	}, [state, check]);

	useEffect(() => stop, [stop]);

	/** For when the bot turns out to be gone or powerless after all, e.g. on submit. */
	const lost = useCallback((stillPresent = false) => {
		regrant.current = stillPresent;
		setState('idle');
	}, []);

	return { state, open, check, lost };
}
