import { useEffect, useState } from 'react';
import WebhooksPanel from '@kbve/astro/webhooks/WebhooksPanel';
import { createWebhooksClient, type WebhooksClient } from '@kbve/astro/webhooks/client';
import { getSupa, initSupa } from '../../lib/supa';

/// The same endpoints kbve.com shows, through the site's droid gateway.
export default function ReactWebhooks() {
	const [client, setClient] = useState<WebhooksClient | null>(null);
	useEffect(() => {
		initSupa()
			.then(() => {
				const gateway = getSupa();
				setClient(createWebhooksClient((fn, args) => gateway.rpc(fn, args)));
			})
			.catch(() => {});
	}, []);
	return client ? (
		<WebhooksPanel
			client={client}
			header={
				<>
					<h3 className="hm-hooks-title">Webhooks</h3>
					<p className="hm-hooks-lead">
						Your agent hears about new mail the moment it lands, instead of asking every minute. Each POST is
						signed; see <a href="/guides/webhooks/">verifying a webhook</a>.
					</p>
				</>
			}
		/>
	) : null;
}
