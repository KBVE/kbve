import type { Stage } from './stage';

/** Counts frames, and says twice a second how they went. F3 shows it. */
export class Hud {
	private busy = 0;
	private frames = 0;
	private since = performance.now();

	constructor(
		private readonly page: HTMLElement,
		private readonly stage: Stage,
	) {
		page.hidden = true;
		addEventListener('keydown', (e) => {
			if (e.code !== 'F3') return;
			e.preventDefault();
			page.hidden = !page.hidden;
		});
	}

	/** A frame took `ms` to make. */
	count(now: number, ms: number): void {
		this.busy += ms;
		this.frames++;
		if (now - this.since < 500) return;
		const { calls, triangles } = this.stage.renderer.info.render;
		this.page.textContent = `${Math.round((this.frames * 1000) / (now - this.since))} fps  ${(this.busy / this.frames).toFixed(1)} ms js  ${calls} draws  ${triangles} triangles`;
		this.since = now;
		this.busy = this.frames = 0;
	}
}
