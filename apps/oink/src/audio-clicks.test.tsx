// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest';
import { App } from './App';
import { toast } from 'oink-ui';
import { agent } from './api/store';
import type { DeviceCardsView } from './api/cards';
import { setLanguage } from './i18n';
import { captureNotices } from './api/notices.fixture';
const notices = captureNotices();

const backend = vi.hoisted(() => ({
  snapshot:null as DeviceCardsView|null,
  writes:[] as {method:string;params:Record<string,unknown>}[],
  failWrites:false,stallRefresh:false,refuseToken:null as string|null,
}));
vi.mock('./api/store', async original => ({...await original<typeof import('./api/store')>(), start:vi.fn()}));
vi.mock('./api/transport', async original => ({
  ...await original<typeof import('./api/transport')>(),
  transport:{
    call:async(request:{method:string;params?:Record<string,unknown>})=>{
      if(request.method==='device_cards')return backend.stallRefresh?new Promise(()=>{}):backend.snapshot;
      if(['invoke_card','invoke_device_card_action','set_exit_volume','set_forwarding_controls','lock_focus_to'].includes(request.method)){
        backend.writes.push({method:request.method,params:request.params!});
        if(backend.failWrites)throw new Error('connection lost');
        if(request.params?.token===backend.refuseToken)return {type:'device_control_completed',data:{requestId:request.params!.requestId,result:{outcome:'refused',reason:'not_exit',unknownCode:null}}};
        if(request.method==='lock_focus_to')return null;
        return {type:'device_control_accepted',data:{requestId:request.params!.requestId}};
      }
      return null;
    },
    shell:async()=>null,onEvent:async()=>()=>{},
  },
}));
const A='a'.repeat(64);
function cards(speaker:'unused'|'forwarding'|'exit',_mic:'source'|'receiver'|'muted'|'idle',muted=false,revision=1,localMuted=false):DeviceCardsView {
  const action=(name:string)=>({kind:'invoke',command:'x',token:name+':'+revision} as const);
  const resource={configuredMode:'shared',icon:'shared',fault:{code:'none',unknownCode:null,problem:null},condition:'ready',action:action('generic')} as const;
  return {
    schema:1,stream:'clicks',revision:String(revision),group:null,generatedAtMs:0,emergencyDelivery:null,
    exitVolume:speaker==='exit'?{receiverDevice:A,receiverName:'Alpha',outputName:'Speakers',volumePercent:70,muted,condition:'ready',versionToken:'exit-volume:'+revision,canSet:true,refusal:null}:null,
    cards:[{device:A,name:'Alpha',os:'macos',logo:'macos',isSelf:true,section:'this_device',lastSeenMs:null,pause:null,connection:{kind:'self'},status:{
      actions:{screenShared:action('screen'),screenLocal:action('screen'),mouseShared:action('mouse'),mouseLocal:action('mouse'),keyboardShared:action('key'),keyboardLocal:action('key'),keyboardDisabled:action('key'),keyboardEnabled:action('key'),forwardingEnabled:action('forward'),forwardingDisabled:action('local')},
      cursor:{icon:'local',focusDevice:A,focusName:'Alpha',lockedDevice:null,context:'group'},
      screen:resource,mouse:resource,keyboard:{...resource,disabled:false},
      speaker:{...resource,configuredMode:speaker==='exit'?'receiver':speaker==='unused'?'local':'source',icon:speaker,action:action('leave-exit'),makeExitAction:action('exit'),forwardingControlsToken:'forward-volume:'+revision,forwardingEnabled:true,activity:'idle',receiverDevice:speaker==='exit'?A:null,receiverName:null,activeSources:0,receiveReady:true,forwarding:{volumePercent:80,muted},localOutput:{volumePercent:70,muted:speaker==='exit'?muted:localMuted}},
      game:{preference:'auto',active:false,detected:false,actions:{auto:action('game'),on:action('game'),off:action('game')}},
    }}],
  } as unknown as DeviceCardsView;
}
beforeAll(()=>{
  vi.stubGlobal('ResizeObserver',class {observe(){} unobserve(){} disconnect(){}});
  vi.stubGlobal('PointerEvent',MouseEvent);
  Object.defineProperty(window,'matchMedia',{value:()=>({matches:false,addEventListener(){},removeEventListener(){}})});
});
beforeEach(()=>{
  setLanguage('en');
  backend.writes=[];backend.failWrites=false;backend.stallRefresh=false;backend.refuseToken=null;
  agent.adopt('boot',{platform:'macos',version:'0.1.0',build:null,backend:'agent'});
});
afterEach(()=>{cleanup();toast.dismiss();agent.reset();});
function mount(sp:'unused'|'forwarding'|'exit',mic:'source'|'receiver'|'muted'|'idle',muted=false){
  backend.snapshot=cards(sp,mic,muted);
  agent.adopt('cards',backend.snapshot);
  return render(<App/>);
}
async function finish(index:number,snapshot:DeviceCardsView){
  backend.snapshot=snapshot;
  await act(async()=>{
    agent.receive({type:'device_cards',data:snapshot});
    agent.receive({type:'device_control_completed',data:{requestId:String(backend.writes[index].params.requestId),result:{outcome:'applied'}}});
  });
}
it.each([false,true])('speaker forwarding (muted=%s) mutes on click and stops sharing on double-click',async muted=>{
  const {container}=mount('forwarding','receiver',muted);
  const icon=()=>container.querySelector<HTMLButtonElement>('.dev-ico[aria-label^="Audio output"]')!;
  fireEvent.click(icon(),{detail:1});
  expect(backend.writes).toHaveLength(1);
  expect(backend.writes[0]).toMatchObject({method:'set_forwarding_controls',params:{muted:!muted}});
  fireEvent.click(icon(),{detail:2});
  fireEvent.doubleClick(icon(),{detail:2});
  expect(icon().getAttribute('aria-label')).toContain('local');
  await finish(0,cards('forwarding','receiver',!muted,2));
  expect(backend.writes).toHaveLength(2);
  expect(backend.writes[1].params.token).toBe('local:2');
  await finish(1,cards('unused','receiver',false,3));
  expect(backend.writes).toHaveLength(2);
  expect(icon().getAttribute('aria-label')).toContain('local');
});
it.each((['unused','exit'] as const).flatMap(mode=>[false,true].map(muted=>({mode,muted}))))('speaker $mode (muted=$muted) sends on first click and double-click lands last over delayed receipts',async ({mode,muted})=>{
  const {container}=mount(mode,'receiver',muted);
  const icon=()=>container.querySelector<HTMLButtonElement>('.dev-ico[aria-label^="Audio output"]')!;
  fireEvent.click(icon(),{detail:1});
  expect(backend.writes).toHaveLength(1);
  const first=backend.writes[0];
  if(mode==='exit')expect(first).toMatchObject({method:'set_exit_volume',params:{muted:!muted}});
  else expect(first.params.token).toBe((mode==='unused'?'forward':'local')+':1');
  fireEvent.click(icon(),{detail:2});
  fireEvent.doubleClick(icon(),{detail:2});
  expect(backend.writes).toHaveLength(1);
  expect(!!icon().querySelector('[data-badge="mute"]')).toBe(mode==='exit'&&!muted);
  const finalText=mode==='exit'?'local':'group output';
  expect(icon().getAttribute('aria-label')).toContain(finalText);
  await finish(0,cards(mode==='exit'?'exit':mode==='unused'?'forwarding':'unused','receiver',mode==='exit'?!muted:muted,2));
  expect(backend.writes).toHaveLength(2);
  expect(backend.writes[1].params.token).toBe((mode==='exit'?'leave-exit':'exit')+':2');
  expect(icon().getAttribute('aria-label')).toContain(finalText);
  await finish(1,cards(mode==='exit'?'unused':'exit','receiver',false,3,mode==='exit'&&!muted));
  expect(backend.writes).toHaveLength(2);
  expect(icon().getAttribute('aria-label')).toContain(finalText);
  expect(!!icon().querySelector('[data-badge="mute"]')).toBe(mode==='exit'&&!muted);
});
it('keeps every control enabled and shows rapid mouse intents before receipts', async()=>{
  const {container}=mount('forwarding','source');
  const mouse=()=>container.querySelectorAll<HTMLButtonElement>('.dev-ico')[0];
  fireEvent.click(mouse(),{detail:1});
  expect(mouse().getAttribute('aria-label')).toContain('local');
  expect(container.querySelector('[aria-busy="true"]')).toBeNull();
  expect(container.querySelector<HTMLButtonElement>('.vol__btn')!.disabled).toBe(false);
  fireEvent.click(mouse(),{detail:1});
  expect(mouse().getAttribute('aria-label')).toContain('shared');
  // A newer report is the rollback baseline, never a reason to erase this intent.
  const snapshot=cards('forwarding','source',false,2);
  snapshot.cards[0].status!.mouse={...snapshot.cards[0].status!.mouse,configuredMode:'local',icon:'local'};
  await finish(0,snapshot);
  expect(mouse().getAttribute('aria-label')).toContain('shared');
});
it('rolls audio mode back immediately on transport failure even if refreshing cards stalls',async()=>{
  const {container}=mount('forwarding','source');
  backend.failWrites=true;backend.stallRefresh=true;
  fireEvent.keyDown(container.querySelectorAll('.dev-ico')[2],{key:'Enter',shiftKey:true});
  await act(async()=>{});
  expect(container.querySelectorAll('.dev-ico')[2].getAttribute('aria-label')).toContain('Click: Mute');
  expect(notices()).toEqual([]);
});
it('times out accepted audio writes and restores the latest device report',async()=>{
  vi.useFakeTimers();
  try {
    const {container}=mount('forwarding','source');
    fireEvent.keyDown(container.querySelectorAll('.dev-ico')[2],{key:'Enter',shiftKey:true});
    expect(container.querySelectorAll('.dev-ico')[2].getAttribute('aria-label')).toContain('local');
    await act(async()=>{await vi.advanceTimersByTimeAsync(10_001);});
    expect(container.querySelectorAll('.dev-ico')[2].getAttribute('aria-label')).toContain('Click: Mute');
    expect(notices()).toEqual([]);
  } finally {vi.useRealTimers();}
});

it('keeps the menu Segmented controls enabled and selected through rapid intents',async()=>{
  const {container}=mount('forwarding','source');
  // Leave a mouse action outstanding while the keyboard and microphone remain usable.
  fireEvent.click(container.querySelectorAll('.dev-ico')[0],{detail:1});
  fireEvent.contextMenu(container.querySelector('.dev')!);
  fireEvent.click(await screen.findByRole('menuitem',{name:'Input devices'}));
  const keyboard=await screen.findByRole('radiogroup',{name:'Keyboard'});
  const local=within(keyboard).getByRole('radio',{name:/^Local/});
  fireEvent.click(local);
  expect(local.getAttribute('aria-checked')).toBe('true');
  expect((local as HTMLButtonElement).disabled).toBe(false);
  const shared=within(keyboard).getByRole('radio',{name:/^Shared/});
  fireEvent.click(shared);
  expect(shared.getAttribute('aria-checked')).toBe('true');
  expect((shared as HTMLButtonElement).disabled).toBe(false);
  expect(backend.writes).toHaveLength(2);
  expect(container.querySelector('[aria-busy="true"]')).toBeNull();
});
it('a lock click is immediately undoable before the owner reports it',async()=>{
  const {container}=mount('forwarding','source');
  fireEvent.contextMenu(container.querySelector('.dev')!);
  fireEvent.click(await screen.findByRole('menuitem',{name:'Lock pointer'}));
  expect(backend.writes[0].method).toBe('lock_focus_to');
  expect(container.querySelector('.dev__hit')?.getAttribute('aria-label')).toContain('pointer locked here');
  fireEvent.contextMenu(container.querySelector('.dev')!);
  fireEvent.click(await screen.findByRole('menuitem',{name:'Unlock pointer'}));
  expect(container.querySelector('.dev__hit')?.getAttribute('aria-label')).not.toContain('pointer locked here');
  const snapshot=cards('forwarding','source',false,2);
  snapshot.cards[0].status!.cursor={...snapshot.cards[0].status!.cursor,icon:'locked',lockedDevice:A};
  await act(async()=>{backend.snapshot=snapshot;agent.receive({type:'device_cards',data:snapshot});});
  expect(backend.writes).toHaveLength(2);
  expect(backend.writes[1].params.token).toBe('screen:2');
  expect(container.querySelector('.dev__hit')?.getAttribute('aria-label')).not.toContain('pointer locked here');
});
it('rolls a failed mouse intent back to a newer confirmed report, not its pre-click value',async()=>{
  const {container}=mount('forwarding','source');
  fireEvent.click(container.querySelectorAll('.dev-ico')[0],{detail:1});
  const snapshot=cards('forwarding','source',false,2);
  snapshot.cards[0].status!.mouse.icon='disabled';
  await act(async()=>{backend.snapshot=snapshot;agent.receive({type:'device_cards',data:snapshot});});
  expect(container.querySelectorAll('.dev-ico')[0].getAttribute('aria-label')).toContain('Mouse: local');
  await act(async()=>{agent.receive({type:'device_control_completed',data:{requestId:String(backend.writes[0].params.requestId),result:{outcome:'failed',reason:'link_lost',unknownCode:null}}});});
  expect(container.querySelectorAll('.dev-ico')[0].getAttribute('aria-label')).toContain('Mouse: disabled');
  expect(notices()).toContain('link_lost');
});
it('mute and volume stay enabled and the newer volume unmutes over an earlier mute receipt',async()=>{
  const {container}=mount('exit','source');
  fireEvent.click(container.querySelector('.dev__hit')!);
  const mute=container.querySelector<HTMLButtonElement>('.vol__btn')!;
  const glyph=mute.querySelector('.vol__glyph');
  fireEvent.click(mute);
  expect(mute.disabled).toBe(false);expect(mute.getAttribute('aria-pressed')).toBe('true');
  const slider=container.querySelector('[role="slider"]')!;
  fireEvent.keyDown(slider,{key:'ArrowRight'});
  expect(slider.getAttribute('aria-valuenow')).toBe('71');
  expect(mute.getAttribute('aria-pressed')).toBe('false');
  await finish(0,cards('exit','source',true,2));
  // Volume spacing may defer the wire write, never its presentation.
  expect(slider.getAttribute('aria-valuenow')).toBe('71');
  expect(mute.getAttribute('aria-pressed')).toBe('false');
  expect(mute.querySelector('.vol__glyph')).toBe(glyph);expect(mute.disabled).toBe(false);
});

it('shows game-mode changes immediately and restores the confirmed mode on refusal',async()=>{
  const {container}=mount('forwarding','source');
  fireEvent.contextMenu(container.querySelector('.dev')!);
  fireEvent.click(await screen.findByRole('menuitem',{name:'Game mode'}));
  fireEvent.click(await screen.findByRole('menuitemradio',{name:'On'}));
  expect(container.querySelector('.dev__hit')?.getAttribute('aria-label')).toContain('game mode on');
  expect(backend.writes).toHaveLength(1);
  await act(async()=>{agent.receive({type:'device_control_completed',data:{requestId:String(backend.writes[0].params.requestId),result:{outcome:'refused',reason:'apply_failed',unknownCode:null}}});});
  expect(container.querySelector('.dev__hit')?.getAttribute('aria-label')).not.toContain('game mode on');
  expect(notices()).toContain('apply_failed');
});
it('a new explicit keyboard mode finishes enable then configure without showing the old mode',async()=>{
  backend.snapshot=cards('forwarding','source');
  backend.snapshot.cards[0].status!.keyboard={...backend.snapshot.cards[0].status!.keyboard,configuredMode:'local',icon:'disabled',disabled:true};
  agent.adopt('cards',backend.snapshot);
  const {container}=render(<App/>);
  fireEvent.contextMenu(container.querySelector('.dev')!);
  fireEvent.click(await screen.findByRole('menuitem',{name:'Input devices'}));
  const keyboard=await screen.findByRole('radiogroup',{name:'Keyboard'});
  fireEvent.click(within(keyboard).getByRole('radio',{name:/^Shared/}));
  const enabled=cards('forwarding','source',false,2);
  enabled.cards[0].status!.keyboard={...enabled.cards[0].status!.keyboard,configuredMode:'local',icon:'local'};
  await finish(0,enabled);
  expect(backend.writes).toHaveLength(2);
  expect(within(keyboard).getByRole('radio',{name:/^Shared/}).getAttribute('aria-checked')).toBe('true');
  await finish(1,cards('forwarding','source',false,3));
  expect(within(keyboard).getByRole('radio',{name:/^Shared/}).getAttribute('aria-checked')).toBe('true');
});
it('does not apply a queued output volume after making an output fails',async()=>{
  const {container}=mount('unused','source');
  fireEvent.keyDown(container.querySelectorAll('.dev-ico')[2],{key:'Enter',shiftKey:true});
  const slider=container.querySelector('[role="slider"]')!;
  fireEvent.keyDown(slider,{key:'ArrowRight'});
  expect(backend.writes).toHaveLength(1);
  await act(async()=>{agent.receive({type:'device_control_completed',data:{requestId:String(backend.writes[0].params.requestId),result:{outcome:'failed',reason:'apply_failed',unknownCode:null}}});});
  expect(backend.writes).toHaveLength(1); // the output-only intent is dropped with the failed output
});

it.each((['keyboard','mouse'] as const).flatMap(kind=>(['shared','local','disabled'] as const).map(mode=>({kind,mode}))))('$kind $mode clicks apply immediately and double click ends disabled unless restoring',async({kind,mode})=>{
  // A disabled input only restores: its double-click must end shared, not disabled again.
  const restoring=mode==='disabled';
  backend.snapshot=cards('unused','receiver');
  const status=backend.snapshot.cards[0].status!;
  status.actions.mouseDisabled={kind:'invoke',command:'set_local_option',token:'mouse-disable:1'};
  status[kind].configuredMode=mode==='disabled'?'local':mode;
  status[kind].icon=mode;
  if(kind==='keyboard')status.keyboard.disabled=mode==='disabled';
  agent.adopt('cards',backend.snapshot);
  const {container}=render(<App/>);
  const icon=()=>container.querySelector<HTMLButtonElement>(`.dev-ico[data-glyph="${kind}"]`)!;
  fireEvent.click(icon(),{detail:1});
  expect(icon().getAttribute('aria-label')).toContain(mode==='shared'?': local':': shared');
  expect(backend.writes).toHaveLength(1);
  expect(container.querySelector('.dev__hit[aria-current="true"]')).not.toBeNull();
  fireEvent.click(icon(),{detail:2});
  expect(icon().getAttribute('aria-label')).toContain(restoring?': shared':': disabled');
  const report=structuredClone(backend.snapshot);
  report.revision='2';
  report.cards[0].status![kind].configuredMode=mode==='shared'?'local':'shared';
  report.cards[0].status![kind].icon=mode==='shared'?'local':'shared';
  if(kind==='keyboard')report.cards[0].status!.keyboard.disabled=false;
  await finish(0,report);
  expect(icon().getAttribute('aria-label')).toContain(restoring?': shared':': disabled');
  expect(backend.writes).toHaveLength(restoring?1:2);
});
it('mouse double click without disable capability only performs the immediate single click',()=>{
  const {container}=mount('unused','receiver');
  const icon=container.querySelector('.dev-ico[data-glyph="mouse"]')!;
  fireEvent.click(icon,{detail:1});fireEvent.click(icon,{detail:2});
  expect(backend.writes).toHaveLength(1);
  expect(icon.getAttribute('aria-label')).toContain(': local');
  expect(icon.getAttribute('aria-label')).not.toContain('Double-click');
});
it('a disabled keyboard single click restores shared after enabling its previously local mode',async()=>{
  backend.snapshot=cards('unused','receiver');
  backend.snapshot.cards[0].status!.keyboard={...backend.snapshot.cards[0].status!.keyboard,configuredMode:'local',icon:'disabled',disabled:true};
  agent.adopt('cards',backend.snapshot);
  const {container}=render(<App/>);
  const icon=()=>container.querySelector<HTMLButtonElement>('.dev-ico[data-glyph="keyboard"]')!;
  fireEvent.click(icon(),{detail:1});
  expect(icon().getAttribute('aria-label')).toContain(': shared');
  expect(backend.writes).toHaveLength(1);
  const enabled=cards('unused','receiver',false,2);
  enabled.cards[0].status!.keyboard={...enabled.cards[0].status!.keyboard,configuredMode:'local',icon:'local'};
  await finish(0,enabled);
  expect(backend.writes).toHaveLength(2);
  expect(icon().getAttribute('aria-label')).toContain(': shared');
  await finish(1,cards('unused','receiver',false,3));
  expect(icon().getAttribute('aria-label')).toContain(': shared');
});

it.each(['exit','forwarding'] as const)('retains a mute after switching to %s until owner controls arrive',async target=>{
  const {container}=mount('unused','receiver');
  if(target==='exit')fireEvent.keyDown(container.querySelectorAll('.dev-ico')[2],{key:'Enter',shiftKey:true});
  else fireEvent.click(container.querySelector('[data-glyph="speaker"]')!);
  // Optimistic mode permits a mute before the mode receipt/control facts arrive.
  fireEvent.click(container.querySelector('[data-glyph="speaker"]')!);
  expect(backend.writes).toHaveLength(1);
  const mode=target==='exit'?'exit':'forwarding';
  const gap=cards(mode,'receiver',false,2);
  if(target==='exit'){gap.exitVolume!.canSet=false;gap.exitVolume!.versionToken=null;gap.exitVolume!.volumePercent=null;gap.exitVolume!.muted=null;gap.exitVolume!.condition='state_unknown';}
  else {gap.cards[0].status!.speaker.forwardingControlsToken=null;gap.cards[0].status!.speaker.forwarding=null;}
  await finish(0,gap);
  expect(notices()).toEqual([]);
  expect(backend.writes).toHaveLength(1);
  backend.snapshot=cards(mode,'receiver',false,3);
  await act(async()=>{agent.receive({type:'device_cards',data:backend.snapshot!});});
  expect(backend.writes).toHaveLength(2);
  expect(backend.writes[1]).toMatchObject({method:target==='exit'?'set_exit_volume':'set_forwarding_controls',params:{versionToken:(target==='exit'?'exit-volume':'forward-volume')+':3',muted:true}});
  await finish(1,cards(mode,'receiver',true,4));
  expect(notices()).toEqual([]);
  expect(document.querySelector('.ok-toast:not([data-leaving])')).toBeNull();
});

it('waits for exit identity instead of applying the output slider to forwarding gain',async()=>{
  const {container}=mount('unused','receiver');
  fireEvent.keyDown(container.querySelectorAll('.dev-ico')[2],{key:'Enter',shiftKey:true});
  fireEvent.keyDown(container.querySelector('[role="slider"]')!,{key:'ArrowRight'});
  const gap=cards('exit','receiver',false,2);gap.exitVolume=null;
  await finish(0,gap);
  expect(backend.writes).toHaveLength(1);
  backend.snapshot=cards('exit','receiver',false,3);
  await act(async()=>{agent.receive({type:'device_cards',data:backend.snapshot!});});
  expect(backend.writes[1]).toMatchObject({method:'set_exit_volume',params:{versionToken:'exit-volume:3',volumePercent:71}});
  expect(notices()).toEqual([]);
});

it.each(['speaker'] as const)('drops a queued %s mute if an external role change invalidates it',async _kind=>{
  const {container}=mount('exit','source');
  const icon=container.querySelector('[data-glyph="speaker"]')!;
  fireEvent.click(icon);fireEvent.click(icon);
  const changed=cards('forwarding','receiver',false,2);
  {changed.cards[0].status!.speaker.forwardingControlsToken=null;changed.cards[0].status!.speaker.forwarding=null;}
  backend.snapshot=changed;
  await act(async()=>{
    agent.receive({type:'device_cards',data:changed});
    agent.receive({type:'device_control_completed',data:{requestId:String(backend.writes[0].params.requestId),result:{outcome:'refused',reason:'stale_revision',unknownCode:null}}});
  });
  expect(backend.writes).toHaveLength(1);
  expect(notices()).toEqual([]);
  expect(document.querySelector('.ok-toast:not([data-leaving])')).toBeNull();
});

it.each(['refused','failed'] as const)('silently rolls back backend volume_unsupported (%s) without retrying a native endpoint',async outcome=>{
  const {container}=mount('exit','source');
  fireEvent.click(container.querySelector('[data-glyph="speaker"]')!);
  await act(async()=>{agent.receive({type:'device_control_completed',data:{requestId:String(backend.writes[0].params.requestId),result:{outcome,reason:'volume_unsupported',unknownCode:null}}});});
  expect(backend.writes).toHaveLength(1);
  expect(container.querySelector('[data-glyph="speaker"] [data-badge="mute"]')).toBeNull();
  expect(notices()).toEqual([]);
  expect(document.querySelector('.ok-toast:not([data-leaving])')).toBeNull();
});

it.each(['speaker'] as const)('rebases a stale %s volume revision and sends the latest absolute mute',async kind=>{
  const {container}=mount('exit','source');
  fireEvent.click(container.querySelector('[data-glyph="speaker"]')!);
  await act(async()=>{agent.receive({type:'device_control_completed',data:{requestId:String(backend.writes[0].params.requestId),result:{outcome:'refused',reason:'stale_revision',unknownCode:null}}});});
  expect(backend.writes).toHaveLength(1);
  backend.snapshot=cards('exit','source',false,2);
  await act(async()=>{agent.receive({type:'device_cards',data:backend.snapshot!});});
  // Mute clicks are final writes and bypass the drag spacing interval.
  expect(backend.writes[1]).toMatchObject({params:{versionToken:(kind==='speaker'?'exit-volume':'mic-volume')+':2',muted:true}});
  await finish(1,cards('exit','source',true,3));
  expect(notices()).toEqual([]);
  expect(document.querySelector('.ok-toast:not([data-leaving])')).toBeNull();
});


it('a unified disabled keyboard unlocks to shared with one frozen v1 command',async()=>{
  backend.snapshot=cards('unused','receiver');
  backend.snapshot.cards[0].status!.keyboard={...backend.snapshot.cards[0].status!.keyboard,configuredMode:'shared',icon:'disabled',disabled:true};
  agent.adopt('cards',backend.snapshot);
  const {container}=render(<App/>);
  const icon=()=>container.querySelector<HTMLButtonElement>('.dev-ico[data-glyph="keyboard"]')!;
  fireEvent.click(icon(),{detail:1});
  expect(backend.writes).toHaveLength(1);
  await finish(0,cards('unused','receiver',false,2));
  expect(backend.writes).toHaveLength(1);
  expect(icon().getAttribute('aria-label')).toContain(': shared');
});
