import { bindOnLoad } from '../dashboard/binder';
import { bindContractPropose } from './contractProposeBind';

bindOnLoad('[data-contract-propose]', (root) => bindContractPropose(root));
