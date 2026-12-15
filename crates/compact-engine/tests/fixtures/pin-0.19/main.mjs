import '../count-random.mjs';
import * as runtime from '@midnight-ntwrk/compact-runtime';
import { run } from '../driver.mjs';
import * as compiled from './contract/index.js';

await run(runtime, compiled);
