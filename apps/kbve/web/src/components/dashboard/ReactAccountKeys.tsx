import { useEffect, useState } from 'react';
import ApiKeysPanel from '@kbve/astro/apikeys/ApiKeysPanel';
import { createApiKeysClient, scopesFor } from '@kbve/astro/apikeys/client';
import { useSession } from '@kbve/astro/auth/useSession';
import { getSupa } from '@/lib/supa';
import { staffPermissions } from './staffPermissions';

// The same keys herbmail.com shows on its profile, from the same shared panel
// and database functions; here with every scope KBVE offers, staff ones to staff.
const client = createApiKeysClient((fn, args) => getSupa().rpc(fn, args));

export default function ReactAccountKeys() {
	const { authenticated, userId } = useSession();
	const [perms, setPerms] = useState(0);
	useEffect(() => {
		if (!authenticated) return;
		let live = true;
		void staffPermissions().then((p) => live && setPerms(p));
		return () => {
			live = false;
			setPerms(0);
		};
	}, [authenticated, userId]);
	if (!authenticated) return null;
	const scopes = scopesFor(perms);
	return (
		<ApiKeysPanel
			client={client}
			scopes={scopes}
			className="ac-card ac-keys"
			header={
				<>
					<h3 className="ac-card__title">API keys</h3>
					<p className="ac-keys__lead">
						Long-lived keys for your scripts and agents. Each acts as you within the scopes you give it, on
						kbve.com and herbmail.com alike, until you revoke it.
					</p>
				</>
			}
		/>
	);
}
