import { descriptorSet } from '@/lib/proto-bundle';

export const GET = () =>
	new Response(new Uint8Array(descriptorSet()), {
		headers: { 'Content-Type': 'application/octet-stream' },
	});
