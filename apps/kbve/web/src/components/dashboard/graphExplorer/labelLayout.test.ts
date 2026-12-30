import { describe, expect, it } from 'vitest';
import { LABEL_H, placeLabels, type View } from './labelLayout';
import { tierColor, tierOf } from './useMonorepoGraph';

const VIEW: View = { cx: 0, cy: 0, zoom: 1, width: 800, height: 600 };

function place(
	points: [number, number][],
	widths: number[],
	max = 10,
	view = VIEW,
) {
	const world = new Float32Array(points.flat());
	const order = Int32Array.from(points.keys());
	const idx = new Int32Array(max);
	const xy = new Float32Array(max * 2);
	const n = placeLabels(
		world,
		new Float32Array(widths),
		order,
		view,
		max,
		idx,
		xy,
	);
	return {
		kept: Array.from(idx.slice(0, n)),
		xy: Array.from(xy.slice(0, n * 2)),
	};
}

describe('placeLabels', () => {
	it('drops a label whose box would overlap one already kept', () => {
		const { kept } = place(
			[
				[0, 0],
				[10, 2],
				[0, -200],
			],
			[80, 80, 80],
		);
		expect(kept).toEqual([0, 2]);
	});

	it('keeps labels that sit side by side without touching', () => {
		const { kept } = place(
			[
				[0, 0],
				[100, 0],
			],
			[80, 80],
		);
		expect(kept).toEqual([0, 1]);
	});

	it('walks the given priority order, so the first claim wins', () => {
		const world = new Float32Array([0, 0, 5, 0]);
		const idx = new Int32Array(2);
		const xy = new Float32Array(4);
		const n = placeLabels(
			world,
			new Float32Array([60, 60]),
			Int32Array.from([1, 0]),
			VIEW,
			2,
			idx,
			xy,
		);
		expect(Array.from(idx.slice(0, n))).toEqual([1]);
	});

	it('skips anchors whose box would leave the viewport', () => {
		const { kept } = place(
			[
				[-395, 0],
				[0, 299],
				[0, -310],
				[0, 0],
			],
			[80, 80, 80, 80],
		);
		expect(kept).toEqual([3]);
	});

	it('projects through the camera and sets the box above its anchor', () => {
		const { xy } = place([[50, 25]], [40], 1, {
			...VIEW,
			cx: 50,
			cy: 25,
			zoom: 3,
		});
		expect(xy).toEqual([400, 300 - 10 - LABEL_H]);
	});

	it('stops at the cap', () => {
		const pts: [number, number][] = Array.from({ length: 20 }, (_, i) => [
			-380 + i * 40,
			0,
		]);
		expect(
			place(
				pts,
				pts.map(() => 30),
				5,
			).kept,
		).toHaveLength(5);
	});
});

describe('tier colours', () => {
	it('reads the tier from the first path segment', () => {
		expect(tierOf('crates/bevy_cam')).toBe(tierOf('crates/jedi'));
		expect(tierOf('apps/rareicon')).not.toBe(tierOf('crates/jedi'));
		expect(tierOf('kube')).toBe(-1);
	});

	it('is stable for a label and stays in its tier family', () => {
		expect(tierColor('apps/rareicon')).toEqual(tierColor('apps/rareicon'));
		const [r, , b] = tierColor('apps/discordsh');
		expect(r).toBeGreaterThan(b);
	});
});
