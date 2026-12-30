import { DashProvider, RowsTelemetry, usePollRowsTelemetry } from '@kbve/dash/react';
import '@kbve/dash/react/rows-telemetry.css';
import { sessionDashGet } from './dashClient';
import './reactDash.css';

function PolledRowsTelemetry() {
	usePollRowsTelemetry();
	return <RowsTelemetry />;
}

export default function ReactRowsTelemetry() {
	return (
		<DashProvider get={sessionDashGet}>
			<PolledRowsTelemetry />
		</DashProvider>
	);
}
