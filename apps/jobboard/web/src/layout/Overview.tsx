import { Stack, Text, Button } from '@kbve/astro/ui';
import { useAuth } from '../lib/auth';
import { Panel } from '../ui/Panel';

export function Overview({
	username,
	onGoJobs,
}: {
	username: string;
	onGoJobs: () => void;
}) {
	const { user } = useAuth();
	return (
		<Stack gap="lg">
			<Panel gradient="hero" glow radius={24} pad={28}>
				<Stack gap="xs">
					<Text variant="display" weight="bold" style={{ color: '#fff' }}>
						Hello {username}!
					</Text>
					<Text variant="body" style={{ color: 'rgba(255,255,255,0.85)' }}>
						Your applications, your gigs and their applicants are under My Jobs.
					</Text>
				</Stack>
			</Panel>
			<Stack direction="row" wrap gap="sm">
				<Button title="My Jobs" onClick={onGoJobs} />
				<Button
					title="Browse gigs"
					variant="secondary"
					onClick={() => location.assign('/gigs')}
				/>
				{user?.can_post ? (
					<Button
						title="Post a gig"
						variant="secondary"
						onClick={() => location.assign('/post')}
					/>
				) : null}
			</Stack>
		</Stack>
	);
}
