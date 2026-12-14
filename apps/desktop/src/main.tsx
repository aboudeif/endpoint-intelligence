import { StrictMode, useState } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import { ErrorBoundary } from './components/ErrorBoundary';
import './styles.css';

const rootElement = document.getElementById('root');
if (!rootElement) throw new Error('Missing #root element');

function Root() {
  const [generation, setGeneration] = useState(0);
  return (
    <ErrorBoundary key={generation} onReset={() => setGeneration((value) => value + 1)}>
      <App />
    </ErrorBoundary>
  );
}

createRoot(rootElement).render(
  <StrictMode>
    <Root />
  </StrictMode>,
);
