import type { Middleware } from 'openapi-fetch';

export type BearerTokenResolver = () =>
	| string
	| null
	| undefined
	| Promise<string | null | undefined>;

export function withBearerAuth(resolver: BearerTokenResolver): Middleware {
	return {
		async onRequest({ request }) {
			if (request.headers.has('authorization')) return request;

			const token = await resolver();
			if (!token) return request;

			request.headers.set('authorization', `Bearer ${token}`);
			return request;
		},
	};
}
