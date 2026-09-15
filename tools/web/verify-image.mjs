#!/usr/bin/env node
// Boots a built web-game image and fails on a response the bundle cannot run
// from. This is the check the image build itself cannot do: nginx starts and
// serves bytes whatever the config says, and every failure here is silent at
// build time and total at runtime.
//
//   node tools/web/verify-image.mjs <image-ref> <dist-dir>
//
// Cross-origin isolation is the reason this exists. A bundle built with shared
// memory has no single-threaded fallback, so without COOP/COEP the module will
// not instantiate at all -- and nginx resets inherited `add_header` directives
// in any location block that declares one of its own, so the headers can be
// correct on / and missing on /pkg with nothing to show for it but a game that
// refuses to start.

import { execFileSync } from 'node:child_process';
import { readdirSync, statSync } from 'node:fs';
import path from 'node:path';

const [imageRef, distDir] = process.argv.slice(2);
if (!imageRef || !distDir) {
	console.error('usage: node tools/web/verify-image.mjs <image-ref> <dist-dir>');
	process.exit(2);
}

const CONTAINER = `verify-${process.pid}`;
const failures = [];

function docker(args, opts = {}) {
	return execFileSync('docker', args, { encoding: 'utf8', ...opts }).trim();
}

// Which port to talk to is discovered rather than declared, because the base
// image contributes its own EXPOSE -- nginx carries 80 whether or not the
// config listens on it -- so the only honest answer is whichever one serves.
function exposedPorts() {
	const raw = docker(['image', 'inspect', '--format', '{{json .Config.ExposedPorts}}', imageRef]);
	const ports = Object.keys(JSON.parse(raw) ?? {})
		.filter((p) => p.endsWith('/tcp'))
		.map((p) => Number(p.split('/')[0]));
	if (ports.length === 0) throw new Error(`${imageRef} exposes no TCP port`);
	return ports;
}

function hostPortFor(containerPort) {
	const mapping = docker(['port', CONTAINER, `${containerPort}/tcp`]);
	const line = mapping.split('\n').find((l) => l.includes(':'));
	if (!line) throw new Error(`no host mapping for ${containerPort}`);
	return Number(line.trim().split(':').pop());
}

// The wasm and its glue are named by the project, so they are discovered rather
// than assumed: this script is the whole lane's, not one game's.
function findUnder(dir, ext) {
	const root = path.join(distDir, dir);
	let entries;
	try {
		entries = readdirSync(root);
	} catch {
		return null;
	}
	const hit = entries.find((e) => e.endsWith(ext) && statSync(path.join(root, e)).isFile());
	return hit ? `${dir}/${hit}` : null;
}

function check(label, ok, detail = '') {
	if (ok) {
		console.log(`  ok    ${label}`);
	} else {
		console.log(`  FAIL  ${label}${detail ? ` -- ${detail}` : ''}`);
		failures.push(label);
	}
}

async function resolveBase(candidates, timeoutMs = 30_000) {
	const deadline = Date.now() + timeoutMs;
	while (Date.now() < deadline) {
		for (const base of candidates) {
			try {
				const res = await fetch(`${base}/healthz`);
				if (res.ok) return base;
			} catch {
				// The container is still coming up, or nothing listens here.
			}
		}
		await new Promise((r) => setTimeout(r, 500));
	}
	throw new Error(
		`${imageRef} never answered /healthz on any of ${candidates.join(', ')} within ${timeoutMs}ms`,
	);
}

const ISOLATION = {
	'cross-origin-opener-policy': 'same-origin',
	'cross-origin-embedder-policy': 'require-corp',
	'cross-origin-resource-policy': 'same-origin',
};

function checkIsolation(where, res) {
	for (const [header, want] of Object.entries(ISOLATION)) {
		const got = res.headers.get(header);
		check(`${where} sends ${header}: ${want}`, got === want, `got ${got ?? 'nothing'}`);
	}
}

const ports = exposedPorts();
const wasm = findUnder('pkg', '.wasm');
const glue = findUnder('pkg', '.js');

try {
	docker(['rm', '-f', CONTAINER], { stdio: 'ignore' });
} catch {
	// Nothing to clean up.
}

console.log(`Verifying ${imageRef}, exposing ${ports.join(', ')}`);
docker(['run', '-d', '--name', CONTAINER, '-P', imageRef], { stdio: 'pipe' });

let base;
try {
	base = await resolveBase(ports.map((p) => `http://127.0.0.1:${hostPortFor(p)}`));
	console.log(`Serving from ${base}`);

	const index = await fetch(`${base}/`);
	check('/ responds 200', index.status === 200, `got ${index.status}`);
	check(
		'/ is html',
		(index.headers.get('content-type') ?? '').startsWith('text/html'),
		index.headers.get('content-type') ?? 'nothing',
	);
	checkIsolation('/', index);

	if (wasm) {
		const res = await fetch(`${base}/${wasm}`);
		check(`/${wasm} responds 200`, res.status === 200, `got ${res.status}`);
		check(
			`/${wasm} is application/wasm`,
			res.headers.get('content-type') === 'application/wasm',
			res.headers.get('content-type') ?? 'nothing',
		);
		// The one that nginx's add_header inheritance reset would break.
		checkIsolation(`/${wasm}`, res);
	} else {
		check('a wasm module exists under pkg/', false, `nothing matching pkg/*.wasm in ${distDir}`);
	}

	// gzip_static, proven by asking for a file large enough to have been
	// precompressed. A bundle served raw costs the pod the compression of tens
	// of megabytes on every cold load.
	if (glue) {
		const res = await fetch(`${base}/${glue}`, { headers: { 'accept-encoding': 'gzip' } });
		check(
			`/${glue} is served precompressed`,
			res.headers.get('content-encoding') === 'gzip',
			res.headers.get('content-encoding') ?? 'no content-encoding',
		);
	}

	// An SPA fallback that answers for a missing asset hands bevy an HTML
	// document where it asked for a mesh, which surfaces as a decode error
	// somewhere far away from the missing file.
	const missing = await fetch(`${base}/assets/__does-not-exist__.glb`);
	check('a missing asset 404s rather than falling back to index.html', missing.status === 404, `got ${missing.status}`);
} finally {
	try {
		console.log(docker(['logs', '--tail', '20', CONTAINER], { stdio: 'pipe' }));
	} catch {
		// Logs are a convenience; losing them must not mask the result.
	}
	try {
		docker(['rm', '-f', CONTAINER], { stdio: 'ignore' });
	} catch {
		// Already gone.
	}
}

if (failures.length > 0) {
	console.error(`\n${failures.length} check(s) failed; ${imageRef} was not pushed.`);
	process.exit(1);
}
console.log(`\n${imageRef} serves the bundle correctly.`);
