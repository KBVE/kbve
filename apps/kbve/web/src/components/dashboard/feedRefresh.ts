import type { SchedulePipeline } from '@kbve/proto/ci_registry-schema';
import { setText } from './binder';
import { listSchedules, runSchedule } from './schedulesService';
import { FEEDS, canRun, lastRun } from './schedulesView';
import { sessionToken } from './sessionFetch';
import { staffPermissions } from './staffPermissions';

// The card stays hidden for everyone but DASHBOARD_MANAGE staff; the proxy
// refuses the rest whatever this shows.
export function bindFeedRefresh(root: HTMLElement): () => void {
	let live = true;
	const status = root.querySelector('[data-refresh-status]');
	const button = root.querySelector<HTMLButtonElement>('[data-refresh-run]');
	const link = root.querySelector<HTMLAnchorElement>('[data-refresh-link]');
	if (!button || !link) return () => {};

	const pointAt = (href: string) => {
		link.href = href;
		link.hidden = false;
	};
	const show = (p: SchedulePipeline | undefined) => {
		const r = lastRun(p);
		setText(status, r.text);
		button.disabled = r.busy;
		if (p?.web_url) pointAt(p.web_url);
	};

	void (async () => {
		const token = canRun(await staffPermissions()) ? await sessionToken() : null;
		if (!live || !token) return;
		root.hidden = false;
		try {
			const list = await listSchedules(token);
			if (live) show(list.schedules?.find((s) => s.name === FEEDS)?.last_pipeline);
		} catch (e) {
			setText(status, (e as Error).message);
		}
	})();

	const run = async () => {
		button.disabled = true;
		setText(status, 'Starting…');
		try {
			const token = await sessionToken();
			if (!token) throw new Error('Could not read your session');
			const r = await runSchedule(token, FEEDS);
			if (!live) return;
			if (r.pipeline) show(r.pipeline);
			else {
				setText(status, 'Started; GitLab has not named the pipeline yet');
				pointAt(r.pipelines_url);
			}
		} catch (e) {
			setText(status, (e as Error).message);
			button.disabled = false;
		}
	};
	button.addEventListener('click', run);
	return () => {
		live = false;
		button.removeEventListener('click', run);
	};
}
