// A YouTube video in a story: its thumbnail is copied into the build, so nothing loads from YouTube until a reader presses play.

export function videoId(id: string): string {
	if (!/^[\w-]{11}$/.test(id)) throw new Error(`"${id}" is not a YouTube video id (the 11 characters after watch?v=)`);
	return id;
}

export const videosIn = (body: string): string[] => [...new Set([...body.matchAll(/<Video\b[^>]*?\bid=["']([^"']*)["']/g)].map((m) => videoId(m[1])))];

export async function thumbnail(id: string, get: typeof fetch = fetch): Promise<ArrayBuffer> {
	for (const size of ['sddefault', 'hqdefault']) {
		const res = await get(`https://i.ytimg.com/vi_webp/${videoId(id)}/${size}.webp`);
		if (res.ok) return res.arrayBuffer();
	}
	throw new Error(`YouTube has no thumbnail for video ${id}`);
}
