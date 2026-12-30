// A figure's slot is laid down at its final place from the first paint, so it
// starts at zero and climbs to what arrives rather than swapping a dash for a
// number. A failed fetch still writes a dash: zero would be a claim.

const DURATION_MS = 600;
const running = new WeakMap<Element, number>();

const format = (n: number, decimals = 0) =>
	n.toLocaleString('en-US', { minimumFractionDigits: decimals, maximumFractionDigits: decimals });

function shown(el: Element): number {
	const n = Number((el.textContent ?? '').replace(/[^0-9.-]/g, ''));
	return Number.isFinite(n) ? n : 0;
}

/** Nothing to watch: no frames, a hidden tab, reduced motion, or an element
 *  that is not laid out (display: none, or no layout at all). */
function still(el: Element): boolean {
	if (typeof requestAnimationFrame !== 'function') return true;
	if (el.getClientRects().length === 0) return true;
	if (typeof document !== 'undefined' && document.visibilityState === 'hidden') return true;
	return (
		typeof matchMedia === 'function' &&
		matchMedia('(prefers-reduced-motion: reduce)').matches
	);
}

/** `decimals` keeps a figure like 9.8 from passing through whole numbers. */
export function countTo(el: Element | null, to: number, decimals = 0): void {
	if (!el) return;
	const prev = running.get(el);
	if (prev !== undefined) cancelAnimationFrame(prev);
	running.delete(el);
	const from = shown(el);
	if (from === to || still(el)) {
		el.textContent = format(to, decimals);
		return;
	}
	const start = performance.now();
	// The frame's own timestamp can run on another clock than performance.now(),
	// so time is read here and clamped to the animation's span.
	const step = () => {
		const t = Math.min(Math.max((performance.now() - start) / DURATION_MS, 0), 1);
		const eased = 1 - (1 - t) ** 3;
		el.textContent = format(from + (to - from) * eased, decimals);
		if (t < 1) running.set(el, requestAnimationFrame(step));
		else running.delete(el);
	};
	running.set(el, requestAnimationFrame(step));
}

/** Writes a non-number (a dash for a failure) and stops any count in flight. */
export function setFigure(el: Element | null, text: string): void {
	if (!el) return;
	const prev = running.get(el);
	if (prev !== undefined) cancelAnimationFrame(prev);
	running.delete(el);
	if (el.textContent !== text) el.textContent = text;
}
