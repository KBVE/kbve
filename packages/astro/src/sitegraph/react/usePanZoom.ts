import {
	useCallback,
	useEffect,
	useLayoutEffect,
	useRef,
	type RefObject,
} from 'react';
import { MIN_ZOOM, MAX_ZOOM, ZOOM_SENSITIVITY } from './graph-core';

export interface PanZoom {
	groupRef: RefObject<SVGGElement | null>;
	zoomRef: RefObject<number>;
	panXRef: RefObject<number>;
	panYRef: RefObject<number>;
	isPointerOverSvg: RefObject<boolean>;
	subscribeZoom: (cb: (zoom: number) => void) => () => void;
	handleSliderChange: (e: React.ChangeEvent<HTMLInputElement>) => void;
	handleResetZoom: () => void;
}

export function usePanZoom(
	svgRef: RefObject<SVGSVGElement | null>,
	width: number,
	height: number,
	ready: boolean,
): PanZoom {
	const groupRef = useRef<SVGGElement>(null);
	const panXRef = useRef(0);
	const panYRef = useRef(0);
	const zoomRef = useRef(1);
	const zoomCommitRaf = useRef(0);
	const isPointerOverSvg = useRef(false);
	const zoomSubscribers = useRef(new Set<(zoom: number) => void>());

	const notifyZoom = useCallback(() => {
		const z = zoomRef.current;
		for (const cb of zoomSubscribers.current) cb(z);
	}, []);

	const subscribeZoom = useCallback((cb: (zoom: number) => void) => {
		zoomSubscribers.current.add(cb);
		return () => {
			zoomSubscribers.current.delete(cb);
		};
	}, []);

	const bgPointers = useRef(new Map<number, { x: number; y: number }>());
	const panStart = useRef<{
		startX: number;
		startY: number;
		startPanX: number;
		startPanY: number;
	} | null>(null);
	const pinchStart = useRef<{
		startDist: number;
		startZoom: number;
	} | null>(null);

	const writeTransform = useCallback(() => {
		const g = groupRef.current;
		if (!g) return;
		g.setAttribute(
			'transform',
			`translate(${width / 2 + panXRef.current},${height / 2 + panYRef.current}) scale(${zoomRef.current}) translate(${-width / 2},${-height / 2})`,
		);
	}, [width, height]);

	useLayoutEffect(() => {
		writeTransform();
	});

	const commitZoom = useCallback(() => {
		if (zoomCommitRaf.current) return;
		zoomCommitRaf.current = requestAnimationFrame(() => {
			zoomCommitRaf.current = 0;
			notifyZoom();
		});
	}, [notifyZoom]);

	useEffect(
		() => () => {
			if (zoomCommitRaf.current)
				cancelAnimationFrame(zoomCommitRaf.current);
		},
		[],
	);

	useEffect(() => {
		const svg = svgRef.current;
		if (!svg) return;

		const handleWheel = (e: WheelEvent) => {
			if (!isPointerOverSvg.current) return;
			e.preventDefault();

			const delta = e.ctrlKey
				? -e.deltaY * 0.01
				: -e.deltaY * ZOOM_SENSITIVITY;

			const prev = zoomRef.current;
			const next = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, prev + delta));

			const rect = svg.getBoundingClientRect();
			const cursorX = e.clientX - rect.left;
			const cursorY = e.clientY - rect.top;
			const svgX = (cursorX - rect.width / 2) / prev;
			const svgY = (cursorY - rect.height / 2) / prev;

			panXRef.current -= svgX * (next - prev);
			panYRef.current -= svgY * (next - prev);
			zoomRef.current = next;
			writeTransform();
			commitZoom();
		};

		const handleEnter = () => {
			isPointerOverSvg.current = true;
		};
		const handleLeave = () => {
			isPointerOverSvg.current = false;
		};

		svg.addEventListener('mouseenter', handleEnter);
		svg.addEventListener('mouseleave', handleLeave);
		window.addEventListener('wheel', handleWheel, { passive: false });
		return () => {
			svg.removeEventListener('mouseenter', handleEnter);
			svg.removeEventListener('mouseleave', handleLeave);
			window.removeEventListener('wheel', handleWheel);
		};
	}, [svgRef, ready, writeTransform, commitZoom]);

	useEffect(() => {
		const svg = svgRef.current;
		if (!svg) return;

		const pinchDist = (): number => {
			const pts = [...bgPointers.current.values()];
			return Math.hypot(pts[0].x - pts[1].x, pts[0].y - pts[1].y);
		};

		const beginPan = (x: number, y: number) => {
			panStart.current = {
				startX: x,
				startY: y,
				startPanX: panXRef.current,
				startPanY: panYRef.current,
			};
		};

		const onDown = (e: PointerEvent) => {
			const target = e.target as Element | null;
			if (target?.closest('.sg-node')) return;
			if (e.pointerType === 'mouse' && e.button !== 0) return;
			try {
				svg.setPointerCapture(e.pointerId);
			} catch {
			}
			bgPointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
			if (bgPointers.current.size === 1) {
				beginPan(e.clientX, e.clientY);
				svg.style.cursor = 'grabbing';
			} else if (bgPointers.current.size === 2) {
				panStart.current = null;
				pinchStart.current = {
					startDist: pinchDist(),
					startZoom: zoomRef.current,
				};
			}
		};

		const onMove = (e: PointerEvent) => {
			if (!bgPointers.current.has(e.pointerId)) return;
			bgPointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
			if (bgPointers.current.size >= 2 && pinchStart.current) {
				e.preventDefault();
				const scale = pinchDist() / pinchStart.current.startDist;
				const next = Math.min(
					MAX_ZOOM,
					Math.max(MIN_ZOOM, pinchStart.current.startZoom * scale),
				);
				zoomRef.current = next;
				writeTransform();
				commitZoom();
			} else if (panStart.current) {
				const p = panStart.current;
				panXRef.current = p.startPanX + (e.clientX - p.startX);
				panYRef.current = p.startPanY + (e.clientY - p.startY);
				writeTransform();
			}
		};

		const onUp = (e: PointerEvent) => {
			if (!bgPointers.current.has(e.pointerId)) return;
			bgPointers.current.delete(e.pointerId);
			try {
				svg.releasePointerCapture(e.pointerId);
			} catch {
			}
			if (bgPointers.current.size < 2) pinchStart.current = null;
			if (bgPointers.current.size === 1) {
				const [only] = [...bgPointers.current.values()];
				beginPan(only.x, only.y);
			} else if (bgPointers.current.size === 0) {
				panStart.current = null;
				svg.style.cursor = 'grab';
			}
		};

		svg.addEventListener('pointerdown', onDown);
		svg.addEventListener('pointermove', onMove);
		svg.addEventListener('pointerup', onUp);
		svg.addEventListener('pointercancel', onUp);
		return () => {
			svg.removeEventListener('pointerdown', onDown);
			svg.removeEventListener('pointermove', onMove);
			svg.removeEventListener('pointerup', onUp);
			svg.removeEventListener('pointercancel', onUp);
		};
	}, [svgRef, ready, writeTransform, commitZoom]);

	const handleSliderChange = useCallback(
		(e: React.ChangeEvent<HTMLInputElement>) => {
			const next = parseFloat(e.target.value);
			zoomRef.current = next;
			writeTransform();
			notifyZoom();
		},
		[writeTransform, notifyZoom],
	);

	const handleResetZoom = useCallback(() => {
		zoomRef.current = 1;
		panXRef.current = 0;
		panYRef.current = 0;
		writeTransform();
		notifyZoom();
	}, [writeTransform, notifyZoom]);

	return {
		groupRef,
		zoomRef,
		panXRef,
		panYRef,
		isPointerOverSvg,
		subscribeZoom,
		handleSliderChange,
		handleResetZoom,
	};
}
