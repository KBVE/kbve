import {
	finder,
	listen,
	scheduler,
	setRows,
	setText,
} from '../dashboard/binder';
import { $staffGate } from '../dashboard/staffGate';
import { homeService } from '../dashboard/homeService';
import { recentRows, recent, surfaceFacts } from './mediaHub';
import {
	$reelHealth,
	$reelList,
	$reelListError,
	refreshReelList,
} from './reelService';

const POLL_MS = 15000;

export function bindMediaHub(root: HTMLElement): () => void {
	const find = finder(root);
	let timer: ReturnType<typeof setInterval> | undefined;
	const paint = () => {
		const gate = $staffGate.get();
		const known = !!$reelHealth.get() || !!$reelListError.get();
		root.dataset['hubView'] =
			gate === 'ready'
				? known
					? 'ready'
					: 'loading'
				: gate === 'unauthenticated' || gate === 'forbidden'
					? 'guest'
					: 'loading';
		const facts = surfaceFacts($reelHealth.get());
		setText(find('[data-hub-fact="reel"]'), facts.reel);
		setText(find('[data-hub-fact="live"]'), facts.live);
		const list = find('[data-hub-recent]');
		if (list)
			setRows(list, recentRows($reelList.get(), Math.floor(Date.now() / 1000)));
		const empty = find<HTMLElement>('[data-hub-empty]');
		if (empty) empty.hidden = recent($reelList.get()).length > 0;
		setText(find('[data-hub-error]'), $reelListError.get() ?? '');
		if (gate === 'ready' && !timer) {
			void refreshReelList();
			timer = setInterval(() => void refreshReelList(), POLL_MS);
		}
	};
	const unlisten = listen(
		[$staffGate, $reelHealth, $reelList, $reelListError],
		scheduler(paint),
	);
	paint();
	void homeService.initAuth();
	return () => {
		unlisten();
		if (timer) clearInterval(timer);
	};
}
