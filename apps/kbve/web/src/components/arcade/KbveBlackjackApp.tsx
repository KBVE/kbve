import ReactBlackjackApp from '@kbve/arcade/blackjack/ReactBlackjackApp';
import { getSupa, initSupa } from '@/lib/supa';

export default function KbveBlackjackApp() {
	return (
		<ReactBlackjackApp
			initAuth={() => initSupa()}
			getSession={() => getSupa().getSession()}
		/>
	);
}
