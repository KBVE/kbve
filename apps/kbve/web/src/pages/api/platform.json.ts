import { readPlatformPins } from '@/data/platform/pins';

export const GET = async () =>
	new Response(JSON.stringify(readPlatformPins(), null, 2), {
		headers: { 'Content-Type': 'application/json' },
	});
