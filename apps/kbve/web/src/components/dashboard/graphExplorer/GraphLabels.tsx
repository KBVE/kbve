import { useEffect, useMemo, useRef } from 'react';
import { useThree, useFrame } from '@react-three/fiber';
import type * as THREE from 'three';
import { placeLabels } from './labelLayout';

export interface LabelItem {
	id: string;
	x: number;
	y: number;
	text: string;
	tier: 'dir' | 'file';
	priority: number;
}

interface Props {
	host: HTMLDivElement | null;
	items: LabelItem[];
	maxVisible: number;
	/** Current opacity of the tier these labels belong to (0 hides them). */
	opacityRef: React.MutableRefObject<number>;
}

const PAD_X = 16;
let measureCtx: CanvasRenderingContext2D | null | undefined;

function measure(
	texts: string[],
	host: HTMLElement,
	cls: string,
): Float32Array {
	const probe = document.createElement('span');
	probe.className = cls;
	probe.style.visibility = 'hidden';
	host.appendChild(probe);
	const font = getComputedStyle(probe).font;
	probe.remove();
	if (measureCtx === undefined)
		measureCtx = document.createElement('canvas').getContext('2d');
	const out = new Float32Array(texts.length);
	texts.forEach((t, i) => {
		if (measureCtx) {
			measureCtx.font = font;
			out[i] = measureCtx.measureText(t).width + PAD_X;
		} else out[i] = t.length * 7 + PAD_X;
	});
	return out;
}

/**
 * Pooled DOM labels over the canvas. Positions are flat typed arrays built
 * once per item set; each frame the camera is compared with the last laid-out
 * one and nothing is touched unless it moved, and a span's text or transform
 * is written only when it changed.
 */
export default function GraphLabels({
	host,
	items,
	maxVisible,
	opacityRef,
}: Props) {
	const { camera, size } = useThree();
	const spans = useRef<HTMLSpanElement[]>([]);
	const shown = useRef<{ text: string; tf: string; op: string }[]>([]);
	const last = useRef({ x: NaN, y: NaN, z: NaN, w: 0, h: 0, op: -1, n: 0 });
	const cls =
		items[0]?.tier === 'dir'
			? 'mgx__label mgx__label--dir'
			: 'mgx__label mgx__label--file';

	const layout = useMemo(() => {
		const world = new Float32Array(items.length * 2);
		items.forEach((it, i) => {
			world[i * 2] = it.x;
			world[i * 2 + 1] = it.y;
		});
		const order = Int32Array.from(items.keys()).sort(
			(a, b) => items[b].priority - items[a].priority,
		);
		return { world, order, widths: null as Float32Array | null };
	}, [items]);

	const outIdx = useMemo(() => new Int32Array(maxVisible), [maxVisible]);
	const outXY = useMemo(() => new Float32Array(maxVisible * 2), [maxVisible]);

	useEffect(() => {
		if (!host) return;
		while (spans.current.length < maxVisible) {
			const el = document.createElement('span');
			el.className = cls;
			el.style.display = 'none';
			host.appendChild(el);
			spans.current.push(el);
			shown.current.push({ text: '', tf: '', op: '' });
		}
		return () => {
			for (const el of spans.current) el.remove();
			spans.current = [];
			shown.current = [];
		};
	}, [host, maxVisible, cls]);

	useEffect(() => {
		last.current.op = -1;
	}, [items]);

	useFrame(() => {
		const pool = spans.current;
		if (!pool.length || !host) return;
		const cam = camera as THREE.OrthographicCamera;
		const op = opacityRef.current;
		const l = last.current;
		const opRounded = Math.round(op * 50) / 50;
		if (
			l.x === cam.position.x &&
			l.y === cam.position.y &&
			l.z === cam.zoom &&
			l.w === size.width &&
			l.h === size.height &&
			l.op === opRounded
		)
			return;
		const moved =
			l.x !== cam.position.x ||
			l.y !== cam.position.y ||
			l.z !== cam.zoom ||
			l.w !== size.width ||
			l.h !== size.height ||
			l.op < 0;
		Object.assign(l, {
			x: cam.position.x,
			y: cam.position.y,
			z: cam.zoom,
			w: size.width,
			h: size.height,
			op: opRounded,
		});

		let n = 0;
		if (op >= 0.05) {
			if (moved) {
				layout.widths ??= measure(
					items.map((it) => it.text),
					host,
					cls,
				);
				l.n = placeLabels(
					layout.world,
					layout.widths,
					layout.order,
					{
						cx: cam.position.x,
						cy: cam.position.y,
						zoom: cam.zoom,
						width: size.width,
						height: size.height,
					},
					pool.length,
					outIdx,
					outXY,
				);
			}
			n = l.n;
		}
		const opStr = String(opRounded);
		for (let k = 0; k < pool.length; k++) {
			const el = pool[k];
			const s = shown.current[k];
			if (k >= n) {
				if (s.text !== '') {
					el.style.display = 'none';
					s.text = '';
				}
				continue;
			}
			const text = items[outIdx[k]].text;
			const tf = `translate3d(${Math.round(outXY[k * 2])}px,${Math.round(outXY[k * 2 + 1])}px,0) translateX(-50%)`;
			if (s.text !== text) {
				if (s.text === '') el.style.display = 'block';
				el.textContent = text;
				s.text = text;
			}
			if (s.tf !== tf) {
				el.style.transform = tf;
				s.tf = tf;
			}
			if (s.op !== opStr) {
				el.style.opacity = opStr;
				s.op = opStr;
			}
		}
	});

	return null;
}
