import { LoginButtons } from '@kbve/astro';
import { authBridge } from '@/lib/supa';

export default function ReactLoginButtons() {
	return <LoginButtons bridge={authBridge} classPrefix="ck" />;
}
