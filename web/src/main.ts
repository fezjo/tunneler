import { startClient } from './client';
import { checkForUpdate } from './update';

void startClient().then(checkForUpdate);
