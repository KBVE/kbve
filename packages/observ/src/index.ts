import { Observer } from './client';
import type { ObservConfig } from './types';

export { Observer } from './client';
export type { ErrorEvent, ObservConfig } from './types';
export type { Breadcrumb } from './breadcrumbs';
export { rateVital, siblingEndpoint, ClsTracker } from './vitals';
export type { Vital, VitalName } from './vitals';

let singleton: Observer | null = null;

export function initObserv(config: ObservConfig): Observer {
	if (singleton) return singleton;
	singleton = new Observer(config).install();
	return singleton;
}

export function initObservNative(config: ObservConfig): Observer {
	if (singleton) return singleton;
	singleton = new Observer({
		platform: 'android',
		...config,
	}).installNative();
	return singleton;
}

export function captureException(
	err: unknown,
	extra?: Record<string, unknown>,
): void {
	singleton?.captureException(err, extra);
}

export function trackEvent(
	name: string,
	extra?: Record<string, unknown>,
): void {
	singleton?.trackEvent(name, extra);
}

export function addBreadcrumb(
	message: string,
	data?: Record<string, unknown>,
): void {
	singleton?.breadcrumb(message, data);
}
