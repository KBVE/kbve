import { useEffect } from 'react';
import { $auth } from '@kbve/droid';
import { reconcileCache } from '../lib/loginReadiness';
import { setObservUserId } from '../lib/observ';
import { queryClient } from '../lib/queryClient';

// Observ's user id and the query cache follow the signed-in account. Renders nothing.
export function SessionWatch() {
	useEffect(() => {
		let lastId = '';
		return $auth.subscribe(({ tone, id }) => {
			if (tone === 'loading') return;
			const uid = tone === 'auth' ? id : '';
			if (uid === lastId) return;
			const signedOut = lastId !== '' && uid === '';
			lastId = uid;
			setObservUserId(uid || undefined);
			if (signedOut) queryClient.clear();
			else if (uid)
				void reconcileCache(uid).then((r) => {
					if (r === 'cleared') queryClient.clear();
				});
		});
	}, []);
	return null;
}
