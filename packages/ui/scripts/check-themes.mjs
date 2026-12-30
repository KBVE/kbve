// Every theme defines every token in the contract, and nothing outside it.
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';

const dir = new URL('../src/themes/', import.meta.url).pathname;
const contract = readFileSync(join(dir, 'contract.txt'), 'utf8')
	.split('\n')
	.map((l) => l.trim())
	.filter(Boolean);

let failed = false;
for (const file of readdirSync(dir).filter((f) => f.endsWith('.css'))) {
	const css = readFileSync(join(dir, file), 'utf8');
	const defined = new Set(
		[...css.matchAll(/(--ui-[a-z0-9-]+)\s*:/g)].map((m) => m[1]),
	);
	const missing = contract.filter((t) => !defined.has(t));
	const extra = [...defined].filter((t) => !contract.includes(t));
	const name = file.replace('.css', '');
	if (!css.includes(`[data-ui-theme='${name}']`)) {
		console.error(`${file}: does not select [data-ui-theme='${name}']`);
		failed = true;
	}
	if (missing.length) {
		console.error(`${file}: missing ${missing.join(', ')}`);
		failed = true;
	}
	if (extra.length) {
		console.error(`${file}: not in the contract ${extra.join(', ')}`);
		failed = true;
	}
}
if (failed) process.exit(1);
console.log(`themes ok: ${contract.length} tokens each`);
