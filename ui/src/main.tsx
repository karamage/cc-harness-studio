import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import './index.css';
import App from './App';
import { SettingsAwareI18nProvider, SettingsProvider } from './settings/SettingsContext';

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <SettingsProvider>
      <SettingsAwareI18nProvider>
        <App />
      </SettingsAwareI18nProvider>
    </SettingsProvider>
  </StrictMode>,
);
