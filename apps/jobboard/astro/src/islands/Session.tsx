import { ApplyPage } from '@web/routes/apply';
import { DashboardPage } from '@web/routes/dashboard';
import { LoginPanel } from '@web/routes/login';
import { PostGigPage } from '@web/routes/post-gig';
import { withApp } from './app';
import { SessionChrome } from './SessionChrome';

export const Login = withApp(function Login() {
	return (
		<>
			<SessionChrome pathname="/login" />
			<LoginPanel />
		</>
	);
});

export const Dashboard = withApp(function Dashboard() {
	return (
		<>
			<SessionChrome pathname="/dashboard" />
			<DashboardPage />
		</>
	);
});

export const PostGig = withApp(PostGigPage);
export const Apply = withApp(ApplyPage);
