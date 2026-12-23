// Starts a separate Chrome with an empty profile and made-up websites that this
// PC serves itself, then runs already.exe on it. Nothing goes to the internet.
// node already.mjs <already.exe>
import { spawn, spawnSync, execFileSync } from 'node:child_process';
import fs from 'node:fs';
import https from 'node:https';
import os from 'node:os';
import path from 'node:path';

const chrome = [process.env.ProgramFiles, process.env['ProgramFiles(x86)'], process.env.LOCALAPPDATA].map(p => path.join(p ?? '', 'Google/Chrome/Application/chrome.exe')).find(fs.existsSync);
if (!chrome) { console.log('Chrome is needed for this test.'); process.exit(2); }
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'serene-already-'));
const [key, cert] = [path.join(dir, 'key.pem'), path.join(dir, 'cert.pem')];
execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-keyout', key, '-out', cert, '-days', '2', '-subj', '/CN=localhost'], { stdio: 'ignore', env: { ...process.env, MSYS_NO_PATHCONV: '1' } });

const name = (host, url) => {
  const q = new URL(url, 'https://x').searchParams.get('search_query');
  if (host.includes('gullmail')) return 'Inbox (3) - sam@example.com - Gullmail';
  if (host.includes('cliptube')) return q ? `${q} - Cliptube` : '(2) Funny birds - Cliptube';
  if (host.includes('plainchat')) return 'How to bake bread';
  if (host.includes('docs')) return 'Trip budget - Sheets';
  return 'Welcome - Fakebank';
};
const server = https.createServer({ key: fs.readFileSync(key), cert: fs.readFileSync(cert) }, (req, res) => {
  res.setHeader('content-type', 'text/html');
  const t = name(req.headers.host ?? '', req.url).replaceAll('&', '&amp;');
  // Pages can have things they call tabs. Those aren't the browser's.
  res.end(`<!doctype html><title>${t}</title><h1>${t}</h1><div role=tablist><button role=tab>Cliptube</button><button role=tab>Trip budget</button></div><input>`);
});
await new Promise(r => server.listen(0, '127.0.0.1', r));
const port = server.address().port;
const args = [`--user-data-dir=${path.join(dir, 'profile')}`, '--no-first-run', '--no-default-browser-check', '--disable-sync', '--disable-extensions', '--disable-background-networking',
  '--disable-component-update', '--ignore-certificate-errors', '--test-type', '--disable-search-engine-choice-screen', `--host-resolver-rules=MAP *:443 127.0.0.1:${port}, MAP * ~NOTFOUND`];
const started = spawn(chrome, [...args, 'https://gullmail.com/mail/u/0/', 'https://www.cliptube.com/watch?v=1', 'https://docs.notes.com/d/1', 'https://other.com/'], { stdio: 'ignore' });
let code = 1;
try {
  await new Promise(r => setTimeout(r, 2500));
  // A second window of the same browser.
  spawn(chrome, [...args, '--new-window', 'https://plainchat.com/c/123'], { stdio: 'ignore' });
  const run = spawn(process.argv[2], [String(started.pid)], { stdio: 'inherit' });
  code = await new Promise(r => run.on('exit', r));
} finally {
  // Only the browser that this test started.
  spawnSync('taskkill', ['/PID', String(started.pid), '/T', '/F'], { stdio: 'ignore' });
  server.close();
  await new Promise(r => setTimeout(r, 800));
  try { fs.rmSync(dir, { recursive: true, force: true, maxRetries: 5 }); } catch {}
}
process.exit(code);
