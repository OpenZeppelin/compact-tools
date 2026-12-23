import '../count-random.mjs';
import * as runtime from '@midnightntwrk/compact-runtime-v1';
import { run } from '../driver.mjs';
import * as compiled from './contract/index.js';

await run(runtime, compiled);
