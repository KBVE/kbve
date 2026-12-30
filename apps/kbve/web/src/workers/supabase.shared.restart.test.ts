// @vitest-environment node
import 'fake-indexeddb/auto';
import { beforeAll, expect, it, vi } from 'vitest';
import { SUPABASE_ANON_KEY, SUPABASE_URL } from '@/lib/supa-config';

let connect: (evt: { ports: MessagePort[] }) => void;

beforeAll(async () => {
	vi.spyOn(console, 'log').mockImplementation(() => {});
	vi.stubGlobal('self', globalThis);
	(globalThis as any).onconnect = null;
	await import('@kbve/droid/lib/workers/supabase-shared-worker');
	connect = (globalThis as any).onconnect;
});

function ask(type: string, config?: object) {
	const { port1, port2 } = new MessageChannel();
	connect({ ports: [port2] });
	return new Promise<any>((done) => {
		port1.onmessage = ({ data }) => {
			if (data?.id !== 'q') return;
			port1.close();
			done(data);
		};
		port1.postMessage({ id: 'q', type, config });
	});
}

it('answers a tab that never sent init when it carries its config', async () => {
	expect(await ask('getSession')).toMatchObject({
		ok: false,
		error: 'Not initialized',
	});
	const res = await ask('getSession', {
		url: SUPABASE_URL,
		anonKey: SUPABASE_ANON_KEY,
	});
	expect(res).toMatchObject({ ok: true, data: { session: null } });
});
