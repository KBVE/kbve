import { execFileSync } from 'node:child_process';
import { readdirSync, rmSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { generateAndWriteZod } from './proto-to-zod.ts';

const pkg = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const root = resolve(pkg, '../..');
const descriptorPath = resolve(pkg, 'descriptor.binpb');

// The generator filters by package, so a schema that embeds common or type
// lists them alongside its own.
const SHARED = ['kbve.common.v1', 'kbve.type.v1'];

const registry: Record<string, string[]> = {
	common: ['kbve.common.v1'],
	article: ['kbve.article.v1'],
	media: ['kbve.media.v1', 'kbve.common.v1'],
	dialoguedb: ['kbve.dialogue.v1', ...SHARED],
	npcdb: ['kbve.npc.v1', ...SHARED],
	itemdb: ['kbve.item.v1', 'kbve.vehicle.v1', ...SHARED],
	spelldb: ['kbve.spell.v1', ...SHARED],
	callingdb: ['kbve.calling.v1', ...SHARED],
	statusdb: ['kbve.status.v1', ...SHARED],
	battledb: ['kbve.battle.v1', ...SHARED],
	ruledb: ['kbve.rule.v1', ...SHARED],
	professiondb: ['kbve.profession.v1', ...SHARED],
	questdb: ['kbve.quest.v1', 'kbve.dialogue.v1', ...SHARED],
	mapdb: ['kbve.map.v1', ...SHARED],
	vehicledb: ['kbve.vehicle.v1', ...SHARED],
	clickhouse: ['kbve.clickhouse.v1'],
	discordsh: ['kbve.discordsh.v1'],
	discordsh_agents: ['kbve.discordsh.v1', 'kbve.git.v1'],
	ci_registry: ['kbve.ci.v1', 'kbve.bento.v1'],
	vm: ['kbve.vm.v1', 'kbve.wallet.v1', 'kbve.type.v1'],
	forum: ['kbve.forum.v1', ...SHARED],
	meme: ['kbve.meme.v1', ...SHARED],
	redis: ['kbve.redis.v1'],
	twitch: ['kbve.twitch.v1'],
	staff: ['kbve.staff.v1'],
	git: ['kbve.git.v1'],
	groq: ['kbve.groq.v1'],
	jedi: ['kbve.jedi.v1'],
	rows: ['kbve.rows.v1', 'kbve.map.v1', ...SHARED],
	icons: ['kbve.icon.v1', ...SHARED],
	mc_lot: ['kbve.mc.v1'],
	mc_players: ['kbve.mc.v1'],
	mc_mob: ['kbve.mc.v1'],
	jobboard: ['kbve.jobboard.v1'],
	chat: ['kbve.chat.v1'],
	platform: ['kbve.platform.v1'],
	feeds: ['kbve.feeds.v1'],
	mail: ['kbve.mail.v1'],
	memory: ['kbve.memory.v1'],
	profile: ['kbve.profile.v1'],
	wallet: ['kbve.wallet.v1'],
};

// The same exclusions kbve-proto generates under: the unversioned pair that
// apps/memesh still reads would otherwise define meme and common twice.
execFileSync(
	resolve(root, 'node_modules/.bin/buf'),
	[
		'build',
		'schemas/proto',
		'--exclude-path',
		'schemas/proto/meme',
		'--exclude-path',
		'schemas/proto/kbve/common.proto',
		'-o',
		descriptorPath,
	],
	{ cwd: root, stdio: 'inherit' },
);

for (const [name, protoPackage] of Object.entries(registry)) {
	await generateAndWriteZod({
		descriptorPath,
		configPath: resolve(pkg, 'config', `${name}.json`),
		outputPath: resolve(pkg, 'src', `${name}-schema.ts`),
		protoPackage,
	});
}

// Stale schemas go after the new ones are written, never before: emptying
// src/ first left every @kbve/proto import broken for the length of the run,
// and a sibling task failing in that window got moon to kill generation
// halfway, leaving committed schemas deleted.
const written = new Set(Object.keys(registry).map((name) => `${name}-schema.ts`));
for (const file of readdirSync(resolve(pkg, 'src'))) {
	if (!written.has(file)) rmSync(resolve(pkg, 'src', file), { recursive: true, force: true });
}
