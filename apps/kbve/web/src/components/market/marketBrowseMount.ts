import { bindOnLoad } from '../dashboard/binder';
import { bindMarketBrowse } from './marketBrowseBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-market]', (root) => bindMarketBrowse(root));
