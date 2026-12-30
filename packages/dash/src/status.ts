import {
	ServiceStatuses,
	type ServiceStatusCode,
	type ServiceStatusValue,
} from '@kbve/proto/platform-schema';

/** kbve.platform.v1.ServiceStatus by name, plus the one state no server sends: still asking. */
export type ServiceStatus =
	Exclude<ServiceStatusValue, 'unspecified'> | 'loading';

export function statusName(code: ServiceStatusCode): ServiceStatus {
	const name = ServiceStatuses[code];
	return !name || name === 'unspecified' ? 'unavailable' : name;
}

/**
 * A 4xx says our request or session is wrong, a 503 is the proxy with no
 * upstream, and no answer at all says nothing about the service: only a
 * server answering that it failed is an outage.
 */
export function failureStatus(
	httpStatus: number | null,
	online: boolean,
): ServiceStatus {
	if (!online || httpStatus === null) return 'unavailable';
	return httpStatus >= 500 && httpStatus !== 503 ? 'error' : 'unavailable';
}

export function statusLabel(status: ServiceStatus): string {
	switch (status) {
		case 'ok':
			return 'Operational';
		case 'error':
			return 'Down';
		case 'loading':
			return 'Checking...';
		case 'unavailable':
			return 'Unavailable';
		case 'degraded':
			return 'Degraded';
		case 'stale':
			return 'Stale';
	}
}

/** How loaded a percentage reads. */
export function loadTone(percent: number): 'ok' | 'warn' | 'bad' {
	if (percent >= 85) return 'bad';
	return percent >= 70 ? 'warn' : 'ok';
}
