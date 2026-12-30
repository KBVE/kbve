import {
	ListSchedulesResponseSchema,
	RunScheduleResponseSchema,
	type ListSchedulesResponse,
	type RunScheduleResponse,
} from '@kbve/proto/ci_registry-schema';
import { post } from './sessionFetch';

const BASE = '/dashboard/ci/schedules';

export const listSchedules = async (token: string): Promise<ListSchedulesResponse> =>
	ListSchedulesResponseSchema.parse(await post<unknown>(`${BASE}/list`, token, {}));

export const runSchedule = async (token: string, name: string): Promise<RunScheduleResponse> =>
	RunScheduleResponseSchema.parse(await post<unknown>(`${BASE}/run`, token, { name }));
