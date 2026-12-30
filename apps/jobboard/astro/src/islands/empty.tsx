import { EmptyState } from '@web/components/ui';

export const NoGigs = () => (
	<EmptyState
		title="No open gigs right now"
		hint="New gigs show here as soon as they are posted."
		action={{ label: 'Post a gig', href: '/post' }}
	/>
);

export const NoTalent = () => (
	<EmptyState
		title="No vetted talent listed yet"
		hint="Takers show here once their application is approved."
		action={{ label: 'Apply to join', href: '/apply' }}
	/>
);
