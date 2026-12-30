import WebhooksPanel from '@kbve/astro/webhooks/WebhooksPanel';
import { createWebhooksClient } from '@kbve/astro/webhooks/client';
import { useSession } from '@kbve/astro/auth/useSession';
import { getSupa } from '@/lib/supa';

// The same endpoints herbmail.com shows, from the same shared panel.
const client = createWebhooksClient((fn, args) => getSupa().rpc(fn, args));

export default function ReactAccountWebhooks() {
	const { authenticated } = useSession();
	if (!authenticated) return null;
	return (
		<WebhooksPanel
			client={client}
			className="ac-card ac-keys"
			header={
				<>
					<h3 className="ac-card__title">Webhooks</h3>
					<p className="ac-keys__lead">
						Signed POSTs to your endpoints when mail arrives, sends or fails, so scripts and agents react
						instead of polling.
					</p>
				</>
			}
		/>
	);
}
