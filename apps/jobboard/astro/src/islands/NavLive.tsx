import { useAuth } from '@web/lib/auth';
import { bootSession } from './boot';
import { NavView } from './NavView';
import { withQuery } from './query';
import { SessionChrome } from './SessionChrome';

bootSession();

export const NavLive = withQuery(function NavLive({
	pathname,
}: {
	pathname: string;
}) {
	return (
		<>
			<SessionChrome pathname={pathname} />
			<NavView pathname={pathname} auth={useAuth()} />
		</>
	);
});
