import { readFileSync } from 'node:fs';
import { defineConfig } from 'vite';

const version = /^version = "(.*)"/m.exec(readFileSync('../Cargo.toml', 'utf8'))?.[1];

export default defineConfig(({ command }) => ({
  define: {
    __VERSION__: JSON.stringify(version),
    __UPDATE_URL__: JSON.stringify(process.env.TUNNELER_UPDATE_URL ?? ''),
  },
  // Relative URLs in the build so the client also works behind a path prefix
  // (for example mounted at `/tunneler/` behind a reverse proxy). The dev
  // server always serves the root.
  base: command === 'build' ? './' : '/',
  build: {
    target: 'es2022',
    rollupOptions: {
      input: { index: 'index.html', rules: 'rules.html' },
    },
  },
  server: {
    fs: { allow: ['..'] },
    proxy: {
      '/ws': { target: 'ws://localhost:1989', ws: true },
      '/signal': { target: 'ws://localhost:1989', ws: true },
      '/health': { target: 'http://localhost:1989' },
      '/rooms': { target: 'http://localhost:1989' },
      '/ice': { target: 'http://localhost:1989' },
      '/addresses': { target: 'http://localhost:1989' },
      '/tunnel': { target: 'http://localhost:1989' },
    },
  },
}));
