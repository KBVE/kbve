import { mobIndex } from '@/components/mcdb/mc-mobs';

export const GET = async () => {
	const { mobs } = await mobIndex();
	const byRef: Record<string, number> = {};
	mobs.forEach((m, idx) => {
		byRef[m.ref] = idx;
	});

	return new Response(
		JSON.stringify({
			items: mobs.map(({ about: _about, faq: _faq, ...m }) => m),
			byRef,
			count: mobs.length,
			generated_at: new Date().toISOString(),
		}),
		{
			headers: {
				'Content-Type': 'application/json',
				'Cache-Control': 'public, max-age=300',
			},
		},
	);
};
