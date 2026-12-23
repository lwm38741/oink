// @vitest-environment jsdom
import { act, cleanup, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { agent } from '../api/store';
import { pairingApi } from '../api/pairing';
import { setLanguage } from '../i18n';
import { usePairing } from './usePairing';
vi.mock('oink-ui', () => ({ speed: () => 1, toast: vi.fn() }));
beforeEach(() => { setLanguage('en'); vi.clearAllMocks(); });
afterEach(() => { cleanup(); agent.reset(); vi.restoreAllMocks(); });

it.each([false,true])('rejects only the selected pairing request (active session=%s)',async active=>{
  const cancel = vi.spyOn(pairingApi,'cancel').mockResolvedValue({type:'cancelled'});
  const decline = vi.spyOn(pairingApi,'decline').mockResolvedValue({type:'accepted'});
  const request = {id:'request-a',revision:'4',device:'peer-id',compatible:true,name:'Peer',os:'win' as const,ip:'',port:47470,deviceId:'fingerprint',sourceCount:1,targetCount:1};
  if(active) agent.adopt('pairings',{revision:'1',requests:[],sessions:[{
    id:request.id,revision:request.revision,phase:2,direction:'incoming',attempts_left:3,feedback:'waiting',terminal:null,
    peer:{expected_id:request.device,verified:null,address:{family:0,address:[192,0,2,1],port:47470,interface_scope:0}},
  }]});
  const {result}=renderHook(()=>usePairing());
  await act(async()=>result.current.actions.reject(request));
  expect(active?cancel:decline).toHaveBeenCalledExactlyOnceWith('request-a','4');
  expect(active?decline:cancel).not.toHaveBeenCalled();
  expect(result.current.actions).not.toHaveProperty('block');
});
