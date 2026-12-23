import { useSyncExternalStore } from 'react';
import { toast } from 'oink-ui';
import { api, call, onAgentEvent, shell } from './client';
import { ApiFailure, toFailure, inTauri, transport } from './transport';
import { problemText, tr } from '../i18n';
import type * as T from './types';
import type { DeviceCardsView, DeviceControlCompleted, DeviceControlReply } from './cards';
import { pairingApi } from './pairing';
import type { PairingEvent, PairingSnapshot, NearbySnapshot } from './pairing';
import { createCardSignalsStore } from './cardSignals';
export type DurablePairingEvent = Extract<PairingEvent,{type:'pairing_failed'|'pairing_completed'}>;

export type ProductEvent = T.ApiEvent | PairingEvent
  | { type: 'device_cards'; data: DeviceCardsView }
  | { type: 'device_card_signals'; data: import('./cards').DeviceCardSignals }
  | { type: 'ui_preferences'; data: import('../settings/model').LocalPreferences }
  | DeviceControlCompleted;
export interface AgentState {
  boot: T.BootInfo | null;
  localPreferences: import('../settings/model').LocalPreferences | null;
  cards: DeviceCardsView | null;
  overview: T.Overview | null;
  network: T.NetworkInfo | null;
  nearby: NearbySnapshot | null;
  pairings: PairingSnapshot | null;
  pairingEvents: DurablePairingEvent[];
  input: T.InputSettings | null;
  launch: T.LaunchAtLoginStatus | null;
  audio: T.AudioStatus | null;
  microphonePlugin: T.MicrophonePluginStatus | null;
  permissions: T.PermissionItem[];
  /** @deprecated Legacy bottom-centred backend notice; new code must use the in-app oink-ui toast instead. */
}
const initial = (): AgentState => ({ launch: null, localPreferences: null, boot: null, cards: null, overview: null, network: null, nearby: null, pairings: null, pairingEvents: [], input: null, audio: null, microphonePlugin:null, permissions: [] });

/** A stream belongs to one subscription; a late query cannot select another stream. */
export function acceptSnapshot<T extends { stream: string; revision: string }>(current: T | null, incoming: T): T | null {
  if (!/^\d+$/.test(incoming.revision)) return current;
  if (!current) return incoming;
  if (current.stream !== incoming.stream) return current;
  return BigInt(incoming.revision) > BigInt(current.revision) ? incoming : current;
}


export function backendFailureDetail(detail: string): string {
  const exited = /^backend_exited:(\d+)$/.exec(detail);
  return exited ? tr('后台启动后退出（退出码 {0}）', `${exited[1]} / 0x${Number(exited[1]).toString(16).toUpperCase().padStart(8,'0')}`) : detail;
}
function requestProblem(code: string, detail?: string) {
  if(code==='volume_unsupported')return;
  // A failed request is a receipt, not a retained statement about backend health.
  // The native shell owns the authenticated subscription and exits on its loss.
  const description = detail ? backendFailureDetail(detail) : undefined;
  toast.danger({ id: `request:${code}`, title: problemText(code), duration: description ? 0 : 4200,
    ...(description ? { description, action: {label:tr('复制错误详情'), onClick:()=>{void navigator.clipboard.writeText(description);} } } : {}) });
}
function requestFailure(error: unknown) { const failure=toFailure(error); requestProblem(failure.problem.code, failure.detail); }
/** Legacy bottom-centred notices are no longer shown; their codes go to the UI log. */
function logNotice(code: string) { void shell.logNotice(code).catch(() => {}); }

/** App catches show backend unavailability with its typed detail; other legacy
 * action failures keep their existing log-only (or suppressed) behavior. */
export function reportBackendFailure(error: unknown) {
  const failure = error instanceof ApiFailure ? error : undefined;
  const code: string = failure?.problem.code ?? 'unavailable';
  if (code === 'unavailable' || code === 'local_service_unavailable') {
    requestProblem(code === 'unavailable' ? 'backend_failed' : code, failure?.detail);
    return;
  }
  if (code && code !== 'volume_unsupported' && code !== 'outcome_unknown') logNotice(code);
}

export function createAgentStore() {
  const cardSignals = createCardSignalsStore();
  let state = initial();
  let generation = 0;
  const listeners = new Set<() => void>();
  const eventListeners = new Set<(event:ProductEvent)=>void | boolean>();
  let initialPairEvents:PairingEvent[] = [], initialNearbyEvents:PairingEvent[] = [];
  const revisions = new Map<keyof AgentState, number>();
  const set = (patch: Partial<AgentState>) => { state = { ...state, ...patch }; listeners.forEach(l => l()); };
  const adopt = <K extends keyof AgentState>(key: K, value: AgentState[K]) => {
    revisions.set(key, (revisions.get(key) ?? 0) + 1);
    set({ [key]: value });
  };
  const receive = (event: ProductEvent, publish = true) => {
    if (event.type === 'device_card_signals') { cardSignals.receive(event.data); return; }
    // A live control may own retries and final error presentation for its exact
    // request. Other refusals still use the global receipt/toast path.
    let handled = false;
    if (publish) eventListeners.forEach(listener => { if (listener(event) === true) handled = true; });
    switch (event.type) {
      case 'no_shared_microphone': return void toast.info({title:tr('当前没有设备共享麦克风')});
      case 'device_cards': {
        const cards=acceptSnapshot(state.cards,event.data);
        if (cards) cardSignals.seed(cards);
        revisions.set('cards',(revisions.get('cards')??0)+1);
        return set({cards});
      }
      case 'device_control_completed': {
        const result=event.data.result;
        const failed=result.outcome==='failed'||result.outcome==='refused';
        if(!handled&&failed&&result.reason!=='volume_unsupported'&&result.reason!=='outcome_unknown')logNotice(result.reason);
        return;
      }
      // Native shell owns activation intent; replaying this as shell.open would
      // turn a backend notification into a second user-activation request.
      case 'show_window': return;
      case 'ui_preferences': return adopt('localPreferences', event.data);
      case 'overview': return adopt('overview', event.data);
      case 'nearby_snapshot': {
        if(state.nearby && BigInt(event.data.revision)<BigInt(state.nearby.revision))return;
        adopt('nearby',event.data);const events=initialNearbyEvents;initialNearbyEvents=[];events.forEach(event=>receive(event,false));return;
      }
      case 'nearby_changed': {
        if (!state.nearby) { initialNearbyEvents.push(event); return; }
        if (BigInt(event.data.revision) < BigInt(state.nearby.revision)) return;
        // Snapshots list rows in device-id order; keep that order across deltas so an
        // updated address or discovery source never moves a row to the end.
        const rows=state.nearby.rows.filter(row=>!event.data.removed.includes(row.device) && !event.data.upserts.some(next=>next.device===row.device));
        return adopt('nearby',{revision:event.data.revision,rows:[...rows,...event.data.upserts].sort((a,b)=>a.device<b.device?-1:a.device>b.device?1:0)});
      }
      case 'pairing_changed': {
        if (!state.pairings) { initialPairEvents.push(event); return; }
        if (BigInt(event.data.revision) < BigInt(state.pairings.revision)) return;
        return adopt('pairings',{...state.pairings,revision:event.data.revision,sessions:[...state.pairings.sessions.filter(p=>p.id!==event.data.view.id),event.data.view]});
      }
      case 'pairing_requests_changed': {
        if (!state.pairings) { initialPairEvents.push(event); return; }
        if (BigInt(event.data.revision) < BigInt(state.pairings.revision)) return;
        return adopt('pairings',{...state.pairings,revision:event.data.revision,requests:event.data.requests});
      }
      case 'pairing_completed': case 'pairing_failed':
        return set({pairingEvents:[...state.pairingEvents.filter(e=>e.data.event_id!==event.data.event_id),event]});
      case 'launch_at_login': return adopt('launch',event.data);
      case 'input_settings': return adopt('input', event.data);
      case 'audio': return adopt('audio', event.data);
      case 'permissions': return adopt('permissions', event.data);
      case 'emergency_stop': return logNotice('emergency_stop');

    }
  };
  const query = async <K extends keyof AgentState>(key: K, fetch: () => Promise<AgentState[K]>, snapshot = false) => {
    const sent = revisions.get(key) ?? 0, session = generation;
    let value: AgentState[K];
    try { value = await fetch(); }
    catch (error) {
      // Apply the same lifetime/revision rule to failed replies as to successful
      // ones. A retired request must not report an outage after fresh facts won.
      // Command callers also use query() to adopt their returned state. Their
      // failure remains a receipt even if another command published newer facts.
      if (snapshot && (generation !== session || (revisions.get(key) ?? 0) !== sent)) return;
      throw error;
    }
    if (generation !== session) return;
    if(key==='cards'&&value){receive({type:'device_cards',data:value as DeviceCardsView},false);return;}
    if (key==='pairings' && !state.pairings) {
      adopt(key,value); const events=initialPairEvents; initialPairEvents=[]; events.forEach(event=>receive(event,false)); return;
    }
    if (key==='nearby' && !state.nearby) {
      adopt(key,value); const events=initialNearbyEvents; initialNearbyEvents=[]; events.forEach(event=>receive(event,false)); return;
    }
    if ((revisions.get(key) ?? 0) === sent) adopt(key, value);
  };
  return {
    cardSignals,
    get: () => state,
    subscribe: (listener: () => void) => { listeners.add(listener); return () => { listeners.delete(listener); }; },
    receive, query, adopt,
    refresh: <K extends keyof AgentState>(key: K, fetch: () => Promise<AgentState[K]>) => query(key, fetch, true),
    controlReply: (reply: DeviceControlReply) => { if (reply.type === 'device_control_completed') receive(reply); },
    onEvent: (listener:(event:ProductEvent)=>void | boolean) => {eventListeners.add(listener);return()=>{eventListeners.delete(listener);};},
    consumePairingEvent: (id:string) => set({pairingEvents:state.pairingEvents.filter(event=>event.data.event_id!==id)}),
    reset: () => { generation++; revisions.clear(); cardSignals.reset(); initialPairEvents=[]; initialNearbyEvents=[]; set(initial()); },
    /** @deprecated Logs the legacy bottom-centred notice; nothing is shown. New code must use the in-app oink-ui toast instead. */
    fail: (reason: string, detail?: unknown) => {
      if(reason==='volume_unsupported'||reason==='outcome_unknown')return;
      if (reason === 'unavailable' || reason === 'local_service_unavailable') {
        // Legacy catch-all callers have no evidence of IPC loss. Only the typed
        // transport problem may say that the local service could not be reached.
        requestProblem(reason === 'unavailable' ? 'backend_failed' : reason, typeof detail === 'string' ? detail : undefined);
        return;
      }
      if(reason)logNotice(reason);
    },
  };
}
export const agent = createAgentStore();
let stopped: (() => void) | null = null;
let starting: Promise<void> | null = null;
let microphoneWarmup: ReturnType<typeof setTimeout> | null = null;
let warmupGeneration=0;
async function warmMicrophonePlugin(generation:number):Promise<void> {
  await agent.refresh('microphonePlugin', api.microphonePluginStatus);
  if(generation===warmupGeneration&&agent.get().microphonePlugin?.refreshing) {
    microphoneWarmup=setTimeout(()=>{void warmMicrophonePlugin(generation).catch(requestFailure);},750);
  }
}
/** The main shell can show the launch diagnosis before any backend-dependent
 * query runs. A watch on native state also covers errors before WebView creation. */
export async function waitForStartup(show: (detail: string) => void): Promise<void> {
  if (!inTauri) return;
  const {listen} = await import('@tauri-apps/api/event');
  let connected!: () => void;
  const ready = new Promise<void>(resolve => { connected = resolve; });
  const present = (state: string) => {
    if (state === 'ready') connected();
    else if (state !== 'starting') show(state);
  };
  let received = false;
  const stop = await listen<string>('startup-changed', event => {
    received = true;
    present(event.payload);
  });
  try {
    // Listen first. A notification during the snapshot read is newer than or
    // equivalent to the snapshot. Backend readiness is terminal for this UI.
    const state = await transport.shell<string>('startup_status');
    if (!received || state === 'ready') present(state);
    await ready;
  } finally { stop(); }
}
export function start(view = 'main'): Promise<void> {
  if (starting) return starting;
  starting = (async () => {
    try {
      stopped = await onAgentEvent(agent.receive);
      const boot = await shell.bootInfo();
      agent.adopt('boot', boot);
      if(view!=='main'&&view!=='panel'){await agent.refresh('localPreferences',()=>call<import('../settings/model').LocalPreferences>('ui_preferences'));return;}
      const settle = (queries: Promise<void>[]) => Promise.allSettled(queries.map(p => p.catch(requestFailure)));
      void settle([
        warmMicrophonePlugin(warmupGeneration),
        agent.refresh('network', api.networkInfo), agent.refresh('nearby', pairingApi.nearby), agent.refresh('pairings', pairingApi.pairings),
      ]);
      await settle([
        agent.refresh('launch', api.launchAtLoginStatus), agent.refresh('localPreferences', () => call<import('../settings/model').LocalPreferences>('ui_preferences')), agent.refresh('cards', api.deviceCards),
        agent.refresh('overview', api.overview),
        agent.refresh('input', api.inputSettings),
        agent.refresh('audio', api.audioStatus),
        agent.refresh('permissions', api.permissions),
      ]);

    } catch (error) { requestFailure(error); }
  })();
  return starting;
}
export function stop() { warmupGeneration++; if(microphoneWarmup!==null)clearTimeout(microphoneWarmup); microphoneWarmup=null; stopped?.(); stopped = null; starting = null; agent.reset(); }
export function useAgent(): AgentState { return useSyncExternalStore(agent.subscribe, agent.get); }
