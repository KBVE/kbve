import { useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { commands } from '@/bindings';
import { freshAccess } from '@/stores/auth';

/**
 * Refreshes the session when the alert watch in Rust asks: only this side
 * refreshes, and a suspended page runs just a few seconds per event.
 */
export function refreshForAlerts(): () => void {
	const listening = listen<boolean>('alerts://refresh-session', async (e) => {
		await freshAccess(e.payload);
		await commands.alertsRefreshDone();
	});
	return () => void listening.then((off) => off());
}

/** Whether the watch would notice a new alert; null until it has said. */
export function useAlertsWatched(): boolean | null {
	const [watched, setWatched] = useState<boolean | null>(null);
	useEffect(() => {
		let heard = false;
		const listening = listen<boolean>('alerts://watched', (e) => {
			heard = true;
			setWatched(e.payload);
		});
		void listening
			.then(() => commands.alertsWatched())
			.then((now) => {
				if (!heard) setWatched(now);
			});
		return () => void listening.then((off) => off());
	}, []);
	return watched;
}
