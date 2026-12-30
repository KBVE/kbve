import { bindOnLoad } from '../dashboard/binder';
import { bindContractList } from './contractListBind';

bindOnLoad('[data-contract-list]', (root) => bindContractList(root));
