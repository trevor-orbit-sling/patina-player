/**
 * The one place the UI gets its backend from. Today that is the mock (the design page's sample
 * library). To switch to Rust, build an `Api` from Tauri commands and return it here; nothing else
 * in the UI imports `mock/`.
 */
import type { Api } from './types';
import { createMockApi } from './mock';

export const api: Api = createMockApi();
export type * from './types';
