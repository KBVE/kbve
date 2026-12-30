import { ListRunnersResponseSchema, type ListRunnersResponse } from '@kbve/proto/ci_registry-schema';
import { post } from './sessionFetch';

export const listRunners = async (token: string): Promise<ListRunnersResponse> =>
	ListRunnersResponseSchema.parse(await post<unknown>('/dashboard/ci/runners/list', token, {}));
