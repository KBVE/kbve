import { describe, it, expect, beforeAll, afterAll } from 'vitest';
import { execSync } from 'node:child_process';
import {
	CONTAINER_NAME,
	dockerExec,
	dockerExecSafe,
	httpPostJson,
} from './helpers/docker';

/**
 * The one thing the image exists to do, and the one thing nothing tested.
 *
 * `functional.spec.ts` proves aria2 answers JSON-RPC and that http.server
 * serves a file, separately. It never makes aria2 fetch anything, so an
 * aria2 that accepts `addUri` and then writes nothing — a broken --dir, a
 * read-only /downloads, a build that dropped TLS or the HTTP backend — passes
 * every existing test.
 *
 * The two halves are wired together here the way the Deployment wires them:
 * http.server serves a payload, aria2 pulls it over localhost into the shared
 * /downloads, and the bytes are compared end to end.
 */

// Deliberately NOT 6800/8080. functional.spec.ts drives aria2c and
// http.server on those, and both specs start their process with `docker exec
// -d` and no retry -- so whichever ran second found the port still in TIME_WAIT
// from the other's teardown, exited immediately, and every one of its tests
// failed against a server that was never listening. Separate ports keep the two
// files independent of each other's ordering and cleanup.
const RPC_PORT = 6801;
const FILE_PORT = 8081;
const RPC = `http://localhost:${RPC_PORT}/jsonrpc`;
const SRC_DIR = '/tmp/e2e-src';
const DEST_DIR = '/downloads';
const PAYLOAD = 'payload.bin';
const PAYLOAD_BYTES = 1024 * 1024;

function killByName(pattern: string): void {
	try {
		execSync(
			`docker exec ${CONTAINER_NAME} sh -c "pkill -f '${pattern}' 2>/dev/null || true"`,
			{ stdio: 'ignore' },
		);
	} catch {
		/* noop */
	}
}

function rpc(method: string, params: unknown[] = []): Record<string, unknown> {
	const body = JSON.stringify({
		jsonrpc: '2.0',
		id: 'e2e',
		method,
		params,
	});
	const r = httpPostJson(RPC, body);
	expect(r.exitCode, `${method} failed: ${r.stderr}`).toBe(0);
	return JSON.parse(r.stdout);
}

/** sha256 of a file inside the container, via the packaged python3. */
function sha256(path: string): string {
	const py = [
		'import hashlib, sys',
		`h = hashlib.sha256(open('${path}','rb').read()).hexdigest()`,
		'sys.stdout.write(h)',
	].join('; ');
	return dockerExec(`python3 -c "${py}"`);
}

async function waitForStatus(
	gid: string,
	wanted: string[],
	timeoutMs = 30_000,
): Promise<string> {
	const deadline = Date.now() + timeoutMs;
	let last = 'unknown';
	while (Date.now() < deadline) {
		const res = rpc('aria2.tellStatus', [gid, ['status', 'errorMessage']]);
		const result = res['result'] as Record<string, string> | undefined;
		if (result) {
			last = result['status'];
			if (wanted.includes(last)) return last;
		}
		await new Promise((r) => setTimeout(r, 250));
	}
	throw new Error(`gid ${gid} stayed '${last}', never reached ${wanted.join('|')}`);
}

describe('Download — aria2 fetches through the file server', () => {
	let sourceHash = '';

	beforeAll(async () => {
		// Scoped to this spec's ports so a stale process from a previous run
		// goes, without touching functional.spec.ts's pair on 6800/8080.
		killByName(`rpc-listen-port=${RPC_PORT}`);
		killByName(`http.server ${FILE_PORT}`);

		// A payload big enough to be a real transfer rather than one packet,
		// and deterministic so the comparison means something.
		dockerExec(`sh -c "mkdir -p ${SRC_DIR}"`);
		dockerExec(
			`sh -c "head -c ${PAYLOAD_BYTES} /dev/urandom > ${SRC_DIR}/${PAYLOAD}"`,
		);
		sourceHash = sha256(`${SRC_DIR}/${PAYLOAD}`);

		execSync(
			`docker exec -d ${CONTAINER_NAME} python3 -m http.server ${FILE_PORT} --bind 0.0.0.0 --directory ${SRC_DIR}`,
			{ stdio: 'ignore' },
		);
		execSync(
			`docker exec -d ${CONTAINER_NAME} aria2c --enable-rpc=true --rpc-listen-all=true --rpc-listen-port=${RPC_PORT} --rpc-allow-origin-all=true --dir=${DEST_DIR}`,
			{ stdio: 'ignore' },
		);

		// Both are backgrounded; wait for the RPC to answer before any test runs.
		const deadline = Date.now() + 15_000;
		while (Date.now() < deadline) {
			const r = httpPostJson(
				RPC,
				'{"jsonrpc":"2.0","id":"probe","method":"aria2.getVersion"}',
			);
			if (r.exitCode === 0) break;
			await new Promise((res) => setTimeout(res, 250));
		}
	});

	afterAll(() => {
		killByName(`rpc-listen-port=${RPC_PORT}`);
		killByName(`http.server ${FILE_PORT}`);
		try {
			dockerExec(
				`sh -c "rm -rf ${SRC_DIR} ${DEST_DIR}/${PAYLOAD} ${DEST_DIR}/missing.bin ${DEST_DIR}/*.aria2"`,
			);
		} catch {
			/* noop */
		}
	});

	it('downloads a file into the shared directory, byte for byte', async () => {
		const added = rpc('aria2.addUri', [
			[`http://localhost:${FILE_PORT}/${PAYLOAD}`],
			{ out: PAYLOAD },
		]);
		const gid = added['result'] as string;
		expect(gid, 'addUri returned no gid').toBeTruthy();

		const status = await waitForStatus(gid, ['complete', 'error']);
		expect(status).toBe('complete');

		// The file is on disk, the right size, and the same bytes -- not a
		// truncated or empty file that `complete` alone would not rule out.
		const size = dockerExec(
			`sh -c "wc -c < ${DEST_DIR}/${PAYLOAD}"`,
		).trim();
		expect(Number(size)).toBe(PAYLOAD_BYTES);
		expect(sha256(`${DEST_DIR}/${PAYLOAD}`)).toBe(sourceHash);
	});

	it('reports a download that 404s as an error, not a silent empty file', async () => {
		const added = rpc('aria2.addUri', [
			[`http://localhost:${FILE_PORT}/missing.bin`],
			{ out: 'missing.bin' },
		]);
		const gid = added['result'] as string;

		const status = await waitForStatus(gid, ['complete', 'error']);
		expect(status).toBe('error');

		const res = rpc('aria2.tellStatus', [gid, ['status', 'errorMessage']]);
		const result = res['result'] as Record<string, string>;
		expect(result['errorMessage'] ?? '').not.toBe('');

		// A provisioning step that reads the directory must not find a
		// zero-byte file standing in for the image it asked for.
		const present = dockerExecSafe(
			`sh -c "test -f ${DEST_DIR}/missing.bin"`,
		);
		expect(present.exitCode, 'a failed download left a file behind').not.toBe(0);
	});

	it('accounts for the transfer in global stats', () => {
		const res = rpc('aria2.getGlobalStat');
		const result = res['result'] as Record<string, string>;
		expect(Number(result['numStopped'])).toBeGreaterThan(0);
	});
});
