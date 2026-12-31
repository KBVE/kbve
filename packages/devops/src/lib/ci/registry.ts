/**
 * CI Registry — Source of truth for all tracked monorepo apps and packages.
 *
 * This data is validated at import time by the Zod schemas generated from
 * kbve.ci.v1. Adding a new tracked item = adding an entry here.
 *
 * The schemas come from @kbve/proto, generated from schemas/proto. A copy
 * vendored here spent months two messages and two fields behind the proto.
 */

import {
	CiProjectSchema,
	type CiProject,
	type DispatchPipelineValue,
	type TestFrameworkValue,
} from '@kbve/proto/ci_registry-schema';
import { z } from 'zod';

// ---------------------------------------------------------------------------
// Registry data — validated at import time
// ---------------------------------------------------------------------------

const ProjectArraySchema = z.array(CiProjectSchema);

export const CI_PROJECTS: CiProject[] = ProjectArraySchema.parse([
	// ── Docker Apps ─────────────────────────────────────────────
	{
		key: 'astro_kbve',
		name: 'Axum KBVE',
		pipeline: 'docker',
		app_name: 'axum-kbve',
		test_framework: 'astro',
		description: 'Main KBVE website (Astro + Axum)',
		source_path: 'apps/kbve/web',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		tags: ['docker', 'web'],
	},
	{
		key: 'herbmail',
		name: 'Herbmail',
		pipeline: 'docker',
		app_name: 'herbmail',
		test_framework: 'rust',
		description: 'Herbmail email service',
		source_path: 'apps/herbmail',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		tags: ['docker', 'web'],
	},
	{
		key: 'memes',
		name: 'Memes',
		pipeline: 'docker',
		app_name: 'memes',
		test_framework: 'rust',
		description: 'Memes app',
		source_path: 'apps/memes',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		tags: ['docker', 'web'],
	},
	{
		key: 'jobboard',
		name: 'Job Board',
		pipeline: 'docker',
		app_name: 'jobboard',
		test_framework: 'rust',
		description: 'Job Board — decoupled Rust/Axum REST API',
		source_path: 'apps/jobboard',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		tags: ['docker', 'web'],
	},
	{
		key: 'irc_gateway',
		name: 'IRC Gateway',
		pipeline: 'docker',
		app_name: 'irc-gateway',
		test_framework: 'rust',
		description: 'IRC gateway service',
		source_path: 'services/chat',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		tags: ['docker', 'networking'],
	},
	{
		key: 'discordsh',
		name: 'DiscordSH',
		pipeline: 'docker',
		app_name: 'discordsh',
		test_framework: 'rust',
		description: 'Discord server topsite',
		source_path: 'apps/discordsh',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		tags: ['docker', 'discord'],
	},
	{
		key: 'mc',
		name: 'Minecraft Server',
		pipeline: 'docker',
		app_name: 'mc',
		test_framework: 'rust',
		description: 'Pumpkin Minecraft server',
		source_path: 'apps/mc/server',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		tags: ['docker', 'gaming'],
	},
	{
		key: 'edge',
		name: 'Edge Functions',
		pipeline: 'docker',
		app_name: 'edge',
		test_framework: 'deno',
		description: 'Supabase edge functions',
		source_path: 'services/functions/deno',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		tags: ['docker', 'serverless'],
	},
	{
		key: 'kilobase',
		name: 'Kilobase',
		pipeline: 'docker',
		app_name: 'kilobase',
		test_framework: 'rust',
		description: 'Kilobase database service',
		source_path: 'apps/kbve/kilobase',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		tags: ['docker', 'database'],
	},
	{
		key: 'chuckrpg',
		name: 'ChuckRPG',
		pipeline: 'docker',
		app_name: 'axum-chuckrpg',
		test_framework: 'rust',
		description: 'ChuckRPG game backend (Axum)',
		source_path: 'apps/chuckrpg/api',
		version_toml: 'apps/chuckrpg/api/version.toml',
		runner: 'ubuntu-latest',
		image: 'kbve/chuckrpg',
		deployment_yaml: 'apps/kube/chuckrpg/manifest/deployment.yaml',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		tags: ['docker', 'gaming'],
	},

	{
		key: 'chisel_ubuntu_axum',
		name: 'Chisel Ubuntu Axum',
		pipeline: 'docker',
		app_name: 'chisel-ubuntu-axum',
		description:
			'Shared chiseled Ubuntu 24.04 runtime base image for Axum services',
		source_path: 'packages/docker/chisel-ubuntu-axum',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		tags: ['docker', 'base-image', 'chisel'],
	},
	{
		key: 'firecracker_python_net',
		name: 'Firecracker Python Net',
		pipeline: 'docker',
		app_name: 'firecracker-python-net',
		description:
			'Network-capable Alpine + Python rootfs (requests/httpx baked) for the staff-side firecracker-ctl-net deployment',
		source_path: 'packages/docker/firecracker/python/net',
		version_toml: 'packages/docker/firecracker/python/net/version.toml',
		runner: 'ubuntu-latest',
		image: 'kbve/firecracker-python-net',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		tags: ['docker', 'base-image', 'firecracker', 'python'],
	},

	// ── NPM Packages ───────────────────────────────────────────
	{
		key: 'droid',
		name: 'Droid',
		pipeline: 'npm',
		package_name: 'droid',
		test_framework: 'typescript',
		description: 'Core utility package for KBVE automation',
		source_path: 'packages/npm/droid',
		author: 'h0lybyte',
		license: 'MIT',
		status: 'active',
		tags: ['npm'],
	},
	{
		key: 'laser',
		name: 'Laser',
		pipeline: 'npm',
		package_name: 'laser',
		test_framework: 'typescript',
		description: 'Laser utility package',
		source_path: 'packages/npm/laser',
		author: 'h0lybyte',
		license: 'MIT',
		status: 'active',
		tags: ['npm'],
	},
	{
		key: 'devops',
		name: 'DevOps',
		pipeline: 'npm',
		package_name: 'devops',
		test_framework: 'typescript',
		description: 'DevOps utilities and proto-to-zod codegen',
		source_path: 'packages/npm/devops',
		author: 'h0lybyte',
		license: 'MIT',
		status: 'active',
		tags: ['npm', 'devops'],
	},
	{
		key: 'khashvault',
		name: 'KhashVault',
		pipeline: 'npm',
		package_name: 'khashvault',
		test_framework: 'typescript',
		description: 'KhashVault package',
		source_path: 'packages/npm/khashvault',
		author: 'h0lybyte',
		license: 'MIT',
		status: 'active',
		tags: ['npm'],
	},

	// ── Rust Crates ────────────────────────────────────────────
	{
		key: 'q_crate',
		name: 'Q',
		pipeline: 'crates',
		package_name: 'q',
		test_framework: 'rust',
		description: 'Q utility crate',
		source_path: 'packages/rust/q',
		author: 'h0lybyte',
		license: 'MIT',
		status: 'active',
		tags: ['crates', 'rust'],
	},
	{
		key: 'jedi_crate',
		name: 'Jedi',
		pipeline: 'crates',
		package_name: 'jedi',
		test_framework: 'rust',
		description: 'Jedi crate',
		source_path: 'packages/rust/jedi',
		author: 'h0lybyte',
		license: 'MIT',
		status: 'active',
		tags: ['crates', 'rust'],
	},
	{
		key: 'soul_crate',
		name: 'Soul',
		pipeline: 'crates',
		package_name: 'soul',
		test_framework: 'rust',
		description: 'Soul crate',
		source_path: 'packages/rust/soul',
		author: 'h0lybyte',
		license: 'MIT',
		status: 'active',
		tags: ['crates', 'rust'],
	},
	{
		key: 'kbve_crate',
		name: 'KBVE',
		pipeline: 'crates',
		package_name: 'kbve',
		test_framework: 'rust',
		description: 'KBVE core crate',
		source_path: 'packages/rust/kbve',
		author: 'h0lybyte',
		license: 'MIT',
		status: 'active',
		tags: ['crates', 'rust'],
	},
	{
		key: 'erust_crate',
		name: 'ERust',
		pipeline: 'crates',
		package_name: 'erust',
		test_framework: 'rust',
		description: 'ERust crate',
		source_path: 'packages/rust/erust',
		author: 'h0lybyte',
		license: 'MIT',
		status: 'active',
		tags: ['crates', 'rust'],
	},
	{
		key: 'holy_crate',
		name: 'Holy',
		pipeline: 'crates',
		package_name: 'holy',
		test_framework: 'rust',
		description: 'Holy crate',
		source_path: 'packages/rust/holy',
		author: 'h0lybyte',
		license: 'MIT',
		status: 'active',
		tags: ['crates', 'rust'],
	},

	// ── Python Packages ────────────────────────────────────────
	{
		key: 'py_lib_fudster',
		name: 'Fudster',
		pipeline: 'python',
		package_name: 'python-fudster',
		pypi_name: 'fudster',
		test_framework: 'python',
		description: 'Fudster Python library',
		source_path: 'packages/python/fudster',
		author: 'h0lybyte',
		license: 'MIT',
		status: 'active',
		tags: ['python'],
	},
	{
		key: 'py_lib_kbve',
		name: 'Python KBVE',
		pipeline: 'python',
		package_name: 'python-kbve',
		pypi_name: 'kbve',
		test_framework: 'python',
		description: 'KBVE Python library',
		source_path: 'packages/python/kbve',
		author: 'h0lybyte',
		license: 'MIT',
		status: 'active',
		tags: ['python'],
	},

	// ── UE5 Server Builds ─────────────────────────────────────
	{
		key: 'unreal_chuck',
		name: 'Chuck Dedicated Server',
		pipeline: 'ue5_server',
		app_name: 'unreal-chuck',
		shell_path: 'apps/chuckrpg/unreal',
		description:
			'Chuck RPG UE5 Linux dedicated server (stock UE 5.7 Docker)',
		source_path: 'apps/chuckrpg/unreal',
		runner: 'arc-runner-ue',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		tags: ['ue5', 'server', 'gaming'],
	},
	{
		key: 'unreal_rareicon',
		name: 'RareIcon Dedicated Server',
		pipeline: 'ue5_server',
		app_name: 'unreal-rareicon',
		shell_path: 'apps/rareicon/unreal',
		description:
			'RareIcon UE5 Linux dedicated server (stock UE 5.7 Docker)',
		source_path: 'apps/rareicon/unreal',
		runner: 'arc-runner-ue',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		tags: ['ue5', 'server', 'gaming'],
	},

	// ── Unreal Plugins ─────────────────────────────────────────
	{
		key: 'ue_kbvexxhash',
		name: 'KBVEXXHash',
		pipeline: 'unreal',
		plugin_name: 'KBVEXXHash',
		plugin_path: 'unreal/KBVEXXHash',
		test_framework: 'cpp',
		description: 'XXHash plugin for Unreal Engine',
		source_path: 'unreal/KBVEXXHash',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		min_engine_version: '5.4',
		supported_platforms: ['Win64', 'Linux', 'Mac'],
		tags: ['unreal', 'hashing'],
	},
	{
		key: 'ue_kbveyyjson',
		name: 'KBVEYYJson',
		pipeline: 'unreal',
		plugin_name: 'KBVEYYJson',
		plugin_path: 'unreal/KBVEYYJson',
		test_framework: 'cpp',
		description: 'YYJson serialization plugin for Unreal Engine',
		source_path: 'unreal/KBVEYYJson',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		min_engine_version: '5.4',
		supported_platforms: ['Win64', 'Linux', 'Mac'],
		tags: ['unreal', 'json'],
	},
	{
		key: 'ue_kbvezstd',
		name: 'KBVEZstd',
		pipeline: 'unreal',
		plugin_name: 'KBVEZstd',
		plugin_path: 'unreal/KBVEZstd',
		test_framework: 'cpp',
		description: 'Zstandard compression plugin for Unreal Engine',
		source_path: 'unreal/KBVEZstd',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		min_engine_version: '5.4',
		supported_platforms: ['Win64', 'Linux', 'Mac'],
		tags: ['unreal', 'compression'],
	},
	{
		key: 'ue_kbvesqlite',
		name: 'KBVESQLite',
		pipeline: 'unreal',
		plugin_name: 'KBVESQLite',
		plugin_path: 'unreal/KBVESQLite',
		test_framework: 'cpp',
		description: 'SQLite plugin for Unreal Engine',
		source_path: 'unreal/KBVESQLite',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		min_engine_version: '5.4',
		supported_platforms: ['Win64', 'Linux', 'Mac'],
		tags: ['unreal', 'database'],
	},
	{
		key: 'ue_devops',
		name: 'UEDevOps',
		pipeline: 'unreal',
		plugin_name: 'UEDevOps',
		plugin_path: 'unreal/UEDevOps',
		dependency_plugins:
			'unreal/KBVEYYJson unreal/KBVEXXHash unreal/KBVEZstd',
		itch_game_id: 'uedevops',
		test_framework: 'cpp',
		description: 'DevOps toolkit plugin for Unreal Engine',
		source_path: 'unreal/UEDevOps',
		author: 'h0lybyte',
		license: 'KBVE',
		status: 'active',
		min_engine_version: '5.4',
		supported_platforms: ['Win64', 'Linux', 'Mac'],
		tags: ['unreal', 'devops'],
	},
]);

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/** Filter projects by pipeline type. */
export function getProjectsByPipeline(
	pipeline: DispatchPipelineValue,
): CiProject[] {
	return CI_PROJECTS.filter((p) => p.pipeline === pipeline);
}

/** Look up a project by its alteration key. */
export function getProjectByKey(key: string): CiProject | undefined {
	return CI_PROJECTS.find((p) => p.key === key);
}

/** Filter projects by test framework. */
export function getProjectsByTestFramework(
	framework: TestFrameworkValue,
): CiProject[] {
	return CI_PROJECTS.filter((p) => p.test_framework === framework);
}

/** Get summary counts per pipeline. */
export function getRegistrySummary(): Record<string, number> {
	const summary: Record<string, number> = {};
	for (const p of CI_PROJECTS) {
		summary[p.pipeline] = (summary[p.pipeline] || 0) + 1;
	}
	summary['total'] = CI_PROJECTS.length;
	return summary;
}
