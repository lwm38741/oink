// @vitest-environment jsdom
import { useState } from 'react';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { OinkProvider } from 'oink-ui';
import { KeyMapControl } from './KeyMap';
import { assignWindowsKey } from './WindowsKeys';
import { DEFAULT_PREFS, type Prefs, type PrefsApi } from './prefs';
import { setLanguage } from '../i18n';

beforeAll(() => {
  HTMLElement.prototype.scrollIntoView = vi.fn();
  Object.defineProperty(window, 'matchMedia', { value: () => ({ matches: true, addEventListener() {}, removeEventListener() {} }) });
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
});
afterEach(cleanup);
function Mapping({ initial = DEFAULT_PREFS }: { initial?: Prefs }) {
  const [prefs, setPrefs] = useState(initial);
  const set: PrefsApi['set'] = (k,v) => setPrefs(current => ({...current,[k]:v}));
  return <OinkProvider defaultMotion="reduced"><KeyMapControl platform="mac" api={{ prefs, setPrefs, set } as PrefsApi} label="Windows key mapping" /></OinkProvider>;
}
describe('Windows mapping', () => {
  it('shows the five direct choices in place of presets', () => {
    setLanguage('zh-Hans');
    const {container} = render(<Mapping/>);
    for(const [label,value] of [['Command (⌘)','Ctrl'],['Option (⌥)','Win'],['Control (⌃)','Alt'],['Delete (⌫)','Backspace'],['Fn + Delete (⌦)','Delete'],['Shift (⇧)','Shift'],['Caps Lock (⇪)','Caps Lock']]) {
      expect(screen.getByLabelText(label).textContent).toContain(value);
    }
    fireEvent.click(screen.getByLabelText('允许映射 Fn 键'));
    expect(screen.getByLabelText('Fn').textContent).toContain('Ctrl');
    fireEvent.click(screen.getByLabelText('Caps Lock 短按 / 长按分开映射'));
    expect(screen.getByLabelText('Caps Lock (⇪)（短按）')).toBeTruthy();
    expect(screen.getByLabelText('Caps Lock (⇪)（长按）')).toBeTruthy();
    expect(container.textContent).not.toMatch(/Mac 手感|Windows 手感/);
    fireEvent.click(screen.getByText('还原默认'));
    expect(screen.getByLabelText('Fn').textContent).toContain('Ctrl');
    expect(screen.getByLabelText('Caps Lock (⇪)（长按）')).toBeTruthy();
  });
  it('applies a real dropdown change to both affected rows and allows reset', async () => {
    setLanguage('en');
    render(<Mapping/>);
    fireEvent.click(screen.getByRole('combobox',{name:'Command (⌘)'}));
    fireEvent.click(await screen.findByRole('option',{name:'Win'}));
    expect(screen.getByRole('combobox',{name:'Command (⌘)'}).textContent).toContain('Win');
    expect(screen.getByRole('combobox',{name:'Option (⌥)'}).textContent).toContain('Ctrl');
    fireEvent.click(screen.getByText('Restore defaults'));
    expect(screen.getByRole('combobox',{name:'Command (⌘)'}).textContent).toContain('Ctrl');
    expect(screen.getByRole('combobox',{name:'Option (⌥)'}).textContent).toContain('Win');
  });
  it('swaps occupied targets without changing the other group', () => {
    const keys = DEFAULT_PREFS.keyCustom.mac.keys;
    expect(assignWindowsKey(keys,'command','win')).toEqual({...keys,command:'win',option:'ctrl'});
    expect(assignWindowsKey(keys,'delete','backspace')).toEqual({...keys,delete:'backspace',backspace:'delete'});
  });
});
