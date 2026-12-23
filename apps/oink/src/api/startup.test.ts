import { afterEach, expect, it, vi } from 'vitest';
import { api, shell } from './client';
import { agent, start, stop } from './store';

vi.mock('./client', () => ({
  ApiFailure: class extends Error {},
  api: Object.fromEntries(['launchAtLoginStatus', 'deviceCards', 'overview', 'networkInfo', 'inputSettings', 'audioStatus', 'permissions'].map(key => [key, vi.fn().mockResolvedValue(null)])),
  shell: { bootInfo: vi.fn().mockResolvedValue({ platform: 'macos', backend: 'agent' }) },
  call: vi.fn().mockResolvedValue(null),
  onAgentEvent: vi.fn().mockResolvedValue(() => {}),
}));
vi.mock('./pairing', () => ({ pairingApi: { nearby: vi.fn().mockResolvedValue(null), pairings: vi.fn().mockResolvedValue(null) } }));

afterEach(() => { stop(); vi.restoreAllMocks(); });

it('waits for the overview before mounting', async () => {
  let resolveOverview!: (value: Awaited<ReturnType<typeof api.overview>>) => void;
  vi.mocked(api.overview).mockImplementation(() => new Promise(resolve => { resolveOverview = resolve; }));
  let ready = false;
  const startup = start().then(() => { ready = true; });
  await vi.waitFor(() => expect(api.overview).toHaveBeenCalled());
  expect(ready).toBe(false);
  resolveOverview({ sharing_enabled: true } as Awaited<ReturnType<typeof api.overview>>);
  await vi.waitFor(() => expect(ready).toBe(true), { timeout: 1000 });
  expect(agent.get().overview?.sharing_enabled).toBe(true);
  expect(agent.get().boot?.platform).toBe('macos');
  expect(shell.bootInfo).toHaveBeenCalledOnce();
  await startup;
});
