import { homeService } from './homeService';
import { icon } from './homeCards';
import { POLL_MS } from './chartTheme';
import { alertsStripView } from './homeStatus';
import { countTo, setFigure } from './countUp';
import {
	$alertsFiring,
	$alertsFiringStatus,
	$alertsRange,
	fetchAlertsFiring,
	severityColor,
	severityTextClass,
} from './alertsService';

const LEVELS = ['critical', 'warning', 'info'];

// The alerts come from the staff-only ClickHouse proxy, so the strip is hidden
// and never polls for anyone else; the home page is otherwise visible to
// anonymous visitors.
export function bindAlertsStrip(root: HTMLElement): () => void {
	const total = root.querySelector('[data-alerts-total]');
	const levels = root.querySelector('[data-alerts-levels]');
	const status = root.querySelector('[data-alerts-status]');

	let failed = false;
	const paint = () => {
		const firing = $alertsFiring.get();
		const state = $alertsFiringStatus.get();

		if (state !== 'loading') failed = state === 'error';
		const retrying = failed && state === 'loading';
		const view = alertsStripView(firing ? firing.length : null, retrying ? 'error' : state);
		if (view.count === null) setFigure(total, view.total);
		else countTo(total, view.count);

		const byLevel: Record<string, number> = {};
		(firing ?? []).forEach((a) => {
			const s = (a.severity || 'unknown').toLowerCase();
			byLevel[s] = (byLevel[s] ?? 0) + 1;
		});
		// Severities outside the named three (none, error, a typo in a rule) are
		// still alerts; counting them keeps the parts adding up to the total.
		const other = (firing?.length ?? 0) - LEVELS.reduce((n, s) => n + (byLevel[s] ?? 0), 0);
		if (levels)
			levels.innerHTML =
				LEVELS.filter((s) => byLevel[s] > 0)
					.map(
						(s) =>
							`<span class="hal__level ${severityTextClass(s)}"><span class="hal__level-dot" style="background: ${severityColor(s)}"></span><span class="hal__level-count">${byLevel[s]}</span><span class="hal__level-name">${s}</span></span>`,
					)
					.join('') +
				(other > 0
					? `<span class="hal__level"><span class="hal__level-count">${other}</span><span class="hal__level-name">other</span></span>`
					: '');

		if (status) {
			status.className = `hal__status${state === 'loading' ? ' hal__status--loading' : state === 'error' ? ' hal__status--error' : ''}`;
			status.innerHTML =
				state === 'loading'
					? icon('loader', 12, 'svc-spin')
					: state === 'error'
						? `${icon('error', 12)}<span>${view.message}</span>`
						: '';
		}
	};

	const unsubs = [$alertsFiring, $alertsFiringStatus].map((a) =>
		a.listen(paint),
	);
	paint();

	let timer: number | undefined;
	let polling = '';
	const sync = () => {
		const authed =
			homeService.$authState.get() === 'authenticated' &&
			homeService.$isStaff.get();
		root.hidden = !authed;
		const range = $alertsRange.get();
		const key = authed ? range : '';
		if (key === polling) return;
		polling = key;
		window.clearInterval(timer);
		timer = undefined;
		if (!authed) return;
		void fetchAlertsFiring(range);
		timer = window.setInterval(poll, POLL_MS);
	};
	const poll = () => {
		if (polling && document.visibilityState === 'visible') void fetchAlertsFiring($alertsRange.get());
	};
	document.addEventListener('visibilitychange', poll);
	unsubs.push(homeService.$authState.listen(sync));
	unsubs.push(homeService.$isStaff.listen(sync));
	unsubs.push($alertsRange.listen(sync));
	sync();

	return () => {
		unsubs.forEach((u) => u());
		window.clearInterval(timer);
		document.removeEventListener('visibilitychange', poll);
	};
}
