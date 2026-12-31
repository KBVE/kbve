declare module 'n8ao' {
	import type { Camera, Scene, ShaderMaterial, WebGLRenderTarget, WebGLRenderer } from 'three';

	export class N8AOPass {
		constructor(scene: Scene, camera: Camera, width: number, height: number);
		scene: Scene;
		configuration: {
			aoRadius: number;
			distanceFalloff: number;
			intensity: number;
			gammaCorrection: boolean;
			halfRes: boolean;
			renderMode: number;
		};
		beautyRenderTarget: WebGLRenderTarget;
		effectCompositerQuad: { material: ShaderMaterial };
		effectShaderQuad: { material: ShaderMaterial };
		autoDetectTransparency: boolean;
		renderToScreen: boolean;
		setQualityMode(mode: 'Performance' | 'Low' | 'Medium' | 'High' | 'Ultra'): void;
		setSize(width: number, height: number): void;
		render(renderer: WebGLRenderer, write: WebGLRenderTarget | null, read: WebGLRenderTarget | null): void;
	}
}
