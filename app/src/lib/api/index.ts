import { invoke, isTauri } from '@tauri-apps/api/core';
import type { Api } from './types';
import { createMockApi } from './mock';
import { createTauriApi, mockCoverUrl } from './tauri';

const native = isTauri();
const mockRequested = typeof window !== 'undefined' && new URLSearchParams(window.location.search).has('mock');
export const isTauriBackend = native && !mockRequested;

function mockApi(): Api {
  const mock = createMockApi();
  if (native) {
    const { url } = mock.covers;
    mock.covers = { ...mock.covers, url: (id) => url(id) ? mockCoverUrl(id) : '' };
  }
  return mock;
}

if (native) void invoke('frontend_ready', { mock: mockRequested });

export const nativeApi = isTauriBackend ? createTauriApi() : null;
export const api: Api = nativeApi ?? mockApi();
export type * from './types';
