import React, { useEffect, useState } from 'react';
import { commands, ZonosSpeaker, ZonosVoice } from '@/bindings';
import { SettingsGroup } from '../../ui/SettingsGroup';

const SLIDERS: {
	key: 'calm' | 'room' | 'pace';
	label: string;
	min: number;
	max: number;
	hint: string;
}[] = [
	{ key: 'calm', label: 'Calm', min: 0, max: 8, hint: '0 is her own mood' },
	{ key: 'room', label: 'Room', min: -4, max: 6, hint: 'phone to studio' },
	{ key: 'pace', label: 'Pace', min: -3, max: 3, hint: 'slower to faster' },
];

/** Amy's ZONOS3 voice: saved to voice.json, which the app reads on every line. */
export const ZonosVoiceCard: React.FC = () => {
	const [voice, setVoice] = useState<ZonosVoice | null>(null);
	const [saved, setSaved] = useState<ZonosVoice | null>(null);
	const [speakers, setSpeakers] = useState<ZonosSpeaker[]>([]);
	const [note, setNote] = useState<string | null>(null);

	useEffect(() => {
		void commands.getZonosVoice().then((v) => {
			setVoice(v);
			setSaved(v);
		});
		void commands.getZonosSpeakers().then((res) => {
			if (res.status === 'ok') setSpeakers(res.data);
			else setNote(`Voices unavailable: ${res.error}`);
		});
	}, []);

	if (!voice) return null;

	const dirty = JSON.stringify(voice) !== JSON.stringify(saved);

	const save = async () => {
		const res = await commands.setZonosVoice(voice);
		if (res.status === 'ok') {
			setSaved(voice);
			setNote('Saved');
		} else setNote(res.error);
	};

	return (
		<SettingsGroup
			title="Amy's voice"
			description="ZONOS3 on the built-in engine. Changes apply from her next line.">
			<div className="flex flex-col gap-5">
				<label className="flex items-center justify-between gap-6">
					<span className="text-body">Voice</span>
					<select
						className="ui-control"
						value={voice.voice}
						onChange={(e) =>
							setVoice({ ...voice, voice: e.target.value })
						}>
						{speakers.length === 0 && (
							<option value={voice.voice}>{voice.voice}</option>
						)}
						{speakers.map((s) => (
							<option key={s.id} value={s.id}>
								{s.label}
							</option>
						))}
					</select>
				</label>

				{SLIDERS.map((s) => (
					<label key={s.key} className="flex flex-col gap-1.5">
						<span className="flex items-center justify-between">
							<span className="text-body">{s.label}</span>
							<span className="text-caption text-mid-gray">
								{voice[s.key] > 0 && s.key !== 'calm' ? '+' : ''}
								{voice[s.key]} ({s.hint})
							</span>
						</span>
						<input
							type="range"
							min={s.min}
							max={s.max}
							step={0.5}
							value={voice[s.key]}
							onChange={(e) =>
								setVoice({
									...voice,
									[s.key]: Number(e.target.value),
								})
							}
							className="w-full accent-logo-primary"
						/>
					</label>
				))}

				<label className="flex items-center justify-between gap-6">
					<span className="text-body">Seed</span>
					<input
						type="number"
						min={0}
						className="ui-control w-28"
						value={voice.seed}
						onChange={(e) =>
							setVoice({
								...voice,
								seed: Math.max(0, Math.floor(Number(e.target.value))),
							})
						}
					/>
				</label>

				<div className="flex items-center justify-end gap-3">
					{note && (
						<span className="text-caption text-mid-gray mr-auto">
							{note}
						</span>
					)}
					<button
						className="ui-btn ui-btn--primary"
						disabled={!dirty}
						onClick={() => void save()}>
						Save
					</button>
				</div>
			</div>
		</SettingsGroup>
	);
};
