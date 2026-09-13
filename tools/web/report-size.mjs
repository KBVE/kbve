#!/usr/bin/env node
// What a player actually downloads, as opposed to what `du` reports.
//
//   node tools/web/report-size.mjs <dist-dir> [startup-budget-MB]
//
// Two numbers were leading us astray. itch serves through Cloudflare with
// `content-encoding: gzip`, so the bytes on the wire are a fraction of the
// bytes on disk -- kbve-mmorpg's wasm is 65MB as built and 13MB as delivered.
// And bevy fetches assets on demand, so the tree beside index.html is an upper
// bound on what any one session pulls, not a download.
//
// Reporting `du -sh dist` therefore overstated the problem by roughly five
// times, and a plan built on it would have optimised the wrong thing. (It did:
// wasm-opt -Oz cuts the module 25% on disk and makes the *compressed* transfer
// ~800KB larger. Measured, not assumed. Do not add it back without numbers.)
//
// The startup figure is the one worth defending: index.html, the JS glue and
// the wasm are fetched before anything can render, and every player pays them.

import { createReadStream } from 'node:fs';
import { readdir, stat } from 'node:fs/promises';
import { createGzip } from 'node:zlib';
import { pipeline } from 'node:stream/promises';
import path from 'node:path';

const dist = process.argv[2] ?? 'dist';
const budgetMb = Number(process.argv[3] ?? 0);

const mb = (n) => `${(n / 1024 / 1024).toFixed(1)}MB`;

/** Gzip a file without holding it in memory; a 65MB wasm does not need to be. */
async function gzipped(file) {
	let total = 0;
	const counter = new (await import('node:stream')).Writable({
		write(chunk, _enc, cb) {
			total += chunk.length;
			cb();
		},
	});
	await pipeline(createReadStream(file), createGzip({ level: 6 }), counter);
	return total;
}

async function walk(dir) {
	const out = [];
	for (const entry of await readdir(dir, { withFileTypes: true })) {
		const full = path.join(dir, entry.name);
		if (entry.isDirectory()) out.push(...(await walk(full)));
		else if (entry.isFile()) out.push(full);
	}
	return out;
}

const files = await walk(dist);
if (!files.length) {
	console.log(`::error::${dist} is empty`);
	process.exit(1);
}

const rows = [];
for (const file of files) {
	const raw = (await stat(file)).size;
	// Only the large files justify the CPU; the rest are rounding.
	const wire = raw > 64 * 1024 ? await gzipped(file) : raw;
	rows.push({ rel: path.relative(dist, file), raw, wire });
}

const sum = (key) => rows.reduce((n, r) => n + r[key], 0);

// Everything fetched before the first frame can be drawn.
const isStartup = (rel) => rel === 'index.html' || rel.startsWith('pkg/');
const startup = rows.filter((r) => isStartup(r.rel));
const startupWire = startup.reduce((n, r) => n + r.wire, 0);

console.log(`::notice::on disk ${mb(sum('raw'))}, compressed ${mb(sum('wire'))} (whole tree)`);
console.log(`::notice::startup download ${mb(startupWire)} — index.html + pkg/, paid by every player`);

console.log('largest, by delivered size:');
for (const r of rows.sort((a, b) => b.wire - a.wire).slice(0, 8)) {
	console.log(`  ${mb(r.wire).padStart(8)}  (${mb(r.raw).padStart(8)} raw)  ${r.rel}`);
}

if (budgetMb > 0 && startupWire > budgetMb * 1024 * 1024) {
	console.log(
		`::error::startup download ${mb(startupWire)} exceeds the ${budgetMb}MB budget. ` +
			`Either land the size or raise the budget deliberately.`,
	);
	process.exit(1);
}
