import type { Scene, WebGLRenderer } from 'three';
import { scene as shared } from './psx';
import { Shadows, type Light } from './shadow';

const AIR = ['uFog', 'uFogRange', 'uAmbient', 'uGleam', 'uGrade', 'uTone', 'uLamps', 'uLampColors', 'uHearthLight', 'uGlimmerAt', 'uShade0', 'uShade1', 'uShadeWays'] as const;
type Air = (typeof AIR)[number];

/** Somewhere that can be drawn, with its own fog, lamps and shadows. Surfaces know only those of the place that is in use. */
export class Place {
	private readonly air: [Air, unknown][];
	private readonly shadows: Shadows;
	/** The torches as its lamps have them, nearest first. */
	lit: Light[] = [];

	constructor(
		readonly scene: Scene,
		renderer: WebGLRenderer,
		/** How far anything in it is seen, in metres. */
		readonly far = 40,
		/** Whether its corners are darkened where it is seen through a portal too. Far off, that view is too skewed to find them by. */
		readonly dims = true,
	) {
		const was = AIR.map((name) => shared[name].value);
		for (const name of AIR) {
			const { value } = shared[name];
			if (Array.isArray(value)) shared[name].value = value.map((v) => v.clone()) as never;
			else if (value && 'clone' in value && !name.startsWith('uShade')) shared[name].value = value.clone() as never;
		}
		this.shadows = new Shadows(renderer);
		this.air = AIR.map((name) => [name, shared[name].value]);
		// The first is in use from the start.
		if (was[AIR.indexOf('uShade0')]) AIR.forEach((name, i) => (shared[name].value = was[i] as never));
	}

	/** Has every surface be lit as they are here. */
	use(): void {
		for (const [name, value] of this.air) shared[name].value = value as never;
	}

	/** Draws its shadows. It must be in use. */
	shade(): void {
		this.shadows.draw(this.scene, this.lit);
	}
}
