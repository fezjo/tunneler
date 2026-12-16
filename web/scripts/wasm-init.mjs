import { readFileSync } from 'node:fs';
import { initSync } from '../src/wasm/pkg/tunneler_wasm.js';

initSync({ module: readFileSync(new URL('../src/wasm/pkg/tunneler_wasm_bg.wasm', import.meta.url)) });
