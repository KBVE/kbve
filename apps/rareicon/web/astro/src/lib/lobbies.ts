/**
 * The rooms hosts have opened to anyone, as the game server's door lists them
 * (`apps/rareicon/server/src/lobbies.rs`).
 *
 * The join link is built here from ids checked to be digits, not taken from
 * the answer, so whatever the door says, the page only ever links into Steam's
 * own lobby join for one of the game's two apps.
 */

/** A build can point the page at a local door; the deployed site reads the live one. */
export const LOBBIES_URL: string =
	(import.meta.env.PUBLIC_RAREICON_LOBBIES_URL as string | undefined) || 'https://wss.rareicon.com/lobbies';

/** Beside `/lobbies` on the same door, so a local build reports to its local door. */
export const REPORTS_URL: string = LOBBIES_URL.replace(/\/lobbies$/, '/reports');

/** The door's reasons (`apps/rareicon/server/src/reports.rs`), as the page names them. */
export const REASONS = [
	{ id: 'cheating', label: 'Cheating' },
	{ id: 'harassment', label: 'Harassment' },
	{ id: 'griefing', label: 'Griefing' },
	{ id: 'name', label: 'Offensive name' },
	{ id: 'other', label: 'Something else' },
] as const;

export type Reason = (typeof REASONS)[number]['id'];

export type Reported = 'sent' | 'again' | 'signin' | 'failed';

/** How the door answered a report: once a day a host, and only from a signed-in player. */
export const reported = (status: number): Reported =>
	status >= 200 && status < 300 ? 'sent' : status === 429 ? 'again' : status === 401 ? 'signin' : 'failed';

/** The body is plain text, as `/token`'s is, so the browser sends it without a preflight. */
export async function report(token: string, room: Room, reason: Reason): Promise<Reported> {
	try {
		const response = await fetch(REPORTS_URL, {
			method: 'POST',
			headers: { 'content-type': 'text/plain' },
			body: JSON.stringify({ token, target_steamid: room.steamid, lobby_id: room.lobby, reason }),
			signal: AbortSignal.timeout(8000),
		});
		return reported(response.status);
	} catch {
		return 'failed';
	}
}

/** How often the list is asked again; the door forgets a room after ninety seconds without word. */
export const LOOK_EVERY_MS = 15_000;

export type Apps = { demo: number; full: number };

export type Room = {
	key: string;
	host: string;
	world: string | null;
	seats: string;
	full: boolean;
	started: boolean;
	build: 'demo' | 'full';
	age: string;
	join: string;
	steamid: string;
	lobby: string;
};

const ID = /^\d{1,20}$/;

/** What a page shows of a name: no control characters, and short. */
const text = (raw: unknown, most: number): string | null => {
	if (typeof raw !== 'string') return null;
	const kept = Array.from(raw.replace(/[\p{Cc}\p{Cf}]/gu, '').trim())
		.slice(0, most)
		.join('')
		.trim();
	return kept || null;
};

const count = (raw: unknown): number | null =>
	typeof raw === 'number' && Number.isInteger(raw) && raw >= 0 && raw <= 64 ? raw : null;

export const ago = (seconds: number): string => {
	if (seconds < 60) return 'just now';
	const minutes = Math.floor(seconds / 60);
	if (minutes < 60) return minutes === 1 ? 'a minute ago' : `${minutes} minutes ago`;
	const hours = Math.floor(minutes / 60);
	return hours === 1 ? 'an hour ago' : `${hours} hours ago`;
};

/** The rows the door sent that the page can stand behind; anything else is dropped. */
export function rooms(body: unknown, apps: Apps): Room[] {
	const list = (body as { lobbies?: unknown } | null)?.lobbies;
	if (!Array.isArray(list)) throw new Error('the door answered without a list of rooms');
	const out: Room[] = [];
	for (const row of list as Record<string, unknown>[]) {
		if (!row || typeof row !== 'object') continue;
		const app = row.app_id;
		const build = app === apps.demo ? 'demo' : app === apps.full ? 'full' : null;
		const lobby = row.lobby_id;
		const steamid = row.host_steamid;
		const host = text(row.host_name, 32);
		const taken = count(row.seats_taken);
		const total = count(row.seats_total);
		const age =
			typeof row.age_seconds === 'number' && Number.isFinite(row.age_seconds) && row.age_seconds >= 0
				? row.age_seconds
				: null;
		if (
			!build ||
			typeof lobby !== 'string' ||
			!ID.test(lobby) ||
			typeof steamid !== 'string' ||
			!ID.test(steamid) ||
			!host ||
			taken === null ||
			total === null ||
			age === null
		) {
			continue;
		}
		out.push({
			key: `${steamid}/${lobby}`,
			host,
			world: text(row.world, 48),
			seats: `${taken} of ${total}`,
			full: taken >= total,
			started: row.started === true,
			build,
			age: ago(age),
			join: `steam://joinlobby/${app}/${lobby}/${steamid}`,
			steamid,
			lobby,
		});
	}
	return out;
}
