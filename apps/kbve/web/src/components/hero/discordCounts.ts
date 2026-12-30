/** Discord's invite endpoint answers kbve.com cross-origin with the server's
 *  member and online counts. One request per page, shared by every widget. */
const INVITE = 'gDahHCXHnp';

export interface DiscordCounts {
	members: number;
	online: number;
}

let pending: Promise<DiscordCounts | null> | null = null;

export function discordCounts(): Promise<DiscordCounts | null> {
	pending ??= fetch(`https://discord.com/api/v10/invites/${INVITE}?with_counts=true`)
		.then((res) => (res.ok ? res.json() : null))
		.then((d) => {
			const members = Number(d?.approximate_member_count);
			const online = Number(d?.approximate_presence_count);
			return members > 0 ? { members, online: online > 0 ? online : 0 } : null;
		})
		.catch(() => {
			pending = null;
			return null;
		});
	return pending;
}

/** Fills every `[data-discord="members"|"online"]` on the page; the built
 *  text stands when the request fails. */
export async function paintDiscordCounts(root: ParentNode = document): Promise<void> {
	const c = await discordCounts();
	if (!c) return;
	root.querySelectorAll<HTMLElement>('[data-discord]').forEach((el) => {
		const n = el.dataset['discord'] === 'online' ? c.online : c.members;
		if (!n) return;
		el.textContent = n.toLocaleString('en-US');
		el.closest<HTMLElement>('[data-discord-wrap]')?.removeAttribute('hidden');
	});
}
