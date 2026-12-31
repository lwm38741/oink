// @vitest-environment jsdom
import { render } from '@testing-library/react';
import { expect, it, vi } from 'vitest';
import { PermissionControl } from './PermissionControl';
import type { PermissionId } from '../settings/prefs';

it('mounts the animated status icon only during an audio permission request', () => {
  const view = (busy: boolean) => <PermissionControl id="audio" state="unknown" grant={{
    requested: new Set(), pending: new Set<PermissionId>(busy ? ['audio'] : []),
    canOpenSettings: true, grant: vi.fn(async () => {}),
  }}/>;
  const { container, rerender, unmount } = render(view(false));
  expect(container.querySelector('button')).not.toBeNull();
  expect(container.querySelector('.ok-tail')).toBeNull();
  rerender(view(true));
  expect(container.querySelector('.ok-tail')).not.toBeNull();
  rerender(view(false));
  expect(container.querySelector('.ok-tail')).toBeNull();
  unmount();
});
