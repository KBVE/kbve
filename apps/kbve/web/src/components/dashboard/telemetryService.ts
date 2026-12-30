import * as dash from '@kbve/dash';
import type { MetricsGet } from '@kbve/dash';
import { metricsGetAs } from './dashClient';

export { TelemetryAuthError } from '@kbve/dash';

const withToken =
	<A extends unknown[], R>(read: (get: MetricsGet, ...args: A) => R) =>
	(token: string, ...args: A): R =>
		read(metricsGetAs(token), ...args);

export const fetchGroups = withToken(dash.fetchGroups);
export const fetchPerf = withToken(dash.fetchPerf);
export const fetchEvents = withToken(dash.fetchEvents);
export const fetchPerfByRenderer = withToken(dash.fetchPerfByRenderer);
export const fetchProduct = withToken(dash.fetchProduct);
export const fetchRecent = withToken(dash.fetchRecent);
