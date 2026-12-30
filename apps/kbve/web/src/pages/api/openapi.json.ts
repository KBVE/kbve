import spec from '@/data/openapi.json';

export const GET = async () =>
	new Response(JSON.stringify(spec), {
		headers: { 'Content-Type': 'application/json' },
	});
