export { Stage } from './lib/r3f/components/Stage';
export type { StageProps } from './lib/r3f/components/Stage';
export { useGameLoop } from './lib/r3f/hooks/use-game-loop';

export {
	createPomUniforms,
	toThreeUniforms,
	POM_DEFAULTS,
	POM_MAX_STEPS,
	POM_VARYINGS,
	DERIVE_TANGENT,
	POM_MARCH,
	SPOM_SILHOUETTE,
	POM_SELF_SHADOW,
	HEIGHT_HELPERS,
	POM_SOURCE_BRICK,
	POM_SOURCE_LUMA,
	POM_SOURCE_MAP,
	POM_WGSL_STUB,
} from './lib/webgl/pom';
export type {
	PomUniformValues,
	PomConfig,
	PomMaterialType,
} from './lib/webgl/pom';
