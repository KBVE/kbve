/** Keyboard, mouse and touch to the host over the `input` data channel: moves as 7-byte binary, the rest as JSON. */

export type InputSend = (data: string | ArrayBuffer) => void;

interface Modifiers {
	alt: boolean;
	ctrl: boolean;
	shift: boolean;
	meta: boolean;
}

const NO_MODIFIERS: Modifiers = {
	alt: false,
	ctrl: false,
	shift: false,
	meta: false,
};
const WHEEL_STEP_PX = 120;

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));

export function encodeMouseMove(
	seq: number,
	x: number,
	y: number,
): ArrayBuffer {
	const out = new ArrayBuffer(7);
	const view = new DataView(out);
	view.setUint8(0, 1);
	view.setUint16(1, seq & 0xffff, true);
	view.setUint16(3, Math.round(clamp01(x) * 65535), true);
	view.setUint16(5, Math.round(clamp01(y) * 65535), true);
	return out;
}

/** A point on the element as 0..1 of the picture, leaving out the letterbox bars. */
export function contentPoint(
	clientX: number,
	clientY: number,
	rect: { left: number; top: number; width: number; height: number },
	videoWidth: number,
	videoHeight: number,
): { x: number; y: number } {
	let { left, top, width, height } = rect;
	if (videoWidth > 0 && videoHeight > 0 && width > 0 && height > 0) {
		const va = videoWidth / videoHeight;
		if (va > width / height) {
			const h = width / va;
			top += (height - h) / 2;
			height = h;
		} else {
			const w = height * va;
			left += (width - w) / 2;
			width = w;
		}
	}
	return {
		x: width ? clamp01((clientX - left) / width) : 0,
		y: height ? clamp01((clientY - top) / height) : 0,
	};
}

/** Keys go to the host while the stage, or something in it, has focus or the stage is fullscreen. */
export function sendsKeys(
	stage: Pick<Node, 'contains'>,
	active: Element | null,
	fullscreen: Element | null,
): boolean {
	return (
		(active !== null && stage.contains(active)) ||
		(fullscreen !== null && fullscreen === stage)
	);
}

export interface KeyboardLock {
	lock(codes?: string[]): Promise<void>;
	unlock(): void;
}

/** The Keyboard Lock API (Chromium), or null where the browser has none. */
export function keyboardLock(nav: object): KeyboardLock | null {
	const kb = (nav as { keyboard?: Partial<KeyboardLock> }).keyboard;
	if (typeof kb?.lock !== 'function' || typeof kb.unlock !== 'function')
		return null;
	return kb as KeyboardLock;
}

export const TOUCH_DRAG_PX = 10;
export const LONG_PRESS_MS = 500;

export interface TouchSample {
	x: number;
	y: number;
	t: number;
}

/** What a one-finger touch has become: still undecided, a drag, or a long press (right click). */
export type TouchPhase = 'pending' | 'drag' | 'long';

export function touchPhase(start: TouchSample, at: TouchSample): TouchPhase {
	if (Math.hypot(at.x - start.x, at.y - start.y) >= TOUCH_DRAG_PX)
		return 'drag';
	if (at.t - start.t >= LONG_PRESS_MS) return 'long';
	return 'pending';
}

/** Mean of the touch points, or null with none. */
export function centroid(
	points: Iterable<{ x: number; y: number }>,
): { x: number; y: number } | null {
	let x = 0;
	let y = 0;
	let n = 0;
	for (const p of points) {
		x += p.x;
		y += p.y;
		n++;
	}
	return n ? { x: x / n, y: y / n } : null;
}

/** A two-finger pan in px as wheel steps; content follows the fingers, so the wheel runs the other way. */
export function panWheel(
	dxPx: number,
	dyPx: number,
): { dx: number; dy: number } {
	return { dx: -dxPx / WHEEL_STEP_PX || 0, dy: -dyPx / WHEEL_STEP_PX || 0 };
}

function modifiers(e: KeyboardEvent | MouseEvent): Modifiers {
	return {
		alt: e.altKey,
		ctrl: e.ctrlKey,
		shift: e.shiftKey,
		meta: e.metaKey,
	};
}

/** Starts sending input from `stage` (focused by a click, or fullscreen) and returns the function that stops it. */
export function attachInput(
	stage: HTMLElement,
	video: HTMLVideoElement,
	send: InputSend,
): () => void {
	let seq = 0;
	let queued: { x: number; y: number } | null = null;
	let raf = 0;
	const held = new Map<string, string>();

	const json = (msg: Record<string, unknown>) =>
		send(JSON.stringify({ ...msg, ts: performance.now() }));
	const pointAt = (clientX: number, clientY: number) =>
		contentPoint(
			clientX,
			clientY,
			video.getBoundingClientRect(),
			video.videoWidth,
			video.videoHeight,
		);
	const point = (e: MouseEvent) => pointAt(e.clientX, e.clientY);

	const flush = () => {
		raf = 0;
		if (!queued) return;
		send(encodeMouseMove(seq, queued.x, queued.y));
		seq = (seq + 1) & 0xffff;
		queued = null;
	};
	const moveNow = (p: { x: number; y: number }) => {
		if (raf) cancelAnimationFrame(raf);
		queued = p;
		flush();
	};
	const click = (
		button: number,
		p: { x: number; y: number },
		mods: Modifiers,
		phase: 'both' | 'down' | 'up' = 'both',
	) => {
		if (phase !== 'up')
			json({ type: 'mouse_down', button, ...p, modifiers: mods });
		if (phase !== 'down')
			json({ type: 'mouse_up', button, ...p, modifiers: mods });
	};

	const touches = new Map<number, { x: number; y: number }>();
	let touchStart: (TouchSample & { id: number }) | null = null;
	let touchMode: 'none' | TouchPhase | 'pan' | 'done' = 'none';
	let panAt: { x: number; y: number } | null = null;
	let longTimer: ReturnType<typeof setTimeout> | undefined;
	let lastTouch = { x: 0, y: 0 };

	const clearLong = () => {
		if (longTimer !== undefined) clearTimeout(longTimer);
		longTimer = undefined;
	};
	const releaseDrag = (mods: Modifiers) => {
		if (touchMode !== 'drag') return;
		moveNow(lastTouch);
		click(0, lastTouch, mods, 'up');
	};
	const startDrag = (e: PointerEvent) => {
		if (!touchStart) return;
		touchMode = 'drag';
		clearLong();
		const p = pointAt(touchStart.x, touchStart.y);
		moveNow(p);
		click(0, p, modifiers(e), 'down');
	};
	const onTouchDown = (e: PointerEvent) => {
		e.preventDefault();
		stage.focus();
		touches.set(e.pointerId, { x: e.clientX, y: e.clientY });
		if (touches.size === 1) {
			touchStart = {
				id: e.pointerId,
				x: e.clientX,
				y: e.clientY,
				t: e.timeStamp,
			};
			touchMode = 'pending';
			lastTouch = point(e);
			clearLong();
			longTimer = setTimeout(() => {
				longTimer = undefined;
				if (touchMode !== 'pending' || !touchStart) return;
				touchMode = 'long';
				const p = pointAt(touchStart.x, touchStart.y);
				moveNow(p);
				click(2, p, NO_MODIFIERS);
			}, LONG_PRESS_MS);
		} else if (touches.size === 2) {
			clearLong();
			releaseDrag(modifiers(e));
			touchMode = 'pan';
			panAt = centroid(touches.values());
		}
	};
	const onTouchMove = (e: PointerEvent) => {
		if (!touches.has(e.pointerId)) return;
		touches.set(e.pointerId, { x: e.clientX, y: e.clientY });
		if (touchMode === 'pan') {
			const c = centroid(touches.values());
			if (!c || !panAt || touches.size < 2) return;
			const w = panWheel(c.x - panAt.x, c.y - panAt.y);
			panAt = c;
			if (!w.dx && !w.dy) return;
			json({
				type: 'wheel',
				...w,
				...pointAt(c.x, c.y),
				modifiers: modifiers(e),
			});
			return;
		}
		if (!touchStart || e.pointerId !== touchStart.id) return;
		lastTouch = point(e);
		if (touchMode === 'pending') {
			const phase = touchPhase(touchStart, {
				x: e.clientX,
				y: e.clientY,
				t: e.timeStamp,
			});
			if (phase === 'drag') startDrag(e);
			else return;
		}
		if (touchMode === 'drag') {
			queued = lastTouch;
			if (!raf) raf = requestAnimationFrame(flush);
		}
	};
	const onTouchEnd = (e: PointerEvent) => {
		if (!touches.delete(e.pointerId)) return;
		const primary = touchStart?.id === e.pointerId;
		if (primary && e.type === 'pointerup') lastTouch = point(e);
		if (touchMode === 'pending' && primary && e.type === 'pointerup') {
			clearLong();
			moveNow(lastTouch);
			click(0, lastTouch, modifiers(e));
			touchMode = 'done';
		} else if (primary) {
			releaseDrag(modifiers(e));
			if (touchMode !== 'pan') touchMode = 'done';
		}
		if (touches.size < 2) panAt = null;
		if (touches.size === 0) {
			clearLong();
			touchStart = null;
			touchMode = 'none';
		}
	};

	const onControl = (e: PointerEvent) =>
		e.target instanceof Element && e.target.closest('button') !== null;
	// Mouse has no implicit capture: a press begun on the picture keeps its move and release over a control.
	const pressed = new Set<number>();
	let lastMouse = { x: 0, y: 0 };
	const releasePressed = (mods: Modifiers) => {
		for (const button of pressed) {
			json({ type: 'mouse_up', button, ...lastMouse, modifiers: mods });
		}
		pressed.clear();
	};

	const onMove = (e: PointerEvent) => {
		if (e.pointerType === 'touch') return onTouchMove(e);
		if (pressed.size === 0 && onControl(e)) return;
		queued = lastMouse = point(e);
		if (!raf) raf = requestAnimationFrame(flush);
	};
	const onCancel = (e: PointerEvent) => {
		if (e.pointerType === 'touch') onTouchEnd(e);
		else releasePressed(modifiers(e));
	};
	const onDocUp = (e: PointerEvent) => {
		if (e.pointerType === 'touch' || !pressed.has(e.button)) return;
		if (e.target instanceof Node && stage.contains(e.target)) return;
		pressed.delete(e.button);
		json({
			type: 'mouse_up',
			button: e.button,
			...point(e),
			modifiers: modifiers(e),
		});
	};
	const onButton = (e: PointerEvent) => {
		const down = e.type === 'pointerdown';
		if (down && onControl(e)) return;
		if (e.pointerType === 'touch')
			return down ? onTouchDown(e) : onTouchEnd(e);
		lastMouse = point(e);
		if (down) {
			pressed.add(e.button);
			stage.focus();
		} else if (!pressed.delete(e.button) && onControl(e)) return;
		if (raf) cancelAnimationFrame(raf);
		flush();
		json({
			type: down ? 'mouse_down' : 'mouse_up',
			button: e.button,
			...point(e),
			modifiers: modifiers(e),
		});
	};
	const onWheel = (e: WheelEvent) => {
		e.preventDefault();
		const scale =
			e.deltaMode === WheelEvent.DOM_DELTA_PIXEL ? WHEEL_STEP_PX : 1;
		json({
			type: 'wheel',
			dx: e.deltaX / scale,
			dy: e.deltaY / scale,
			...point(e),
			modifiers: modifiers(e),
		});
	};
	const doc = stage.ownerDocument;
	const live = () =>
		sendsKeys(stage, doc.activeElement, doc.fullscreenElement);
	const onKey = (e: KeyboardEvent) => {
		if (!live()) return;
		e.preventDefault();
		const down = e.type === 'keydown';
		if (down) held.set(e.code, e.key);
		else held.delete(e.code);
		json({
			type: down ? 'key_down' : 'key_up',
			key: e.key,
			code: e.code,
			repeat: e.repeat,
			modifiers: modifiers(e),
		});
	};
	const releaseAll = () => {
		for (const [code, key] of held) {
			json({
				type: 'key_up',
				key,
				code,
				repeat: false,
				modifiers: NO_MODIFIERS,
			});
		}
		held.clear();
		releasePressed(NO_MODIFIERS);
	};
	const onFocusOut = (e: Event) => {
		// During focusout activeElement is not yet the new target; relatedTarget is.
		if (e.type === 'focusout') {
			const next = (e as FocusEvent).relatedTarget;
			if (doc.fullscreenElement === stage) return;
			if (next instanceof Node && stage.contains(next)) return;
			releaseAll();
			return;
		}
		if (!live()) releaseAll();
	};
	const noMenu = (e: Event) => e.preventDefault();

	stage.addEventListener('pointermove', onMove);
	stage.addEventListener('pointerdown', onButton);
	stage.addEventListener('pointerup', onButton);
	stage.addEventListener('pointercancel', onCancel);
	stage.addEventListener('wheel', onWheel, { passive: false });
	doc.addEventListener('pointerup', onDocUp);
	doc.addEventListener('keydown', onKey);
	doc.addEventListener('keyup', onKey);
	stage.addEventListener('focusout', onFocusOut);
	doc.addEventListener('fullscreenchange', onFocusOut);
	stage.addEventListener('contextmenu', noMenu);

	return () => {
		clearLong();
		releaseDrag(NO_MODIFIERS);
		if (raf) cancelAnimationFrame(raf);
		releaseAll();
		stage.removeEventListener('pointermove', onMove);
		stage.removeEventListener('pointerdown', onButton);
		stage.removeEventListener('pointerup', onButton);
		stage.removeEventListener('pointercancel', onCancel);
		stage.removeEventListener('wheel', onWheel);
		doc.removeEventListener('pointerup', onDocUp);
		doc.removeEventListener('keydown', onKey);
		doc.removeEventListener('keyup', onKey);
		stage.removeEventListener('focusout', onFocusOut);
		doc.removeEventListener('fullscreenchange', onFocusOut);
		stage.removeEventListener('contextmenu', noMenu);
	};
}
