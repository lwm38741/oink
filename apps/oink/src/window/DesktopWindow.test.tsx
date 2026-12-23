// @vitest-environment jsdom
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { OinkProvider } from 'oink-ui';
import { shell } from '../api/client';
import { DesktopWindow } from './DesktopWindow';

vi.mock('../api/transport',()=>({inTauri:true}));
beforeAll(()=>{
  vi.stubGlobal('ResizeObserver',class {observe(){} disconnect(){}});
  Object.defineProperty(window,'matchMedia',{value:()=>({matches:false,addEventListener(){},removeEventListener(){}})});
});
afterEach(()=>{cleanup();vi.restoreAllMocks();});
describe('native macOS titlebar',()=>{
  it('applies the actual native centre to the macOS toolbar',async()=>{
    vi.spyOn(shell,'titlebarCenter').mockResolvedValue(50);
    vi.spyOn(HTMLElement.prototype,'getBoundingClientRect').mockReturnValue({top:24,height:44} as DOMRect);
    const noop=()=>{};
    const {container}=render(<OinkProvider><DesktopWindow platform="mac" state={{maximized:false,minimized:false,closed:false}} active title="KVM Lite" onMinimize={noop} onToggleMaximize={noop} onClose={noop} onActivate={noop} navOpen fullWidth nav={()=>null}>Hidden</DesktopWindow></OinkProvider>);
    await waitFor(()=>expect(container.querySelector<HTMLElement>('.win__titlebar')!.style.getPropertyValue('--native-controls-offset')).toBe('4px'));
  });
  it('reserves native control space without a collapsed-list action or canvas',()=>{
    const noop=()=>{};
    const {container}=render(<OinkProvider><DesktopWindow platform="mac" state={{maximized:false,minimized:false,closed:false}} active title="KVM Lite" onMinimize={noop} onToggleMaximize={noop} onClose={noop} onActivate={noop} navOpen fullWidth nav={()=>null}>Hidden</DesktopWindow></OinkProvider>);
    const lights=container.querySelector<HTMLElement>('.mac-lights')!;
    expect(screen.queryByRole('button',{expanded:true})).toBeNull();
    expect(lights.style.visibility).toBe('hidden');
    expect(lights.style.pointerEvents).toBe('none');
    expect(container.querySelector('.win__content')).toBeNull();
    expect(lights.parentElement?.className).toBe('win__titlebar');
    expect(lights.parentElement?.hasAttribute('data-tauri-drag-region')).toBe(true);
  });
  it('starts a native move only on a direct primary single press',()=>{
    vi.spyOn(shell,'titlebarCenter').mockResolvedValue(null);
    const start=vi.spyOn(shell,'startTitleDrag').mockResolvedValue();
    const noop=()=>{};
    const {container}=render(<OinkProvider><DesktopWindow platform="mac" state={{maximized:false,minimized:false,closed:false}} active title="KVM Lite" onMinimize={noop} onToggleMaximize={noop} onClose={noop} onActivate={noop} navOpen fullWidth nav={()=>null}>Hidden</DesktopWindow></OinkProvider>);
    const bar=container.querySelector('.win__titlebar')!;
    fireEvent.mouseDown(container.querySelector('.mac-light')!,{button:0,detail:1});
    fireEvent.mouseDown(bar,{button:2,detail:1});
    fireEvent.mouseDown(bar,{button:0,detail:2});
    expect(start).not.toHaveBeenCalled();
    expect(fireEvent.mouseDown(bar,{button:0,detail:1})).toBe(false);
    expect(start).toHaveBeenCalledTimes(1);
  });
});

describe('Windows titlebar isolation',()=>{
  it('keeps Windows controls and never requests macOS frame alignment',()=>{
    const query=vi.spyOn(shell,'titlebarCenter').mockResolvedValue(50);
    const noop=()=>{};
    const {container}=render(<OinkProvider><DesktopWindow platform="win" state={{maximized:false,minimized:false,closed:false}} active title="KVM Lite" onMinimize={noop} onToggleMaximize={noop} onClose={noop} onActivate={noop} navOpen fullWidth nav={()=>null}>Hidden</DesktopWindow></OinkProvider>);
    expect(container.querySelector('.mac-lights')).toBeNull();
    expect(container.querySelectorAll('.win-cap')).toHaveLength(3);
    expect(container.querySelector<HTMLElement>('.win__titlebar')!.style.getPropertyValue('--native-controls-offset')).toBe('');
    expect(query).not.toHaveBeenCalled();
  });
});
