import { addToast } from '@kbve/droid';
import { reasonOf, ticketed } from './vmService';

/** The tab opens on the click, as a popup blocker stops one opened after the
 *  wait for a ticket. 'noopener' would return no tab, so its opener is cut here. */
export async function openKasm(
	name: string,
	token: () => Promise<string | null>,
): Promise<void> {
	const tab = window.open('', '_blank');
	if (!tab) {
		addToast({
			id: `kasm-blocked-${Date.now()}`,
			message: 'Your browser blocked the new tab. Allow pop-ups for this site and try again.',
			severity: 'error',
			duration: 8000,
		});
		return;
	}
	tab.opener = null;
	const page = tab.document;
	// Throws once the user has taken the tab to another origin.
	const ours = () => {
		try {
			return !tab.closed && tab.document === page;
		} catch {
			return false;
		}
	};
	const say = (text: string) => {
		if (ours()) page.body.textContent = text;
	};
	page.title = name;
	say(`Opening ${name}…`);
	try {
		const t = await token();
		if (!t) throw new Error('your session could not be read');
		const url = await ticketed(t, '/dashboard/kasm/launch');
		if (ours()) tab.location.replace(new URL(url, location.href).href);
	} catch (e) {
		say(`Could not open ${name}: ${reasonOf(e)}. Close this tab and try again.`);
	}
}
