let ears: AudioContext | null = null;

/** Two soft notes, a fourth apart, as when someone speaks in the chat. Silent until the page has been touched. */
export function blip(): void {
	if (typeof AudioContext === 'undefined') return;
	ears ??= new AudioContext();
	if (ears.state !== 'running') return void ears.resume().catch(() => {});
	const now = ears.currentTime;
	[660, 880].forEach((pitch, i) => {
		const tone = ears!.createOscillator();
		const loud = ears!.createGain();
		const at = now + i * 0.09;
		tone.frequency.value = pitch;
		loud.gain.setValueAtTime(0, at);
		loud.gain.linearRampToValueAtTime(0.05, at + 0.01);
		loud.gain.exponentialRampToValueAtTime(0.0001, at + 0.25);
		tone.connect(loud).connect(ears!.destination);
		tone.start(at);
		tone.stop(at + 0.26);
	});
}
