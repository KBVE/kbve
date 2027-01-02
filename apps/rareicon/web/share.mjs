import { readFileSync } from 'node:fs';
import { request } from 'node:http';
import { createServer } from 'node:https';
import { connect } from 'node:net';
import { homedir } from 'node:os';
import { join } from 'node:path';

const keys = process.env.KBVE_WG_DIR ?? join(homedir(), '.config/kbve/wg');
const port = Number(process.env.SHARE_PORT ?? 4433);
const site = Number(process.env.SITE_PORT ?? 4324);
const door = Number(process.env.DOOR_PORT ?? 7992);
const game = Number(process.env.GAME_PORT ?? 5011);

const upstream = (path) => {
    if (path === '/token' || path === '/version') return { port: door, path };
    if (path === '/ws' || path.startsWith('/ws?')) return { port: game, path: path.slice(3) || '/' };
    return { port: site, path };
};

const server = createServer(
    { cert: readFileSync(join(keys, 'tls.crt')), key: readFileSync(join(keys, 'tls.key')) },
    (incoming, outgoing) => {
        const to = upstream(incoming.url);
        const forwarded = request(
            {
                host: '127.0.0.1',
                port: to.port,
                path: to.path,
                method: incoming.method,
                headers: incoming.headers,
            },
            (answer) => {
                outgoing.writeHead(answer.statusCode, answer.headers);
                answer.pipe(outgoing);
            },
        );
        forwarded.on('error', (error) => {
            outgoing.writeHead(502).end(`share: nothing answered on ${to.port}: ${error.code}\n`);
        });
        incoming.pipe(forwarded);
    },
);

server.on('upgrade', (incoming, socket, head) => {
    const to = upstream(incoming.url);
    const pipe = connect(to.port, '127.0.0.1', () => {
        const headers = Object.entries(incoming.headers)
            .map(([name, value]) => `${name}: ${value}`)
            .join('\r\n');
        pipe.write(`${incoming.method} ${to.path} HTTP/1.1\r\n${headers}\r\n\r\n`);
        pipe.write(head);
        socket.pipe(pipe).pipe(socket);
    });
    pipe.on('error', () => socket.destroy());
    socket.on('error', () => pipe.destroy());
});

server.listen(port, '0.0.0.0', () => {
    console.log(`share: https on :${port} -> site :${site}, door :${door}, game :${game}`);
});
