import { useEffect, useState } from 'react';
import ApiKeysPanel from '@kbve/astro/apikeys/ApiKeysPanel';
import { createApiKeysClient, type ApiKeysClient } from '@kbve/astro/apikeys/client';
import { getSupa, initSupa } from '../../lib/supa';

/// Keys go through the same droid gateway the rest of the site uses, as the
/// signed-in user; the panel hides itself until the database has keys.
export default function ReactApiKeys() {
	const [client, setClient] = useState<ApiKeysClient | null>(null);
	useEffect(() => {
		initSupa()
			.then(() => {
				const gateway = getSupa();
				setClient(createApiKeysClient((fn, args) => gateway.rpc(fn, args)));
			})
			.catch(() => {});
	}, []);
	return client ? <ApiKeysPanel client={client} scopes={['mail:read', 'mail:send']} /> : null;
}
