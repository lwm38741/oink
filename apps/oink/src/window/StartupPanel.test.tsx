// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { transport } from '../api/transport';
import { StartupPanel } from './StartupPanel';

afterEach(() => { cleanup(); vi.restoreAllMocks(); });
const cases = [
  ['waiting: local','正在等待 KVM Lite 后台启动…','Waiting for KVM Lite…',false,false],
  ['startup_missing: 1060','无法连接 KVM Lite 后台','KVM Lite is unavailable',false,false],
  ['startup_session: WTSDisconnected','请在这台电脑前登录后使用','Sign in at this PC to use KVM Lite',true,false],
  ['rdp','远程桌面期间共享已暂停','Sharing is paused during Remote Desktop',false,false],
  ['backend_exited:123','KVM Lite 后台意外退出','KVM Lite quit unexpectedly',true,false],
] as const;
for (const zh of [true,false]) {
  it.each(cases)('renders %s and discloses its raw diagnostic on demand (' + (zh?'zh':'en') + ')', async (raw, cn, en, retry, download) => {
    setLanguage(zh ? 'zh-Hans' : 'en');
    vi.spyOn(transport,'shell').mockResolvedValue('SCM sample');
    const {container}=render(<StartupPanel raw={raw}/>);
    expect(screen.getByRole('heading',{name:zh?cn:en})).toBeTruthy();
    expect(container.querySelector('.ok-empty__desc')?.textContent).not.toMatch(/[。.]$/);
    expect(Boolean(screen.queryByText(zh?'重试':'Retry'))).toBe(retry);
    expect(Boolean(screen.queryByText(zh?'下载安装包':'Download installer'))).toBe(download);
    expect(container.querySelector('pre')).toBeNull();
    fireEvent.click(screen.getByText(zh?'技术详情':'Technical details'));
    expect((await screen.findByText(/SCM sample/)).textContent).toContain(raw);
  });
}

it('keeps recovery actions on the shell while the backend is unavailable', async () => {
  setLanguage('en');
  const call = vi.spyOn(transport, 'shell').mockResolvedValue('SCM state=1');
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, 'clipboard', {configurable: true, value: {writeText}});
  const { rerender } = render(<StartupPanel raw="backend_exited: os error 2"/>);
  fireEvent.click(screen.getByText('Retry'));
  expect(screen.queryByText('Open Services')).toBeNull();
  fireEvent.click(screen.getByText('Open log folder'));
  fireEvent.click(screen.getByText('Copy diagnostic info'));
  expect(call).toHaveBeenCalledWith('startup_retry');

  expect(call).toHaveBeenCalledWith('startup_open_logs');
  await vi.waitFor(() => expect(writeText).toHaveBeenCalledWith(expect.stringContaining('os error 2')));
  rerender(<StartupPanel raw="startup_missing: 1060"/>);
  expect(screen.queryByText('Download installer')).toBeNull();
});
