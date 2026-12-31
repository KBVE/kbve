/** A clip-path polygon whose top and/or bottom edge is torn, the same for the same seed. */
export function tear(
	seed: number,
	edges: { top?: boolean; bottom?: boolean },
	depth = 14,
	steps = 60,
): string {
	let s = seed >>> 0 || 1;
	const rand = () => {
		s = (s + 0x6d2b79f5) >>> 0;
		let t = Math.imul(s ^ (s >>> 15), 1 | s);
		t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
	};
	const profile = () => {
		const coarse = Array.from({ length: 9 }, rand);
		return Array.from({ length: steps + 1 }, (_, i) => {
			const at = (i / steps) * 7;
			const k = Math.floor(at);
			const f = at - k;
			const ease = f * f * (3 - 2 * f);
			return (
				(coarse[k] * (1 - ease) + coarse[k + 1] * ease) * 0.7 +
				rand() * 0.3
			);
		});
	};
	const x = (i: number) => `${((i / steps) * 100).toFixed(2)}%`;
	const top = edges.top
		? profile().map((v, i) => `${x(i)} ${(v * depth).toFixed(1)}px`)
		: ['0% 0%', '100% 0%'];
	const bottom = edges.bottom
		? profile()
				.map(
					(v, i) =>
						`${x(i)} calc(100% - ${(v * depth).toFixed(1)}px)`,
				)
				.reverse()
		: ['100% 100%', '0% 100%'];
	return `polygon(${[...top, ...bottom].join(', ')})`;
}
