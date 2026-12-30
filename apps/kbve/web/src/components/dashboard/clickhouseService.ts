import type { z } from 'zod';
import * as dash from '@kbve/dash';
import type { DashGet } from '@kbve/dash';
import { dashGetAs } from './dashClient';

export { ForbiddenError } from '@kbve/dash';

const withToken =
	<A extends unknown[], R>(read: (get: DashGet, ...args: A) => R) =>
	(token: string, ...args: A): R =>
		read(dashGetAs(token), ...args);

export const fetchIndexedLogs = withToken(dash.fetchIndexedLogs);
export const fetchStats = withToken(dash.fetchStats);
export const fetchErrorGroups = withToken(dash.readErrorGroups);
export const fetchVolume = withToken(dash.fetchVolume);
export const fetchFiringAlerts = withToken(
	(get, minutes: number, signal?: AbortSignal) => dash.fetchFiringAlerts(get, minutes, signal),
);

export const postRead = <S extends z.ZodType>(
	token: string,
	route: string,
	body: object,
	schema: S,
	signal?: AbortSignal,
): Promise<z.infer<S>> => dash.postRead(dashGetAs(token), route, body, schema, signal);
