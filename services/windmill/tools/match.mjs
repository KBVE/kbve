// Fails unless the instance holds what the tree does. `--push-schedules` pushes
// them first, since `sync push` leaves them alone; `--runs` reads the last runs too.

import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
import { dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const project = dirname(dirname(fileURLToPath(import.meta.url)));
const pushing = process.argv.includes('--push-schedules');
const [bin, ...args] = (process.env.WMILL ?? '').split(' ').filter(Boolean);
if (!bin) {
	console.error('WMILL must be set to the CLI command, as ci.yml sets it.');
	process.exit(1);
}

const wmill = (...rest) =>
	execFileSync(bin, [...args, ...rest, '--workspace', 'kbve'], { cwd: project, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] });

// The CLI may print lines of its own before the JSON.
function json(text) {
	const at = text.search(/^[{[]/m);
	if (at < 0) throw new Error(`no JSON in: ${text.slice(0, 300)}`);
	return JSON.parse(text.slice(at));
}

// Top-level `key: value` lines, which is all a schedule here is compared by.
const field = (yaml, key) => yaml.match(new RegExp(`^${key}: *(.*?) *$`, 'm'))?.[1].replace(/^(['"])(.*)\1$/, '$2');

const wrong = [];
const scheduled = new Set();
const files = readdirSync(`${project}/f`, { recursive: true }).map((f) => String(f).replaceAll('\\', '/')).sort();

for (const file of files) {
	if (!file.endsWith('.schedule.yaml')) continue;
	const path = `f/${file.replace(/\.schedule\.yaml$/, '')}`;
	const yaml = readFileSync(`${project}/f/${file}`, 'utf8');
	console.log(`schedule ${path}`);
	scheduled.add(field(yaml, 'script_path'));
	if (pushing) console.log(wmill('schedule', 'push', `f/${file}`, path).trim());
	const live = json(wmill('schedule', 'get', path, '--json'));
	for (const key of ['summary', 'schedule', 'timezone', 'enabled', 'script_path'])
		if (String(live[key]) !== field(yaml, key)) wrong.push(`${path}: ${key} is ${live[key]}, not ${field(yaml, key)}`);
}

const { changes } = json(wmill('sync', 'push', '--skip-variables', '--dry-run', '--json-output'));
if (!Array.isArray(changes)) throw new Error('the dry run listed no changes array');
for (const { type, path } of changes) {
	if (type === 'deleted') console.log(`only in Windmill, kept: ${path}`);
	else wrong.push(`${path}: still to be ${type}`);
}

// Only a run's script, time and outcome: its arguments and result can hold secrets.
if (process.argv.includes('--runs')) {
	for (const file of files) {
		if (!file.endsWith('.script.yaml')) continue;
		const path = `f/${file.replace(/\.script\.yaml$/, '')}`;
		const runs = json(wmill('job', 'list', '--script-path', path, '--limit', scheduled.has(path) ? '12' : '1', '--json'));
		const done = runs.filter((r) => typeof r.success === 'boolean');
		const failed = done.filter((r) => !r.success).length;
		console.log(done.length ? `${path}: last ${done[0].success ? 'ok' : 'FAILED'} at ${done[0].created_at}, ${failed} of ${done.length} failed` : `${path}: no runs`);
		if (!scheduled.has(path)) continue;
		if (!done.length) wrong.push(`${path}: scheduled, and has not run`);
		else if (!done[0].success) wrong.push(`${path}: its last run failed`);
		else if (Date.now() - Date.parse(done[0].created_at) > 24 * 60 * 60 * 1000) wrong.push(`${path}: has not run since ${done[0].created_at}`);
	}
}

if (wrong.length > 0) {
	console.error(`Windmill is not as the tree has it:\n${wrong.join('\n')}`);
	process.exit(1);
}
console.log('Windmill matches the tree.');
