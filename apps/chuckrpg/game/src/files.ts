import built from 'virtual:files';

/** Where a file of public/ is, `textures/bark.png` for one: the build names each by its content. */
export function file(path: string): string {
	if (!built) return `./${path}`;
	const at = built[path];
	if (!at) throw new Error(`no ${path} was built`);
	return at;
}
