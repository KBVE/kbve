import { finder, setRows, setText } from '../dashboard/binder';
import { GigListSchema, JOBS_URL, gigCardHtml, type Gig } from './gigsView';

export const GIGS_SHOWN = 6;

async function openGigs(): Promise<Gig[]> {
	const res = await fetch(`${JOBS_URL}/api/gigs?limit=${GIGS_SHOWN}`, { signal: AbortSignal.timeout(15_000) });
	if (!res.ok) throw new Error(`HTTP ${res.status}`);
	return GigListSchema.parse(await res.json()).gigs;
}

/** The open gigs of the job board; the row keeps its height whatever it answers. */
export function bindMarketGigs(root: HTMLElement, load: () => Promise<Gig[]> = openGigs): () => void {
	const $ = finder(root);
	const list = $<HTMLElement>('[data-gigs-list]');
	const note = $<HTMLElement>('[data-gigs-note]');
	const retry = $<HTMLButtonElement>('[data-gigs-retry]');
	let disposed = false;

	const paint = (gigs: Gig[], text: string, failed: boolean) => {
		if (list) {
			setRows(list, gigs.map(gigCardHtml).join(''));
			list.hidden = !gigs.length;
		}
		setText($('[data-gigs-text]'), text);
		if (note) note.hidden = gigs.length > 0;
		if (retry) retry.hidden = !failed;
	};

	const read = async () => {
		paint([], 'Loading open gigs…', false);
		try {
			const gigs = await load();
			if (!disposed) paint(gigs.slice(0, GIGS_SHOWN), 'No open gigs right now. New ones show here as soon as they are posted.', false);
		} catch {
			if (!disposed) paint([], 'The gigs could not be loaded.', true);
		}
	};

	const onRetry = () => void read();
	retry?.addEventListener('click', onRetry);
	void read();
	return () => {
		disposed = true;
		retry?.removeEventListener('click', onRetry);
	};
}
