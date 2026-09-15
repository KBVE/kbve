/**
 * The one list of protos this repo compiles: name, source `.proto`, package, and any vendored
 * copies of the generated schema.
 *
 * Extracted from `gen-all.mjs` so `check-descriptors.mjs` verifies exactly the set that
 * `gen-all.mjs` regenerates. Two copies of this list would drift, and a proto missing from the
 * checker's copy is precisely the case the checker exists to catch.
 */

// Registry: each entry maps a proto to its codegen config and output.
// Optional `outputPath` overrides the default `generated/<name>-schema.ts`.
//
// `canonicalPackages` marks a domain whose Zod schema has moved to
// `packages/proto`. The legacy `protoFile` stays: `gen-*-uecpp.mjs` still reads
// `descriptors/<name>.binpb`, so the descriptor is still compiled and still
// checked for staleness. Only the Zod half moves, and it reads the
// `packages/proto` descriptor over the packages listed here instead. Without
// this, `gen-all.mjs` regenerates the schema from the frozen tree and silently
// reverts the migration -- `gen-itemdb-zod.mjs` had already moved and a plain
// `gen-all.mjs` run put it back.
export const protoRegistry = [
	{
		name: 'common',
		protoFile: 'kbve/common.proto',
		package: 'kbve.common',
		canonicalPackages: ['kbve.common.v1'],
	},
	{
		// No frozen counterpart: dialogue is authored against kbve.dialogue.v1
		// from the start rather than migrated into it, so there is no
		// `protoFile` in packages/data/proto to compile and no descriptor for
		// check-descriptors.mjs to hash.
		name: 'dialoguedb',
		canonicalPackages: [
			'kbve.dialogue.v1',
			'kbve.common.v1',
			'kbve.type.v1',
		],
	},
	{
		name: 'npcdb',
		protoFile: 'npc/npcdb.proto',
		package: 'npc',
		canonicalPackages: ['kbve.npc.v1', 'kbve.common.v1', 'kbve.type.v1'],
	},
	{
		name: 'itemdb',
		protoFile: 'item/itemdb.proto',
		package: 'item',
		canonicalPackages: ['kbve.item.v1', 'kbve.common.v1', 'kbve.type.v1'],
	},
	{
		name: 'spelldb',
		protoFile: 'spell/spelldb.proto',
		package: 'spell',
		canonicalPackages: ['kbve.spell.v1', 'kbve.common.v1', 'kbve.type.v1'],
	},
	{
		name: 'professiondb',
		protoFile: 'profession/professiondb.proto',
		package: 'profession',
		canonicalPackages: [
			'kbve.profession.v1',
			'kbve.common.v1',
			'kbve.type.v1',
		],
	},
	{
		name: 'questdb',
		protoFile: 'quest/questdb.proto',
		package: 'quest',
		canonicalPackages: [
			'kbve.quest.v1',
			'kbve.dialogue.v1',
			'kbve.common.v1',
			'kbve.type.v1',
		],
	},
	{
		name: 'mapdb',
		protoFile: 'map/mapdb.proto',
		package: 'map',
		canonicalPackages: ['kbve.map.v1', 'kbve.common.v1', 'kbve.type.v1'],
	},
	{
		name: 'clickhouse',
		protoFile: 'jedi/clickhouse.proto',
		package: 'clickhouse',
		canonicalPackages: ['kbve.clickhouse.v1'],
	},
	{
		name: 'argocd',
		protoFile: 'jedi/argocd.proto',
		package: 'argocd',
		vendorTo: [
			{ path: '../../npm/devops/src/lib/codegen/generated/argocd-schema.ts' },
		],
	},
	{
		name: 'osrs',
		protoFile: 'kbve/osrs.proto',
		package: 'kbve.osrs',
		vendorTo: [
			{
				path: '../../../apps/kbve/astro-kbve/src/data/schema/osrs/generated.ts',
				astroZod: true,
			},
		],
	},
	{
		name: 'agents',
		protoFile: 'kbve/agents.proto',
		package: 'kbve.agents',
		vendorTo: [
			{ path: '../../npm/droid/src/lib/agents/generated/agents-schema.ts' },
			{
				path: '../../../services/functions/deno/functions/_shared/agents-schema.ts',
				denoZod: true,
			},
		],
	},
	{
		// Two entries over one package, which is the shape that let the same
		// six messages generate twice and drift apart. They emit disjoint
		// sets now: this one the directory, the other the agent surface.
		//
		// The deno vendor replaces a hand-written mirror of
		// SubmitServerRequestSchema in the edge function -- the browser and
		// the server were validating a public submission against two copies
		// of one schema, kept in step by a comment.
		name: 'discordsh',
		protoFile: 'kbve/discordsh.proto',
		package: 'kbve.discordsh',
		canonicalPackages: ['kbve.discordsh.v1'],
		vendorTo: [
			{
				path: '../../../services/functions/deno/functions/discordsh/submit-schema.ts',
				denoZod: true,
			},
		],
	},
	{
		name: 'discordsh_agents',
		protoFile: 'kbve/discordsh.proto',
		package: 'kbve.discordsh',
		// The GitHub API shapes and the gh.issue_event queue moved to
		// kbve.git.v1, where they describe what they are. Droid reads both
		// halves, so this entry spans both packages.
		canonicalPackages: ['kbve.discordsh.v1', 'kbve.git.v1'],
		vendorTo: [
			{
				path: '../../npm/droid/src/lib/agents/generated/discordsh-agents-schema.ts',
			},
		],
	},
	{
		// @kbve/devops parses the whole CI registry with this schema, and its
		// copy was made by hand -- the header said "copied into this
		// directory" and carried a Generated: timestamp from before the
		// emitter dropped them. It had been sitting two messages and two
		// fields behind since.
		name: 'ci_registry',
		protoFile: 'kbve/ci_registry.proto',
		package: 'kbve.ci',
		// The ten Bento* messages were page presentation sitting in the CI
		// registry, and the frozen file said so. They are kbve.bento.v1 now;
		// CiProject.bento still points at them, so the frontmatter is
		// unchanged and this schema still exports both halves.
		canonicalPackages: ['kbve.ci.v1', 'kbve.bento.v1'],
		vendorTo: [
			{ path: '../../npm/devops/src/lib/ci/ci_registry-schema.ts' },
		],
	},
	{
		// kbve.vm and kbve.firecracker are one package in v1: the frozen split
		// put the shapes in one and the verbs over them in the other, and the
		// verbs are one transport's wrappers rather than domain. Those stay
		// with the app, so firecracker is descriptorOnly here the way
		// git_common and forgejo are.
		name: 'vm',
		protoFile: 'kbve/vm.proto',
		package: 'kbve.vm',
		canonicalPackages: ['kbve.vm.v1', 'kbve.wallet.v1', 'kbve.type.v1'],
	},
	{
		name: 'firecracker',
		protoFile: 'kbve/firecracker.proto',
		package: 'kbve.firecracker',
		descriptorOnly: true,
	},
	{
		name: 'rcon',
		protoFile: 'kbve/rcon.proto',
		package: 'kbve.rcon',
	},
	{
		// ROWS replaces OWS, so the entity model migrated into kbve.rows.v1
		// rather than getting a package of its own. The descriptor stays.
		name: 'ows',
		protoFile: 'ows/ows.proto',
		package: 'ows',
		descriptorOnly: true,
	},
	{
		name: 'forum',
		protoFile: 'kbve/forum.proto',
		package: 'kbve.forum',
		canonicalPackages: [
			'kbve.forum.v1',
			'kbve.common.v1',
			'kbve.type.v1',
		],
	},
	{
		name: 'meme',
		protoFile: 'meme/meme.proto',
		package: 'meme',
		canonicalPackages: [
			'kbve.meme.v1',
			'kbve.common.v1',
			'kbve.type.v1',
		],
	},
	{
		name: 'schema',
		protoFile: 'kbve/schema.proto',
		package: 'kbve.schema',
	},
	{
		name: 'redis',
		protoFile: 'jedi/redis.proto',
		package: 'redis',
		canonicalPackages: ['kbve.redis.v1'],
	},
	{
		name: 'kbveproto',
		protoFile: 'kbve/kbveproto.proto',
		package: '',
	},
	{
		name: 'twitch',
		protoFile: 'jedi/twitch.proto',
		package: 'twitch',
		canonicalPackages: ['kbve.twitch.v1'],
	},
	{
		name: 'staff',
		protoFile: 'kbve/staff.proto',
		package: 'kbve.staff',
		canonicalPackages: ['kbve.staff.v1'],
	},
	{
		name: 'profile',
		protoFile: 'kbve/profile.proto',
		package: 'kbve.profile',
	},
	{
		// The frozen tree split git across three packages -- `github`, `git`
		// and `forgejo` -- so it needed three entries. kbve.git.v1 is one
		// package across three files, and the zod generator filters by package
		// rather than by file, so three entries would emit three copies of the
		// same schema. github-schema.ts, git_common-schema.ts and
		// forgejo-schema.ts are one file now.
		//
		// The descriptors stay: `github` keeps the protoFile so the frozen
		// tree is still compiled and still checked for staleness.
		name: 'github',
		protoFile: 'git/github.proto',
		package: 'github',
		outputPath: 'generated/git-schema.ts',
		canonicalPackages: ['kbve.git.v1'],
	},
	{
		name: 'git_common',
		protoFile: 'git/git_common.proto',
		package: 'git',
		descriptorOnly: true,
	},
	{
		name: 'forgejo',
		protoFile: 'git/forgejo.proto',
		package: 'forgejo',
		descriptorOnly: true,
	},
	{
		name: 'snapshot',
		protoFile: 'kbve/snapshot.proto',
		package: 'kbve.snapshot',
	},
	{
		name: 'groq',
		protoFile: 'jedi/groq.proto',
		package: 'groq',
		canonicalPackages: ['kbve.groq.v1'],
	},
	{
		name: 'jedi',
		protoFile: 'jedi/jedi.proto',
		package: 'jedi',
		canonicalPackages: ['kbve.jedi.v1'],
	},
	{
		name: 'pool',
		protoFile: 'kbve/pool.proto',
		package: 'kbve.pool',
	},
	{
		// The frozen `rows` package imported `ows` for every entity its RPCs
		// return, and the zod generator filters by package -- so rows-schema.ts
		// has always referenced an undefined CharacterSchema. One package now.
		name: 'rows',
		protoFile: 'rows/rows.proto',
		package: 'rows',
		canonicalPackages: ['kbve.rows.v1', 'kbve.common.v1', 'kbve.type.v1'],
	},
	{
		name: 'icons',
		protoFile: 'icon/icons.proto',
		package: 'icon',
		canonicalPackages: [
			'kbve.icon.v1',
			'kbve.common.v1',
			'kbve.type.v1',
		],
	},
	{
		name: 'mc_lot',
		protoFile: 'kbve/mc/mc_lot.proto',
		package: 'kbve.mc',
		// kbve.mc.v1 is one package across five files, and this generator
		// filters by package. Without the config's `include` the lot schema
		// would also emit every item, block and enchant in the registry.
		canonicalPackages: ['kbve.mc.v1'],
	},
	{
		name: 'jobboard',
		protoFile: 'jobboard/jobboard.proto',
		package: 'jobboard',
		canonicalPackages: ['kbve.jobboard.v1'],
	},
	{
		name: 'chat',
		protoFile: 'kbve/chat.proto',
		package: 'kbve.chat',
		canonicalPackages: ['kbve.chat.v1'],
		vendorTo: [{ path: '../../npm/chat/src/generated/chat-schema.ts' }],
	},
	{
		name: 'telemetry',
		protoFile: 'kbve/telemetry.proto',
		package: 'kbve.telemetry',
		vendorTo: [
			{ path: '../../npm/observ/src/generated/telemetry-schema.ts' },
			{
				path: '../../npm/devops/src/lib/telemetry/generated/telemetry-schema.ts',
			},
		],
	},
	{
		name: 'workflow',
		protoFile: 'kbve/workflow.proto',
		package: 'kbve.workflow',
		vendorTo: [
			{ path: '../../npm/rn/src/workflows/generated/workflow-schema.ts' },
		],
	},
];
