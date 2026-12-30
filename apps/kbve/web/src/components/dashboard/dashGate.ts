// 'checking' is loading after sign-in, while the staff check is still out.
export type GateState = 'loading' | 'checking' | 'unauthenticated' | 'forbidden';

export interface GateCopy {
	/** What the page shows, lower case: "deployments", "your orders". */
	noun: string;
	/** Who may see it; members see their own data, staff see the cluster. */
	audience?: 'staff' | 'member';
	/** Signed-out heading when "Sign in to view <noun>" reads wrong. */
	title?: string;
	/** The service that refused a signed-in account, for the forbidden line. */
	refusedBy?: string;
}

export const LOGIN_HREF = '/login/';

export function gateText(state: GateState, c: GateCopy) {
	const staff = (c.audience ?? 'staff') === 'staff';
	switch (state) {
		case 'loading':
			return { title: `Loading ${c.noun}…`, text: '' };
		case 'checking':
			return { title: 'Checking your access…', text: '' };
		case 'unauthenticated':
			return {
				title: c.title ?? `Sign in to view ${c.noun}`,
				text: staff ? 'This page is for signed-in staff.' : 'It shows up here once you are signed in.',
			};
		case 'forbidden':
			return {
				title: 'Staff access required',
				text: `${c.refusedBy ?? 'This service'} refused this account. Ask an administrator if you need access.`,
			};
	}
}
