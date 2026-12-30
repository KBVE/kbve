import { Alerts, DashProvider, usePollAlerts } from '@kbve/dash/react';
import '@kbve/dash/react/alerts.css';
import { sessionDashGet } from './dashClient';
import './reactDash.css';

function PolledAlerts() {
	usePollAlerts();
	return <Alerts />;
}

export default function ReactAlerts() {
	return (
		<DashProvider get={sessionDashGet}>
			<PolledAlerts />
		</DashProvider>
	);
}
