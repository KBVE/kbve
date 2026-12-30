import type { ReadableAtom } from 'nanostores';
import { listen, scheduler, setHtml } from './binder';
import { deploymentHistoryService as svc } from './deploymentHistoryService';
import { formatDate, rowsHtml } from './deploymentRender';
import { vmService } from './vmService';

// The frame (controls, stat tiles, table head) is HTML from
// AstroDeploymentHistory. This only fills values and toggles state on it.
export function bindDeploymentHistory(root: HTMLElement): () => void {
	const q = <T extends HTMLElement>(sel: string) =>
		root.querySelector<T>(sel);
	const controls = q('[data-dh-controls]');
	const liveOnly = q<HTMLInputElement>('[data-dh-live-only]');
	const refresh = q<HTMLButtonElement>('[data-dh-refresh]');
	const spinner = refresh?.querySelector('svg');
	const error = q('[data-dh-error]');
	const rows = q('[data-dh-rows]');
	const stat = (name: string) => q(`[data-dh-stat="${name}"]`);

	const paint = () => {
		const token = vmService.$accessToken.get();
		const loading = svc.$loading.get();
		const stats = svc.$stats.get();
		const err = svc.$error.get();

		// Signed out, the controls stay absent (their space is reserved by the
		// header's min-height) because a click could not do anything.
		if (controls) controls.hidden = !token;
		if (liveOnly) liveOnly.checked = svc.$liveOnly.get();
		if (refresh) refresh.disabled = loading;
		spinner?.classList.toggle('spin', loading);

		const set = (name: string, text: string) => {
			const el = stat(name);
			if (el && el.textContent !== text) el.textContent = text;
		};
		set('total', stats?.total_deployments?.toString() ?? '—');
		set('live', stats?.live_deployments?.toString() ?? '—');
		set(
			'credits',
			stats ? stats.total_credits_spent.toLocaleString() : '—',
		);
		set('latest', formatDate(stats?.latest_deployment_at ?? null));

		if (error) {
			error.hidden = !err;
			if (error.textContent !== (err ?? '')) error.textContent = err ?? '';
		}
		if (rows)
			setHtml(
				rows,
				rowsHtml(svc.$rows.get(), loading, {
					failed: !!err,
					liveOnly: svc.$liveOnly.get(),
				}),
			);
	};

	const doRefresh = () => {
		const token = vmService.$accessToken.get();
		if (token) void svc.refresh(token);
	};
	const onToggle = () => {
		if (!liveOnly) return;
		svc.$liveOnly.set(liveOnly.checked);
		doRefresh();
	};
	liveOnly?.addEventListener('change', onToggle);
	refresh?.addEventListener('click', doRefresh);

	const schedule = scheduler(paint);
	const atoms: ReadableAtom<unknown>[] = [
		vmService.$accessToken,
		svc.$loading,
		svc.$stats,
		svc.$error,
		svc.$rows,
		svc.$liveOnly,
	];
	const unlisten = [
		listen(atoms, schedule),
		// Loads on every token change, including the first one that arrives.
		listen([vmService.$accessToken], doRefresh),
	];
	paint();
	doRefresh();

	return () => {
		liveOnly?.removeEventListener('change', onToggle);
		refresh?.removeEventListener('click', doRefresh);
		unlisten.forEach((u) => u());
	};
}
