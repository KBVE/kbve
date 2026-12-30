// Tells the forum to look for our sites' articles without a thread. It sends nothing
// and holds no key; the sites are in services/forum/src/publish.rs.

type Site =
	| { state: 'busy' | 'failed' }
	| {
			state: 'ok';
			posted: string[];
			there: number;
			hidden: string[];
			refused: { id: string; why: string }[];
			left: number;
			fresh: boolean;
	  };

export type Report = { sites: Record<string, Site> };

export async function main(): Promise<Report> {
	const forum = process.env.FORUM_SYNC_URL;
	if (!forum) {
		throw new Error('FORUM_SYNC_URL is not configured');
	}
	const res = await fetch(forum, { method: 'POST', redirect: 'error', signal: AbortSignal.timeout(15_000) });
	if (!res.ok) {
		throw new Error(`the forum answered ${res.status}: ${(await res.text()).slice(0, 200)}`);
	}
	const report = (await res.json()) as Report;
	const wrong = Object.entries(report.sites).flatMap(([name, site]) => {
		if (site.state === 'failed') return [`${name}: its articles could not be read`];
		if (site.state !== 'ok' || !site.fresh) return [];
		return site.refused.slice(0, 5).map((r) => `${name}: ${r.id} (${r.why})`);
	});
	if (wrong.length > 0) {
		throw new Error(`${wrong.join('; ').slice(0, 4000)} | ${JSON.stringify(report).slice(0, 8000)}`);
	}
	return report;
}
