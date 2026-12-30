import { useEffect, useState } from 'react';
import { commands } from '../bindings';
import { SettingsCard } from '../components/SettingsCard';
import { SettingsRow } from '../components/SettingsRow';
import { ToggleSwitch } from '../components/ToggleSwitch';
import { useSettingsStore } from '../stores/settings';
import { DisplaySettings } from './displaySettings';

export function AppSettings() {
	return (
		<>
			<SettingsCard title="Startup">
				<SettingsRow
					label="Launch at login"
					description="Automatically start the app when you log in">
					<LaunchToggle />
				</SettingsRow>
				<SettingsRow
					label="Start minimized"
					description="Start the app in the system tray">
					<MinimizedToggle />
				</SettingsRow>
			</SettingsCard>

			<DisplaySettings />

			<SettingsCard title="Language">
				<SettingsRow
					label="Interface language"
					description="Choose the display language">
					<LanguageSelect />
				</SettingsRow>
			</SettingsCard>

			<SettingsCard title="Privacy">
				<SettingsRow
					label="Send error reports"
					description="When something breaks, tells KBVE where in the code. Never what you say or type.">
					<ErrorReportsToggle />
				</SettingsRow>
			</SettingsCard>
		</>
	);
}

function LanguageSelect() {
	const setLanguage = useSettingsStore((s) => s.setLanguage);
	return (
		<select
			className="ui-control"
			defaultValue={useSettingsStore.getState().language}
			onChange={(e) => setLanguage(e.target.value)}>
			<option value="en">English</option>
		</select>
	);
}

function ErrorReportsToggle() {
	const [on, setOn] = useState<boolean | null>(null);
	useEffect(() => {
		commands.errorReportsEnabled().then(setOn, () => {});
	}, []);
	if (on === null) return null;
	return (
		<ToggleSwitch
			label="Send error reports"
			checked={on}
			onChange={(next) => {
				setOn(next);
				void commands.setErrorReportsEnabled(next);
			}}
		/>
	);
}

function LaunchToggle() {
	const setLaunchAtLogin = useSettingsStore((s) => s.setLaunchAtLogin);
	return (
		<ToggleSwitch
			checked={useSettingsStore.getState().launchAtLogin}
			onChange={setLaunchAtLogin}
		/>
	);
}

function MinimizedToggle() {
	const setStartMinimized = useSettingsStore((s) => s.setStartMinimized);
	return (
		<ToggleSwitch
			checked={useSettingsStore.getState().startMinimized}
			onChange={setStartMinimized}
		/>
	);
}
