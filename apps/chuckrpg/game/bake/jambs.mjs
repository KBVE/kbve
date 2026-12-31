/** How far before the wall and behind it bake/gaps.mjs looked through a doorway, and how much freer than what stands about it that is, for whoever comes near a jamb to walk in and not be stopped by a corner of it, in metres. */
const DEEP = 0.45;
const EASE = 0.05;
/** From how wide a doorway has room enough beside what reaches into it, in metres. */
const ROOMY = 1.5;
const THIN = 0.005;

/** The walls of a house without what of them is in its narrower doorways: they are made of squares, which reach past a jamb. `doors` are as src/houses.json has them, `gaps` as src/gaps.json. */
export function jambs(walls, doors, gaps = []) {
	return gaps.reduce((all, [from, to], k) => {
		if (to - from > ROOMY) return all;
		const [x, z, nx, nz, , sill] = doors[k];
		const ends = (at, along) => [from - EASE, to + EASE].map((u) => at + along * u).sort((a, b) => a - b);
		const [x0, x1] = nx ? [x - DEEP, x + DEEP] : ends(x, nz);
		const [z0, z1] = nz ? [z - DEEP, z + DEEP] : ends(z, -nx);
		return all.flatMap((wall) => {
			const [u, v, w, d, low, high] = wall;
			const [a, b, p, q] = [u - w / 2, u + w / 2, v - d / 2, v + d / 2];
			if (a >= x1 || b <= x0 || p >= z1 || q <= z0 || low > sill || high < sill) return [wall];
			const [e, f] = [Math.max(a, x0), Math.min(b, x1)];
			return [[a, e, p, q], [f, b, p, q], [e, f, p, z0], [e, f, z1, q]]
				.filter(([a, b, p, q]) => b - a > THIN && q - p > THIN)
				.map(([a, b, p, q]) => [(a + b) / 2, (p + q) / 2, b - a, q - p, low, high]);
		});
	}, walls);
}
