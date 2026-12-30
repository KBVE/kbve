const YOUTUBE_ID = /^[A-Za-z0-9_-]{11}$/;
const ITCH_ID = /^\d{1,12}$/;
const ITCH_COLOR = /^[0-9A-Fa-f]{3,8}$/;

const YOUTUBE_HOSTS = new Set([
	'youtube.com',
	'www.youtube.com',
	'm.youtube.com',
	'youtube-nocookie.com',
	'www.youtube-nocookie.com',
]);

export function parseHttps(raw: unknown): URL | null {
	if (typeof raw !== 'string') return null;
	let url: URL;
	try {
		url = new URL(raw.trim());
	} catch {
		return null;
	}
	if (url.protocol !== 'https:') return null;
	if (url.username || url.password || url.port) return null;
	return url;
}

function hostOf(url: URL): string {
	const host = url.hostname.toLowerCase();
	return host.endsWith('.') ? host.slice(0, -1) : host;
}

export function safeAssetUrl(raw: unknown): string | null {
	if (!raw) return null;
	const url = parseHttps(raw);
	return url ? url.href : null;
}

export function youtubeId(raw: unknown): string | null {
	if (typeof raw !== 'string') return null;
	const value = raw.trim();
	if (YOUTUBE_ID.test(value)) return value;
	const url = parseHttps(value);
	if (!url) return null;
	const host = hostOf(url);
	let id: string | null = null;
	if (host === 'youtu.be') {
		id = url.pathname.slice(1);
	} else if (YOUTUBE_HOSTS.has(host)) {
		const parts = url.pathname.split('/').filter(Boolean);
		if (parts.length === 1 && parts[0] === 'watch') {
			id = url.searchParams.get('v');
		} else if (
			parts.length === 2 &&
			(parts[0] === 'embed' || parts[0] === 'shorts')
		) {
			id = parts[1];
		}
	}
	return id !== null && YOUTUBE_ID.test(id) ? id : null;
}

export function youtubeEmbedUrl(raw: unknown): string | null {
	const id = youtubeId(raw);
	if (!id) return null;
	const embed = new URL('https://www.youtube-nocookie.com/');
	embed.pathname = `/embed/${id}`;
	embed.searchParams.set('autoplay', '1');
	return embed.href;
}

export function itchEmbedUrl(raw: unknown): string | null {
	const url = parseHttps(raw);
	if (!url || hostOf(url) !== 'itch.io') return null;
	const match = /^\/(embed|embed-upload)\/([^/]+)\/?$/.exec(url.pathname);
	if (!match || !ITCH_ID.test(match[2])) return null;
	const embed = new URL('https://itch.io/');
	embed.pathname = `/${match[1]}/${match[2]}`;
	const color = url.searchParams.get('color');
	if (color && ITCH_COLOR.test(color)) embed.searchParams.set('color', color);
	return embed.href;
}

export const YOUTUBE_SANDBOX =
	'allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox';
export const ITCH_SANDBOX = `${YOUTUBE_SANDBOX} allow-pointer-lock`;
export const EMBED_REFERRER_POLICY = 'strict-origin-when-cross-origin';
