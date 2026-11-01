import { defineConfig } from 'vitest/config';
import react from '@vitejs/plugin-react';

export default defineConfig({
  plugins: [react()],
  test: {
    environment: 'jsdom',
    globals: true,
    setupFiles: ['./src/test-setup.ts'],
    // Node 25 and later define a global localStorage of their own. Without
    // --localstorage-file it is unusable, and it hides jsdom's working one,
    // so every test that touches storage fails. Turn Node's off in the workers.
    poolOptions: {
      forks: { execArgv: ['--no-experimental-webstorage'] },
    },
  },
});
