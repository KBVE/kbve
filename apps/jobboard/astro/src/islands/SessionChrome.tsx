import { DevBanner } from '@web/components/DevBanner';
import { PostAuthGate } from '@web/components/PostAuthGate';
import { SessionWatch } from '@web/components/SessionWatch';

const go = (to: string) => location.assign(to);

/** Once per page: the session's side effects, the post-sign-in redirect and the dev banner. */
export function SessionChrome({ pathname }: { pathname: string }) {
	return (
		<>
			<SessionWatch />
			<PostAuthGate pathname={pathname} go={go} />
			<DevBanner />
		</>
	);
}
