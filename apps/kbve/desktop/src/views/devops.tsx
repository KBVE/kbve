import { useEffect, useState } from 'react';
import { DevOpsLayout } from '../components/settings/devops/DevOpsLayout';
import { ToggleSwitch } from '../components/ToggleSwitch';
import { TerminalView } from './terminal';
import { commands } from '../bindings';

function VoiceToggle() {
	const [voiceEnabled, setVoiceEnabled] = useState(false);

	useEffect(() => {
		void commands
			.agentVoiceIsEnabled()
			.then(setVoiceEnabled)
			.catch(() => undefined);
	}, []);

	const toggleVoice = (checked: boolean) => {
		setVoiceEnabled(checked);
		void commands.agentVoiceSetEnabled(checked).catch(() => undefined);
	};

	return (
		<label
			className="flex items-center gap-3 text-sm"
			style={{ color: 'var(--color-muted)' }}
			title="Amy speaks merges, failed pipelines, conflicts and agent starts: in her Discord queue while she runs there, else on this machine. Lines are in voice_lines.txt.">
			Voice announcements
			<ToggleSwitch
				checked={voiceEnabled}
				onChange={toggleVoice}
				label="Voice announcements"
			/>
		</label>
	);
}

export function DevOpsView() {
	return <DevOpsLayout terminal={<TerminalView />} toolbar={<VoiceToggle />} />;
}
