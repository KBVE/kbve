type Cleanup = () => void;
type PageSource = 'initial' | 'astro-swap' | 'bfcache';

const safeRun = (fn: () => void): void => {
	try {
		fn();
	} catch {}
};

type DroidEventBus = {
	emit: (
		event: 'page-mount' | 'page-swap' | 'page-hide',
		payload: { timestamp: number; url: string; source: PageSource },
	) => void;
};
const getBus = (): DroidEventBus | null =>
	(globalThis as { __kbveDroidEvents?: DroidEventBus }).__kbveDroidEvents ??
	null;

const emitLifecycle = (
	event: 'page-mount' | 'page-swap' | 'page-hide',
	source: PageSource,
): void => {
	if (typeof window === 'undefined') return;
	const payload = {
		timestamp: Date.now(),
		url: window.location.href,
		source,
	};
	getBus()?.emit(event, payload);
	window.dispatchEvent(new CustomEvent(event, { detail: payload }));
};

export const onSwap = (cleanup: Cleanup): void => {
	let fired = false;
	const fire = () => {
		if (fired) return;
		fired = true;
		safeRun(cleanup);
	};
	document.addEventListener('astro:before-swap', fire, { once: true });
	window.addEventListener('pagehide', fire, { once: true });
};

let lifecycleHooked = false;
const hookLifecycleSignals = (): void => {
	if (lifecycleHooked || typeof window === 'undefined') return;
	lifecycleHooked = true;
	document.addEventListener('astro:before-swap', () =>
		emitLifecycle('page-hide', 'astro-swap'),
	);
	window.addEventListener('pagehide', () =>
		emitLifecycle('page-hide', 'initial'),
	);
};

export const onMount = (init: () => Cleanup | void): void => {
	hookLifecycleSignals();
	let runningCleanup: Cleanup | null = null;

	const run = (source: PageSource) => {
		if (runningCleanup) {
			safeRun(runningCleanup);
			runningCleanup = null;
		}
		emitLifecycle(
			source === 'initial' ? 'page-mount' : 'page-swap',
			source,
		);
		const cleanup = init();
		if (typeof cleanup === 'function') {
			runningCleanup = cleanup;
			onSwap(() => {
				runningCleanup = null;
				cleanup();
			});
		}
	};

	if (document.readyState === 'loading') {
		document.addEventListener('DOMContentLoaded', () => run('initial'), {
			once: true,
		});
	} else {
		run('initial');
	}

	document.addEventListener('astro:after-swap', () => run('astro-swap'));

	window.addEventListener('pageshow', (e: PageTransitionEvent) => {
		if (e.persisted) run('bfcache');
	});
};

export const claimOnce = (
	el: HTMLElement,
	flag: string = 'data-cr-init',
): boolean => {
	if (el.getAttribute(flag) === 'true') return false;
	el.setAttribute(flag, 'true');
	return true;
};
