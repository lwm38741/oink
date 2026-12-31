import type { DeviceCardsView, DeviceCard, CardAction, DeviceControlFailure } from '../api/cards';
import type { ControlAction, ControlObservation } from './controlActions';
import { resourceAction } from './project';

/** The refusal for a card action that cannot be invoked. A card's own
 * unavailable reason is shown for every resource (oinkvm/oink#32: an exit
 * selection refused for a real reason must not read "unsupported"). */
export function refusalFor(command:CardAction|null|undefined,_action:ControlAction):DeviceControlFailure {
  const reason=command?.kind==='unavailable'?command.reason:'unsupported';
  return reason==='state_unknown'||reason==='state_stale'?'state_conflict':reason==='remote_fault'?'resource_fault':reason;
}

export function controlCommand(card:DeviceCard,action:ControlAction):CardAction|null|undefined {
  if(action.kind==='card')return resourceAction(card,action.resource,action.desired);
  if(action.kind==='speaker')return resourceAction(card,'speaker',action.mode);
  return null;
}
export function volumeFacts(cards:DeviceCardsView|null,device:string) {
  const status=cards?.cards.find(c=>c.device===device)?.status;
  const exit=cards?.exitVolume;
  if(exit?.receiverDevice===device)return exit.canSet&&exit.versionToken&&exit.volumePercent!==null&&exit.muted!==null
    ?{token:exit.versionToken,volume:exit.volumePercent,muted:exit.muted,exit:true}:null;
  const sp=status?.speaker;
  return sp?.forwardingControlsToken&&sp.forwarding?{token:sp.forwardingControlsToken,volume:sp.forwarding.volumePercent,muted:sp.forwarding.muted,exit:false}:null;
}
/** Missing owner controls can lag a confirmed mode. Never substitute source
 * gain for output volume. */
export function volumeReadiness(cards:DeviceCardsView|null,device:string,action:Extract<ControlAction,{kind:'speakerVolume'}>):'ready'|'wait'|'drop' {
  const card=cards?.cards.find(c=>c.device===device),s=card?.status;
  if(!card)return 'ready'; // dispatch keeps the existing offline failure
  if(!s)return 'wait';
    if((s.speaker.icon==='exit')!==action.output)return 'drop';
    if(action.output) {
      const exit=cards?.exitVolume;
      if(exit?.receiverDevice!==device)return 'wait';
      if(exit.condition==='unsupported')return 'drop';
    } else if(cards?.exitVolume?.receiverDevice===device)return 'wait';
  return volumeFacts(cards,device)?'ready':'wait';
}
export function controlObservation(cards:DeviceCardsView|null,device:string,action:ControlAction):ControlObservation {
  const card=cards?.cards.find(c=>c.device===device),s=card?.status;
  if(!card)return {token:null,matches:false};
  if(action.kind==='speakerVolume'){
    const facts=volumeFacts(cards,device);
    return {volumeReadiness:volumeReadiness(cards,device,action),token:facts?.token??null,matches:!!facts&&(action.kind!=='speakerVolume'||facts.exit===action.output)&&facts.volume===action.volume&&facts.muted===action.muted};
  }
  const command=controlCommand(card,action);
  const token=command?.kind==='invoke'?command.token:null;
  if(action.kind==='speaker')return {token,matches:s?.speaker.icon===action.mode};
  const desired=action.desired;
  switch(action.resource){
    case 'pause':return {token,matches:card.pause?.paused===desired};
    case 'game':return {token,matches:s?.game.preference===desired};
    case 'screen':return {token:desired==='locked'?cards?.revision??null:token,matches:desired==='locked'
      ?s?.cursor.lockedDevice===device||s?.cursor.icon==='locked'
      :!!s&&s.cursor.lockedDevice!==device&&s.cursor.icon!=='locked'&&s.screen.configuredMode===(desired==='shared'?'shared':'local')};
    case 'keyboard':return {token,intermediate:!!s?.keyboard.disabled&&desired!=='disabled'&&s.keyboard.configuredMode!==desired,matches:!!s&&(desired==='disabled'?s.keyboard.disabled===true:!s.keyboard.disabled&&s.keyboard.configuredMode===desired)};
    case 'mouse':return {token,matches:s?.[action.resource].icon===desired};
  }
}
