import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import 'oink-ui/styles.css';
import './app.css';
import { StartupWindow } from './window/StartupPanel';
import { App } from './App';
import { agent, start, waitForStartup } from './api/store';
import { setLanguage } from './i18n';
{
 // Resolve the route, platform and preferences before React's first render.
 // start() subscribes before querying, preserving events during initial load.
 const view = new URLSearchParams(location.search).get('view') ?? 'main';
 const root = createRoot(document.getElementById('root')!);
 void (async () => {
  if (view === 'main') await waitForStartup(raw => root.render(<StartupWindow raw={raw}/>));
  await start(view);
  const preferences = agent.get().localPreferences;
  if (preferences) setLanguage(preferences.ui_language);
  root.render(<StrictMode><App /></StrictMode>);
 })();
}
