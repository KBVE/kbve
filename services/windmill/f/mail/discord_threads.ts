// Plain data only: the caller decides how it looks. The Discord bot renders it
// as an ephemeral reply; anything else reuses it as JSON.
//
// The worker env carries MAIL_DISCORD_SECRET (kube/windmill), so the bearer
// never sits in a Windmill variable or in this tree.

const SNOWFLAKE = /^[0-9]{15,25}$/;

export type Thread = {
	thread_id: string;
	subject: string | null;
	participants: string[];
	message_count: number;
	last_activity: string;
	last_direction: 'in' | 'out';
	last_status: string;
	has_failure: boolean;
};

export type DiscordInbox = {
	linked: boolean;
	address: string | null;
	threads: Thread[];
};

export async function main(discord_id: string, limit: number = 10): Promise<DiscordInbox> {
	if (!SNOWFLAKE.test(discord_id)) {
		throw new Error('discord_id must be a snowflake');
	}
	const secret = process.env.MAIL_DISCORD_SECRET;
	if (!secret) {
		throw new Error('MAIL_DISCORD_SECRET is not exposed to this worker');
	}
	const base = process.env.MAIL_BASE_URL;
	if (!base) {
		throw new Error('MAIL_BASE_URL is not configured');
	}

	const fetchAt = (path: string) => {
		const url = new URL(path, base);
		url.searchParams.set('discord_id', discord_id);
		url.searchParams.set('limit', String(Math.min(Math.max(Math.trunc(limit), 1), 25)));
		return fetch(url, { headers: { Authorization: `Bearer ${secret}` } });
	};

	// /internal is not forwarded by any public route; the /mail path is a
	// mail release older than 0.1.2 and goes once that has rolled out.
	let res = await fetchAt('/internal/discord/threads');
	if (res.status === 404) {
		res = await fetchAt('/mail/discord/threads');
	}
	if (!res.ok) {
		throw new Error(`mail answered ${res.status}: ${(await res.text()).slice(0, 200)}`);
	}
	return (await res.json()) as DiscordInbox;
}
