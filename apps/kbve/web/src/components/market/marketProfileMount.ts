import { bindOnLoad } from '../dashboard/binder';
import { bindMarketProfile } from './marketProfileBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-market-profile]', (root) => bindMarketProfile(root));
