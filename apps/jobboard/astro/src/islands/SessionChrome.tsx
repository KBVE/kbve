import { DevBanner } from '@web/components/DevBanner';
import { PostAuthGate } from '@web/components/PostAuthGate';
import { SessionWatch } from '@web/components/SessionWatch';

const go = (to: string) => location.assign(to);

export function SessionChrome({ pathname }: { pathname: string }) {
	return (
		<>
			<SessionWatch />
			<PostAuthGate pathname={pathname} go={go} />
			<DevBanner />
		</>
	);
}
