import type { ReadableAtom } from 'nanostores';
import { $staffAccount, viewingAsMember } from '@kbve/droid/state/auth';
import { feedAgeText } from '@kbve/dash';
import { listen, scheduler, setHtml } from './binder';
import { homeService } from './homeService';
import {
	AUTO_REFRESH_MS,
	shouldAutoRefresh,
	statusColor,
	statusLabel,
	updatedLabel,
	type ServiceStatus,
} from './homeStatus';
import {
	BANNER_SERVICES,
	CARDS,
	cardView,
	patchBody,
	overallStatus,
	statusChipHtml,
	type CardId,
} from './homeCards';

// The dashboard home is HTML written at build time (AstroDashboardHome). These
// binders only patch values and status chrome into that markup, so the first
// paint is the final layout and nothing is replaced or removed.

const SOURCES: Record<
	CardId,
	{ data: ReadableAtom<unknown>; status: ReadableAtom<ServiceStatus> }
> = {
	grafana: { data: homeService.$grafana, status: homeService.$grafanaStatus },
	argo: { data: homeService.$argo, status: homeService.$argoStatus },
	gameops: { data: homeService.$gameOps, status: homeService.$gameOpsStatus },
	vm: { data: homeService.$vm, status: homeService.$vmStatus },
	forgejo: { data: homeService.$forgejo, status: homeService.$forgejoStatus },
	edge: { data: homeService.$edge, status: homeService.$edgeStatus },
	clickhouse: {
		data: homeService.$clickhouse,
		status: homeService.$clickhouseStatus,
	},
	telemetry: {
		data: homeService.$telemetry,
		status: homeService.$telemetryStatus,
	},
	security: {
		data: homeService.$security,
		status: homeService.$securityStatus,
	},
	kanban: { data: homeService.$kanban, status: homeService.$kanbanStatus },
	report: { data: homeService.$report, status: homeService.$reportStatus },
	releases: {
		data: homeService.$releases,
		status: homeService.$releasesStatus,
	},
	deps: { data: homeService.$deps, status: homeService.$depsStatus },
	graph: { data: homeService.$graph, status: homeService.$graphStatus },
};

function setDot(dot: HTMLElement, status: ServiceStatus): void {
	dot.className = `svc-dot${status === 'ok' ? ' svc-dot--ok' : ''}`;
	// Colour alone cannot carry state (WCAG 1.4.1): data-status picks a shape in
	// CSS and aria-label names it for screen readers.
	dot.dataset.status = status;
	dot.setAttribute('role', 'img');
	dot.setAttribute('aria-label', statusLabel(status));
	dot.style.setProperty('--svc-dot', statusColor(status));
}

export function bindServiceCards(root: HTMLElement): () => void {
	const failed = new Set<CardId>();
	const paint = () => {
		const staff = homeService.$isStaff.get();
		// The head script reserved staff frames from a stored session; once auth
		// has settled without staff, the reservation is withdrawn.
		if (!staff && homeService.$staffSettled.get())
			document.documentElement.removeAttribute('data-staff-hint');
		for (const card of CARDS) {
			const el = root.querySelector<HTMLElement>(
				`[data-card="${card.id}"]`,
			);
			if (!el) continue;
			el.hidden = !!card.staff && !staff;

			const src = SOURCES[card.id];
			const status = src.status.get();
			el.classList.toggle('svc-card--degraded', status !== 'ok');

			const dot = el.querySelector<HTMLElement>('[data-svc-dot]');
			if (dot) setDot(dot, status);

			const metrics = el.querySelector('[data-svc-metrics]');
			if (el.hidden) failed.delete(card.id);
			else if (status !== 'loading') {
				if (src.data.get() == null) failed.add(card.id);
				else failed.delete(card.id);
			}
			// A retry after a failure keeps its dashes: zeros would claim a count.
			const body = status === 'loading' && failed.has(card.id) ? 'unavailable' : status;
			if (metrics) patchBody(metrics, cardView(card, body, src.data.get()));

			const chip = el.querySelector<HTMLElement>('[data-svc-status]');
			if (chip) {
				chip.style.setProperty('--svc-status', statusColor(status));
				const at = (src.data.get() as { generated_at?: unknown } | null)?.generated_at;
				setHtml(
					chip,
					statusChipHtml(status, typeof at === 'string' ? feedAgeText(at, Date.now()) : null),
				);
			}
		}
	};

	const schedule = scheduler(paint);
	const unlisten = listen(
		[
			homeService.$isStaff,
			homeService.$authState,
			homeService.$staffSettled,
			...CARDS.flatMap((c) => [SOURCES[c.id].data, SOURCES[c.id].status]),
		],
		schedule,
	);
	paint();
	return unlisten;
}

export function bindStatusBanner(
	root: HTMLElement,
	heading: { title: HTMLElement | null; subtitle: HTMLElement | null },
): () => void {
	const dot = root.querySelector<HTMLElement>('[data-hsb-dot]');
	const label = root.querySelector<HTMLElement>('[data-hsb-label]');
	const time = root.querySelector<HTMLElement>('[data-hsb-time]');
	const timeText = root.querySelector<HTMLElement>('[data-hsb-time-text]');
	const button = root.querySelector<HTMLButtonElement>('[data-hsb-refresh]');
	const spinner = button?.querySelector('svg');

	const paint = () => {
		const staff = homeService.$isStaff.get();
		const flags = {
			anyLoading: homeService.$anyLoading.get(),
			allOk: homeService.$allOk.get(),
			anyError: homeService.$anyError.get(),
		};
		const overall = overallStatus(flags);
		root.style.setProperty('--hsb-overall', overall.color);
		dot?.classList.toggle('hsb__overall-dot--ok', flags.allOk);
		if (label) label.textContent = overall.label;

		for (const s of BANNER_SERVICES) {
			const el = root.querySelector<HTMLElement>(
				`[data-hsb-service="${s.id}"]`,
			);
			if (!el) continue;
			el.hidden = !!s.staff && !staff;
			const d = el.querySelector<HTMLElement>('[data-svc-dot]');
			if (d) setDot(d, SOURCES[s.id].status.get());
		}

		const last = homeService.$lastUpdated.get();
		time?.toggleAttribute('data-empty', !last);
		if (last && timeText) {
			const label = updatedLabel(
				last,
				homeService.$cachedAt.get(),
				new Date(),
			);
			timeText.textContent = label;
			time?.setAttribute(
				'title',
				homeService.$cachedAt.get() === null
					? 'All figures fetched at this time'
					: 'Some figures were served from a local cache; Refresh forces a fresh fetch',
			);
		}

		const loading = homeService.$loading.get();
		if (button) button.disabled = loading;
		spinner?.classList.toggle('svc-spin', loading);

		if (staff) {
			if (heading.title) heading.title.textContent = 'Infrastructure Dashboard';
			if (heading.subtitle)
				heading.subtitle.textContent =
					'Real-time cluster monitoring, deployment status, and service health';
		}
	};

	const onRefresh = () => {
		void homeService.fetchAll({ force: true });
	};
	button?.addEventListener('click', onRefresh);

	// Public feeds need no auth, so they start now instead of after the
	// gateway boot; only the staff delta waits for a token and the flag.
	let fetchedFor = '';
	const maybeFetchStaff = () => {
		const auth = homeService.$authState.get();
		if (auth === 'loading') {
			fetchedFor = '';
			return;
		}
		const key = `${auth}:${homeService.$isStaff.get()}`;
		if (key === fetchedFor) return;
		fetchedFor = key;
		void homeService.fetchStaff();
	};

	const schedule = scheduler(paint);
	const atoms: ReadableAtom<unknown>[] = [
		homeService.$isStaff,
		homeService.$allOk,
		homeService.$anyError,
		homeService.$anyLoading,
		homeService.$lastUpdated,
		homeService.$cachedAt,
		homeService.$loading,
		...BANNER_SERVICES.map((s) => SOURCES[s.id].status),
	];
	const unlisten = [
		listen(atoms, schedule),
		listen([homeService.$authState, homeService.$isStaff], maybeFetchStaff),
	];
	paint();
	void homeService.fetchPublic();
	maybeFetchStaff();

	// A hidden tab does not poll; coming back catches up at once if it is due.
	const tick = () => {
		const last = homeService.$lastUpdated.get();
		if (
			shouldAutoRefresh({
				lastUpdated: last ? last.getTime() : null,
				now: Date.now(),
				visible: document.visibilityState === 'visible',
				loading: homeService.$loading.get(),
			})
		)
			void homeService.fetchAll();
	};
	const timer = setInterval(tick, AUTO_REFRESH_MS / 5);
	document.addEventListener('visibilitychange', tick);

	return () => {
		clearInterval(timer);
		document.removeEventListener('visibilitychange', tick);
		button?.removeEventListener('click', onRefresh);
		unlisten.forEach((u) => u());
	};
}

/** Staff have the infrastructure rows first; this is everyone else's start. */
export function bindMine(root: HTMLElement): () => void {
	const paint = () => {
		const auth = homeService.$authState.get();
		if (auth === 'loading') return;
		const maybeStaff =
			!homeService.$staffSettled.get() &&
			document.documentElement.hasAttribute('data-staff-hint');
		root.hidden =
			auth !== 'authenticated' || homeService.$isStaff.get() || maybeStaff;
	};
	paint();
	return listen(
		[
			homeService.$authState,
			homeService.$isStaff,
			homeService.$staffSettled,
		],
		scheduler(paint),
	);
}

/** The way back is the bar in the header, which every page carries. */
export function bindViewAs(
	button: HTMLButtonElement,
	setViewAs: (as: 'member') => void,
): () => void {
	const paint = () => {
		button.hidden = viewingAsMember() || !$staffAccount.get();
	};
	const onClick = () => setViewAs('member');
	button.addEventListener('click', onClick);
	paint();
	const unlisten = $staffAccount.listen(paint);
	return () => {
		unlisten();
		button.removeEventListener('click', onClick);
	};
}

// The page's HTML shows and hides its own blocks from `data-auth`, so this
// only mirrors the auth state onto it; nothing is replaced or removed.
export function bindHomeAuth(root: HTMLElement): () => void {
	void homeService.initAuth();
	const paint = () =>
		root.setAttribute('data-auth', homeService.$authState.get());
	paint();
	return homeService.$authState.listen(paint);
}
