import createClient, { type Client, type ClientOptions } from 'openapi-fetch';
import type { paths } from './openapi-types';

export type KbveClient = Client<paths>;

const DEFAULT_BASE_URL = '/';

export function createKbveClient(options: ClientOptions = {}): KbveClient {
	return createClient<paths>({
		baseUrl: options.baseUrl ?? DEFAULT_BASE_URL,
		...options,
	});
}

export const kbveApi: KbveClient = createKbveClient();
