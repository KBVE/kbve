import { bindOnLoad } from '../dashboard/binder';
import { bindMarketListing } from './marketListingBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-market-listing]', (root) => bindMarketListing(root));
