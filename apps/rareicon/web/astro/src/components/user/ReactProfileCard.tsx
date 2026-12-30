import { useEffect, useLayoutEffect, useState } from 'react';
import { authBridge, initSupa } from '@/lib/supa';
import { Bind, useScope, useScopeState } from '@/lib/scope';
import { profileFields, readRememberedUser, type ProfileUser } from './profileFields';

export default function ReactProfileCard() {
	const { anchor, root } = useScope();
	const [user, setUser] = useState<ProfileUser | null>(readRememberedUser);
	const [loading, setLoading] = useState(true);

	useEffect(() => {
		initSupa()
			.then(() => authBridge.getSession())
			.then((s) => setUser(s?.user ?? null))
			.catch(() => setUser(null))
			.finally(() => setLoading(false));
	}, []);

	// Until the session settles, a remembered one stays painted; switching to
	// the skeleton and back is the flicker the prepaint exists to avoid.
	const state = user ? 'ready' : loading ? 'loading' : 'anon';
	const values = user ? profileFields(user) : null;

	useScopeState(root, {
		state,
		avatar: values?.avatar ? 'yes' : 'no',
		email: values?.email ? 'yes' : 'no',
	});

	useLayoutEffect(() => {
		const img = root?.querySelector<HTMLImageElement>('img[data-avatar]');
		if (!img || !values?.avatar) return;
		img.src = values.avatar;
		img.alt = values.name;
	}, [root, values?.avatar, values?.name]);

	return (
		<>
			{anchor}
			{(['name', 'provider', 'email'] as const).map((k) => (
				<Bind key={k} root={root} name={k}>
					{values?.[k]}
				</Bind>
			))}
		</>
	);
}
