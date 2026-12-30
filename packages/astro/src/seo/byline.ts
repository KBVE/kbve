const HANDLE = /^[a-zA-Z0-9_-]{3,63}$/;

export interface LinkedByline {
	name: string;
	url?: string;
}

/** A name starting with @ is a KBVE account, linked to its profile unless a url is given. */
export function byline(name: string, url?: string): LinkedByline {
	if (!name.startsWith('@')) return url ? { name, url } : { name };
	const handle = name.slice(1);
	if (!HANDLE.test(handle))
		throw new Error(`"${name}" is not a KBVE username`);
	return { name: handle, url: url ?? `https://kbve.com/@${handle}` };
}
