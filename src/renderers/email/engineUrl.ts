import { engineAt } from '../shared/engineBase';

export const emailEngineUrl = () => engineAt('email', () => new URL('./engine/email_bg.wasm', import.meta.url));
