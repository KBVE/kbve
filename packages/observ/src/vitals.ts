export type VitalName = 'lcp' | 'inp' | 'cls' | 'fcp' | 'ttfb';

export interface Vital {
	metric: VitalName;
	value: number;
	rating: 'good' | 'needs-improvement' | 'poor';
	navigation_type?: string;
}

const THRESHOLDS: Record<VitalName, [number, number]> = {
	lcp: [2500, 4000],
	inp: [200, 500],
	cls: [0.1, 0.25],
	fcp: [1800, 3000],
	ttfb: [800, 1800],
};

export function rateVital(metric: VitalName, value: number): Vital['rating'] {
	const [good, poor] = THRESHOLDS[metric];
	if (value <= good) return 'good';
	if (value <= poor) return 'needs-improvement';
	return 'poor';
}

export function siblingEndpoint(endpoint: string, lens: string): string {
	const cut = endpoint.lastIndexOf('/');
	return cut === -1 ? endpoint : `${endpoint.slice(0, cut)}/${lens}`;
}

export class ClsTracker {
	private total = 0;

	add(entry: { value: number; hadRecentInput: boolean }): void {
		if (entry.hadRecentInput) return;
		this.total += entry.value;
	}

	get value(): number {
		return this.total;
	}
}

type ObserverEntry = PerformanceEntry & {
	value?: number;
	hadRecentInput?: boolean;
	duration?: number;
	startTime: number;
};

function observe(
	type: string,
	buffered: boolean,
	cb: (entries: ObserverEntry[]) => void,
): PerformanceObserver | null {
	try {
		const po = new PerformanceObserver((list) =>
			cb(list.getEntries() as ObserverEntry[]),
		);
		po.observe({ type, buffered });
		return po;
	} catch {
		return null;
	}
}

function navigationType(): string | undefined {
	const nav = performance.getEntriesByType?.('navigation')?.[0] as
		(PerformanceEntry & { type?: string }) | undefined;
	return nav?.type;
}

export function collectVitals(report: (v: Vital) => void): () => void {
	if (typeof PerformanceObserver === 'undefined') return () => {};

	const nav = navigationType();
	const emit = (metric: VitalName, value: number) =>
		report({
			metric,
			value,
			rating: rateVital(metric, value),
			navigation_type: nav,
		});

	const observers: PerformanceObserver[] = [];
	const push = (po: PerformanceObserver | null) => po && observers.push(po);

	const navEntry = performance.getEntriesByType?.('navigation')?.[0] as
		(PerformanceEntry & { responseStart?: number }) | undefined;
	if (
		typeof navEntry?.responseStart === 'number' &&
		navEntry.responseStart > 0
	) {
		emit('ttfb', navEntry.responseStart);
	}

	push(
		observe('paint', true, (entries) => {
			for (const e of entries) {
				if (e.name === 'first-contentful-paint')
					emit('fcp', e.startTime);
			}
		}),
	);

	let lcp = 0;
	push(
		observe('largest-contentful-paint', true, (entries) => {
			const last = entries[entries.length - 1];
			if (last) lcp = last.startTime;
		}),
	);

	const cls = new ClsTracker();
	push(
		observe('layout-shift', true, (entries) => {
			for (const e of entries) {
				cls.add({
					value: e.value ?? 0,
					hadRecentInput: e.hadRecentInput ?? false,
				});
			}
		}),
	);

	let inp = 0;
	push(
		observe('event', true, (entries) => {
			for (const e of entries) {
				if ((e.duration ?? 0) > inp) inp = e.duration ?? 0;
			}
		}),
	);

	let finalized = false;
	const finalize = () => {
		if (finalized) return;
		finalized = true;
		if (lcp > 0) emit('lcp', lcp);
		if (cls.value > 0) emit('cls', cls.value);
		if (inp > 0) emit('inp', inp);
		for (const po of observers) po.disconnect();
	};

	const onHidden = () => {
		if (document.visibilityState === 'hidden') finalize();
	};
	document.addEventListener('visibilitychange', onHidden);
	window.addEventListener('pagehide', finalize);

	return () => {
		document.removeEventListener('visibilitychange', onHidden);
		window.removeEventListener('pagehide', finalize);
		finalize();
	};
}
