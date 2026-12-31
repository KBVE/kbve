/** Where a picture is had from, cut to `w` by `h`. Inside Discord a page reaches only what its app maps: `/unsplash-images` to images.unsplash.com. */
export function address(name: string, w: number, h: number, host: string): string {
	const from = host.endsWith('.discordsays.com') ? '/.proxy/unsplash-images' : 'https://images.unsplash.com';
	return `${from}/${name}?w=${w}&h=${h}&fit=crop&q=70&fm=jpg`;
}

/** Asks for a picture, as RGBA of `w` by `h`. */
export async function fetched(url: string, w: number, h: number): Promise<Uint8ClampedArray> {
	const image = new Image();
	// Or its texels could not be read.
	image.crossOrigin = 'anonymous';
	image.src = url;
	await image.decode();
	const canvas = document.createElement('canvas');
	[canvas.width, canvas.height] = [w, h];
	const g = canvas.getContext('2d', { willReadFrequently: true })!;
	g.drawImage(image, 0, 0, w, h);
	return g.getImageData(0, 0, w, h).data;
}
