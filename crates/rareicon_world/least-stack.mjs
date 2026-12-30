// Lays the roads of `examples/least_stack.rs` natively and as the web build, whose stack is the
// least we ship, and fails if either overflows or the two worlds differ.
// Usage, from the workspace root: node crates/rareicon_world/least-stack.mjs
import { execFileSync } from 'node:child_process';
import { readFile } from 'node:fs/promises';

const built = (...args) => {
	const said = execFileSync(
		'cargo',
		['build', '-p', 'rareicon_world', '--example', 'least_stack', '--message-format=json', ...args],
		{ encoding: 'utf8', maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'inherit'] },
	);
	const made = said
		.split('\n')
		.filter((line) => line.startsWith('{'))
		.map((line) => JSON.parse(line))
		.find((one) => one.reason === 'compiler-artifact' && one.target.name === 'least_stack');
	return made.filenames.find((name) => name.endsWith('.wasm')) ?? made.executable;
};

const native = built();
const module = await WebAssembly.compile(await readFile(built('--target', 'wasm32-unknown-unknown')));

const web = async (changed) => {
	const { exports } = await WebAssembly.instantiate(module, {});
	const hash = exports.roads(changed) >>> 0;
	// The stack is linked first, so it grows down to address nought.
	const memory = new Uint8Array(exports.memory.buffer);
	const used = (1 << 20) - memory.findIndex((byte) => byte !== 0);
	return { hash, used };
};

const worlds = [
	['native, as made', Number(execFileSync(native, { encoding: 'utf8' }))],
	['native, changed', Number(execFileSync(native, ['changed'], { encoding: 'utf8' }))],
];
for (const [name, changed] of [
	['web, as made', 0],
	['web, changed', 1],
]) {
	const { hash, used } = await web(changed);
	console.log(`${name}: ${used >> 10} KiB of 1024 KiB of stack`);
	worlds.push([name, hash]);
}
for (const [name, hash] of worlds) console.log(`${name}: roads ${hash.toString(16)}`);
if (new Set(worlds.map(([, hash]) => hash)).size !== 1) throw new Error('the roads are not the same');
