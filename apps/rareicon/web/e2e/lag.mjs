// A TCP relay that holds every byte back, so a suite on one machine can play
// against a server the other side of an ocean.
//
// Why this and not `tc netem` in the container: the number under test is how
// far a body slides after a key is released, and that number is a function of
// the round trip the client measures. netem needs NET_ADMIN and a Linux host,
// and the published server image is linux/amd64 -- on an Apple laptop that is
// the game server running under emulation, and an image whose protocol id is
// whatever the last release had rather than what the tree says. A relay in
// front of a server built from the tree has neither problem, costs no
// privileges, and delays the same TCP the deployed WebSocket runs over.
//
// What it does not model: loss, reordering, and a path that changes under you.
// For those, netem is still the right tool -- see README.md.
//
// Ordering is preserved on purpose. Jitter here moves a chunk's release later,
// never before the chunk in front of it, because TCP would not hand the
// application a reordered stream either.

import net from 'node:net';
import http from 'node:http';

/// One-way delay in milliseconds, so the round trip is twice this. 55 is about
/// what a US client pays to reach Hetzner in Germany.
///
/// Mutable, and settable over the control port below, because the comparison
/// the suite is for -- the same measurement on a short link and a long one --
/// is two profiles in one run. Restarting the relay between them would drop the
/// socket, and a reconnect is its own five seconds of nothing to measure.
let lag = Number(process.env['RAREICON_LAG_MS'] ?? 55);

/// Peak extra delay on a chunk, uniform in [0, jitter].
let jitter = Number(process.env['RAREICON_JITTER_MS'] ?? 8);

/// Where the suite asks for a profile: `GET /lag`, or `POST /lag?ms=0&jitter=0`.
const CONTROL = Number(process.env['RAREICON_LAG_CONTROL'] ?? 7994);

/// `listen:upstream` pairs. The defaults are the two ports `play.astro` names
/// for a server on this machine, forwarded to where the real one is told to
/// listen instead.
const PAIRS = (process.env['RAREICON_LAG_PAIRS'] ?? '5011:5031,7992:7993')
	.split(',')
	.map((pair) => pair.trim())
	.filter(Boolean)
	.map((pair) => {
		const [from, to] = pair.split(':').map(Number);
		if (!from || !to) throw new Error(`RAREICON_LAG_PAIRS holds a bad pair: ${pair}`);
		return { from, to };
	});

/// Releases what it is given no earlier than the last thing it released, so a
/// jittered chunk queues behind its predecessor rather than overtaking it.
const delayed = (deliver) => {
	let released = 0;
	let pending = 0;
	let finish = null;

	const at = () => {
		const wait = lag + Math.random() * jitter;
		released = Math.max(released, Date.now() + wait);
		return released - Date.now();
	};

	return {
		send(chunk) {
			pending += 1;
			setTimeout(() => {
				deliver(chunk);
				pending -= 1;
				if (pending === 0 && finish) finish();
			}, at());
		},
		// The close travels the wire too: a socket shut the instant the last
		// byte was handed over would cut off what is still in flight.
		end(done) {
			finish = done;
			if (pending === 0) setTimeout(done, at());
		},
	};
};

for (const { from, to } of PAIRS) {
	net
		.createServer((downstream) => {
			const upstream = net.createConnection({ host: '127.0.0.1', port: to });
			downstream.setNoDelay(true);
			upstream.setNoDelay(true);

			const out = delayed((chunk) => upstream.write(chunk));
			const back = delayed((chunk) => downstream.write(chunk));

			downstream.on('data', (chunk) => out.send(chunk));
			upstream.on('data', (chunk) => back.send(chunk));

			downstream.on('end', () => out.end(() => upstream.end()));
			upstream.on('end', () => back.end(() => downstream.end()));

			// A refused upstream is the server not being up yet, which is the
			// one failure worth seeing on stdout: everything else here is a
			// browser closing a socket it is done with.
			upstream.on('error', (error) => {
				if (error.code === 'ECONNREFUSED') {
					console.error(`lag: nothing listening on ${to}`);
				}
				downstream.destroy();
			});
			downstream.on('error', () => upstream.destroy());
		})
		.listen(from, '127.0.0.1', () => {
			console.log(`lag: ${from} -> ${to} at ${lag}ms +${jitter}ms jitter each way`);
		});
}

// A byte already queued keeps the delay it was queued with: shortening the link
// cannot un-send what is in flight, and a profile change that reordered the
// stream would break the connection rather than speed it up.
http
	.createServer((request, response) => {
		const url = new URL(request.url ?? '/', `http://127.0.0.1:${CONTROL}`);
		if (url.pathname !== '/lag') {
			response.writeHead(404).end();
			return;
		}
		if (request.method === 'POST') {
			const ms = Number(url.searchParams.get('ms'));
			const spread = Number(url.searchParams.get('jitter'));
			if (Number.isFinite(ms)) lag = Math.max(0, ms);
			if (Number.isFinite(spread)) jitter = Math.max(0, spread);
			console.log(`lag: now ${lag}ms +${jitter}ms jitter each way`);
		}
		response
			.writeHead(200, { 'content-type': 'application/json' })
			.end(JSON.stringify({ ms: lag, jitter }));
	})
	.listen(CONTROL, '127.0.0.1', () => {
		console.log(`lag: control on ${CONTROL}`);
	});
