export const FADE_SECONDS = 0.15;
// A stalled tab or a slow frame would otherwise finish the fade in one step.
const MAX_FRAME = 0.1;

export function approach(from: number, to: number, step: number): number {
	return from < to ? Math.min(to, from + step) : Math.max(to, from - step);
}

let motionQuery: MediaQueryList | null | undefined;
export function prefersReducedMotion(): boolean {
	if (motionQuery === undefined) {
		motionQuery =
			typeof matchMedia === 'function'
				? matchMedia('(prefers-reduced-motion: reduce)')
				: null;
	}
	return motionQuery?.matches ?? false;
}

/**
 * Brightness of one tier's instances, eased toward whatever is hovered. It
 * lives outside React so a hover ending costs no render, and so crossing a gap
 * between circles only nudges the scene instead of flashing it fully back.
 */
export class HoverFade {
	readonly factors: Float32Array;
	/** 0 at rest, 1 when something holds the scene dimmed. */
	focus = 0;
	/** Opacity of the hovered node's highlight edges. */
	edges = 0;
	private readonly targets: Float32Array;
	private hovered: number | null = null;
	private last: number | null = null;

	constructor(
		count: number,
		private readonly neighbours: Map<number, Set<number>>,
		private readonly lit: number,
		private readonly dim: number,
	) {
		this.factors = new Float32Array(count).fill(1);
		this.targets = new Float32Array(count).fill(1);
	}

	/** True when a different node's highlight edges are now needed. */
	hover(i: number | null): boolean {
		if (i === this.hovered) return false;
		this.hovered = i;
		if (i == null) {
			this.targets.fill(1);
			return false;
		}
		this.targets.fill(this.dim);
		this.targets[i] = this.lit;
		this.neighbours.get(i)?.forEach((n) => {
			this.targets[n] = this.lit;
		});
		if (i === this.last) return false;
		this.last = i;
		this.edges = 0;
		return true;
	}

	/** Advances one frame; true when `factors` moved and need repainting. */
	step(dt: number, instant = false): boolean {
		const t = instant ? Infinity : Math.min(dt, MAX_FRAME) / FADE_SECONDS;
		const on = this.hovered == null ? 0 : 1;
		this.focus = approach(this.focus, on, t);
		this.edges = approach(this.edges, on, t);
		const step = t * (this.lit - this.dim);
		let moved = false;
		for (let i = 0; i < this.factors.length; i++) {
			const next = approach(this.factors[i], this.targets[i], step);
			if (next !== this.factors[i]) {
				this.factors[i] = next;
				moved = true;
			}
		}
		return moved;
	}
}
