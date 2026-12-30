import { bindOnLoad } from '../dashboard/binder';
import { bindMarketGigs } from './gigsBind';

bindOnLoad('[data-market-gigs]', (root) => bindMarketGigs(root));
