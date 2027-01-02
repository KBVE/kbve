import {
	ServiceStatuses,
	type ServiceStatusCode,
	type ServiceStatusValue,
} from '@kbve/proto/platform-schema';

export type ServiceStatus =
	Exclude<ServiceStatusValue, 'unspecified'> | 'loading';

export function statusName(code: ServiceStatusCode): ServiceStatus {
	const name = ServiceStatuses[code];
	return !name || name === 'unspecified' ? 'unavailable' : name;
}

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

export function loadTone(percent: number): 'ok' | 'warn' | 'bad' {
	if (percent >= 85) return 'bad';
	return percent >= 70 ? 'warn' : 'ok';
}
