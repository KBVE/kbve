export interface View {
	cx: number;
	cy: number;
	zoom: number;
	width: number;
	height: number;
}

export const LABEL_H = 20;
const GAP = 4;
const LIFT = 10;

/**
 * Picks which labels to show this frame: walks anchors in priority order and
 * keeps each one whose box, sat just above its anchor, is on screen and clear
 * of every box already kept. Writes kept item indices and their screen
 * positions into `outIdx`/`outXY`; returns how many were kept.
 */
export function placeLabels(
	world: Float32Array,
	widths: Float32Array,
	order: Int32Array,
	view: View,
	max: number,
	outIdx: Int32Array,
	outXY: Float32Array,
): number {
	const boxes = new Float32Array(max * 4);
	let kept = 0;
	for (let k = 0; k < order.length && kept < max; k++) {
		const i = order[k];
		const sx = (world[i * 2] - view.cx) * view.zoom + view.width / 2;
		const sy = view.height / 2 - (world[i * 2 + 1] - view.cy) * view.zoom;
		const w = widths[i];
		const x0 = sx - w / 2;
		const y0 = sy - LIFT - LABEL_H;
		if (x0 < 0 || y0 < 0 || x0 + w > view.width || sy > view.height) continue;
		let clear = true;
		for (let b = 0; b < kept; b++) {
			const o = b * 4;
			if (
				x0 < boxes[o + 2] + GAP &&
				x0 + w + GAP > boxes[o] &&
				y0 < boxes[o + 3] + GAP &&
				y0 + LABEL_H + GAP > boxes[o + 1]
			) {
				clear = false;
				break;
			}
		}
		if (!clear) continue;
		const o = kept * 4;
		boxes[o] = x0;
		boxes[o + 1] = y0;
		boxes[o + 2] = x0 + w;
		boxes[o + 3] = y0 + LABEL_H;
		outIdx[kept] = i;
		outXY[kept * 2] = sx;
		outXY[kept * 2 + 1] = y0;
		kept++;
	}
	return kept;
}
