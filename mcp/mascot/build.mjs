// Run npm ci --ignore-scripts && npm run build only when updating the embedded bundle.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { gzipSync } from 'node:zlib';
import { build } from 'esbuild';

const repo = 'https://github.com/AaravKumar11/mascotkit';
const revision = '269e2bacaf3837b4fbf79fa66a9c3d7c9a9a507f';
const tmp = mkdtempSync('node_modules/mascotkit-');
try {
  const git = (...args) => execFileSync('git', ['-C', tmp, ...args]);
  git('init', '-q');
  git('fetch', '-q', '--depth=1', repo, revision);
  git('checkout', revision, '--', 'src/mascot', 'LICENSE');
  // Omit the unused accessory library. Pass the same time offset to both eyes
  // of each model so the agents sharing the studio don't all blink at once.
  writeFileSync(tmp + '/src/mascot/accessories.tsx', 'export const ACCESSORY_MODELS = {};');
  const face = tmp + '/src/mascot/face.tsx';
  const source = readFileSync(face, 'utf8');
  const staggered = source.replace('clock.elapsedTime % 3.6', '(clock.elapsedTime + Number(enabled)) % 3.6');
  if (source === staggered) throw new Error('Check MascotKit blink timing before updating.');
  writeFileSync(face, staggered);
  const { outputFiles, metafile } = await build({
    entryPoints: ['renderer.jsx'], write: false, bundle: true, minify: true,
    format: 'esm', jsx: 'automatic', metafile: true,
    define: { 'process.env.NODE_ENV': '"production"' },
    alias: {
      'mascotkit': resolve(tmp, 'src/mascot'),
      '@react-three/drei': '@react-three/drei/core/RoundedBox.js',
    },
  });
  const notices = new Set([repo + ' @ ' + revision, readFileSync(tmp + '/LICENSE', 'utf8')]);
  for (const file in Object.values(metafile.outputs)[0].inputs) {
    const dir = file.match(/^.*node_modules\/(?:@[^/]+\/)?[^/]+/)?.[0];
    if (!dir || dir === tmp) continue;
    const license = dir === 'node_modules/@react-three/fiber' ? readFileSync('LICENSE.fiber', 'utf8') : ['LICENSE', 'LICENSE.md', 'LICENSE.txt'].map(name => {
      try { return readFileSync(dir + '/' + name, 'utf8'); } catch { return null; }
    }).find(Boolean);
    if (!license) throw new Error('Missing license for ' + dir);
    notices.add(dir.split('node_modules/').at(-1) + '\n' + license);
  }
  const bundle = '/*!\n' + [...notices].join('\n').replaceAll('*/', '* /') + '\n*/\n' + outputFiles[0].text;
  writeFileSync('../src/mascotkit.js.gz', gzipSync(bundle, { level: 9 }));
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
