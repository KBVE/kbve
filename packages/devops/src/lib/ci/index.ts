export {
	CI_PROJECTS,
	getProjectsByPipeline,
	getProjectByKey,
	getProjectsByTestFramework,
	getRegistrySummary,
} from './registry.js';

export {
	CiProjectSchema,
	CiRegistrySchema,
	DispatchPipelineSchema,
	DispatchPipelines,
	TestFrameworkSchema,
	TestFrameworks,
} from '@kbve/proto/ci_registry-schema';

export type {
	CiProject,
	CiRegistry,
	DispatchPipelineValue,
	TestFrameworkValue,
} from '@kbve/proto/ci_registry-schema';
