import { Fog, UnsignedByteType, type Camera, type DepthTexture, type Scene, type WebGLRenderer, type WebGLRenderTarget } from 'three';
import { N8AOPass } from 'n8ao';
import { scene as shared } from './psx';

/** How dark corners are. */
const DARK = 3.5;

/** Draws a scene to the screen with its corners, and whatever stands close to something, darkened. */
export class Shade {
	readonly pass: N8AOPass;

	constructor(
		private readonly renderer: WebGLRenderer,
		world: Scene,
		camera: Camera,
	) {
		this.pass = new N8AOPass(world, camera, 1, 1);
		// No surface reads this fog; it tells the pass where the room has faded out.
		world.fog = new Fog(shared.uFog.value, shared.uFogRange.value.x, shared.uFogRange.value.y);
		this.pass.autoDetectTransparency = false;
		this.pass.renderToScreen = true;
		// Hair is cut out by a pixel's samples, so the picture needs them as the screen does.
		this.pass.beautyRenderTarget.samples = 4;
		this.pass.beautyRenderTarget.texture.type = UnsignedByteType;
		this.pass.setQualityMode('Medium');
		const { configuration } = this.pass;
		// Surfaces already come out in the screen's own values.
		configuration.gammaCorrection = false;
		configuration.aoRadius = 0.9;
		configuration.distanceFalloff = 0.6;
		configuration.intensity = DARK;
		// At full size, single hairs leave dark specks by the ears.
		configuration.halfRes = true;
		// The picture's alpha is how much of a pixel is not flame, which nothing darkens.
		const last = this.pass.effectCompositerQuad.material;
		const spared = last.fragmentShader.replaceAll('sceneTexel.a)', '1.0)').replaceAll('1.0 - finalAo', '(1.0 - finalAo) * sceneTexel.a');
		if (spared === last.fragmentShader) throw new Error('n8ao darkens its picture some other way than it did');
		last.fragmentShader = spared;
		// It takes the near plane to face the eye, which that of a portal's view does not.
		const dark = this.pass.effectShaderQuad.material;
		const told = dark.fragmentShader
			.replace('float distSample = (farTimesNear) / (far - sampleDepth * farMinusNear);\n          #endif\n        #endif', 'float distSample = -getWorldPos(sampleDepth, offset.xy).z;\n          #endif\n        #endif')
			.replace('float distWorld = (farTimesNear) / (far - offset.z * farMinusNear);', 'float distWorld = -samplePos.z;');
		if (/float dist\w+ = \(farTimesNear\)[^*]*\*[^*]*;\s*#endif\s*#endif\s*#endif/.test(told)) throw new Error('n8ao measures how far off things are some other way than it did');
		dark.fragmentShader = told;
	}

	size(width: number, height: number): void {
		this.pass.setSize(width, height);
	}

	/** How far off everything in the last picture is. */
	get depth(): DepthTexture | null {
		return this.pass.beautyRenderTarget.depthTexture;
	}

	/** Draws to the screen, or `on` something else. Without `dims` no corner is darkened. */
	render(scene: Scene, camera: Camera, on: WebGLRenderTarget | null = null, dims = true): void {
		const { pass, renderer } = this;
		pass.configuration.intensity = dims ? DARK : 0;
		Object.assign(pass, { scene, camera, renderToScreen: !on });
		renderer.setRenderTarget(pass.beautyRenderTarget);
		renderer.clear();
		pass.render(renderer, on, null);
		renderer.setRenderTarget(null);
	}
}
