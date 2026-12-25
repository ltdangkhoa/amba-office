/**
 * A QA run: one scenario against a real Tauri app (debug build by default, real Rust side, real
 * webview, real Office engine), driven by the in-page harness in `../web`. macOS and Windows;
 * the per-OS bits live in ./platform.mjs, and screenshots and the invisibility guard are
 * macOS-only (soft-fail in the harness). The app's own script calls `runQa(app, argv)`.
 *
 * Invisible: the app never shows a window, never activates and sends no OS input. A watchdog in
 * the app quits it with exit code 3 and `guard.json` if it ever becomes active or its window key
 * or visible; the run then stops.
 * Isolation: the app gets a scratch HOME (`$TMPDIR/amba-qa-*`) and loads its frontend from its
 * own Vite server, never on the app's forbidden ports. Fixtures are synthetic, made by the app
 * (`qa_fixture`).
 *
 * Output: <report root>/<scenario>/<timestamp>/report.json + PNGs + app.log.
 * The options are in ../README.md.
 */
import { spawn, spawnSync } from 'node:child_process';
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync, createWriteStream } from 'node:fs';
import { createConnection } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { appBinary, launchBlocker, viteCommand } from './platform.mjs';
import { summarize } from './summary.mjs';

/**
 * What a run needs to know about the app.
 * @typedef {{
 *   name: string,
 *   root: string,
 *   manifest: string,
 *   targetDir?: string,
 *   package: string | null,
 *   binary: string,
 *   defaultScenario: string,
 *   forbiddenPorts: number[],
 *   reportRoot: string,
 *   scenarioEnv: Record<string, Record<string, string>>,
 *   beforeBuild: (run: RunCommand) => string | null,
 *   beforeRun: (run: RunCommand) => string | null,
 *   viteEnv: (options: QaOptions) => Record<string, string>,
 *   logFilter: string,
 * }} QaApp
 * `name` is the app's own. `root` is where Vite, `git` and cargo run; `manifest` may be relative
 * to it. `targetDir` is cargo's build folder (`CARGO_TARGET_DIR` wins; without either, `target` beside
 * the manifest). `package` is cargo's `-p` (null: the manifest's own). `scenarioEnv` holds the variables
 * the shipped app runs with, per scenario. `beforeBuild` and `beforeRun` answer what went wrong,
 * or null. `viteEnv` adds variables to the QA Vite server.
 *
 * @typedef {(cmd: string, args: string[], env?: Record<string, string>) => number} RunCommand
 * Runs a command in `root`; answers its exit status.
 *
 * @typedef {{
 *   scenario: string, port: number, timeoutSec: number, saveIdle: string, profile: string,
 *   steps: string[], extraEnv: Record<string, string>, root: string, manifest: string,
 *   targetDir: string, bin: string, build: boolean, keep: boolean, verifyLayout: boolean,
 * }} QaOptions
 */

/** The time limit of a run, seconds, and of the scenarios that need longer. */
const DEFAULT_LIMIT = 600;
const LIMITS = JSON.parse(readFileSync(join(import.meta.dirname, 'limits.json'), 'utf8'));

/** A command line the run refuses (exit code 2). */
export class UsageError extends Error {}

/**
 * The options of a run from its command line; throws `UsageError`.
 * @param {QaApp} app
 * @param {string[]} args
 * @returns {QaOptions}
 */
export function parseOptions(app, args, { env = process.env, platform = process.platform } = {}) {
  const flag = (n) => args.includes(n);
  const option = (n, d) => {
    const i = args.indexOf(n);
    return i >= 0 && args[i + 1] ? args[i + 1] : d;
  };
  const refuse = (msg) => {
    throw new UsageError(msg);
  };

  const scenario = option('--scenario', app.defaultScenario);
  const port = Number(option('--port', '1441'));
  const timeoutSec = Number(option('--timeout', LIMITS[scenario] ?? DEFAULT_LIMIT));
  const saveIdle = option('--save-idle', '');
  if (saveIdle && !/^\d{1,4}$/.test(saveIdle)) refuse('--save-idle takes a number of milliseconds');
  const profile = option('--profile', 'debug');
  const extraEnv = {};
  args.forEach((a, i) => {
    if (a !== '--env') return;
    const m = /^([A-Za-z_][A-Za-z0-9_]*)=(.*)$/.exec(args[i + 1] ?? '');
    if (!m || (/^(TAURI_|AMBA_)/.test(m[1]) && m[1] !== 'AMBA_NO_MALLOC_REEXEC')) refuse('--env takes KEY=VALUE (not TAURI_* or AMBA_*, except AMBA_NO_MALLOC_REEXEC)');
    extraEnv[m[1]] = m[2];
  });
  // What the shipped app runs with, per scenario; an explicit `--env KEY=...` wins.
  for (const [k, v] of Object.entries(app.scenarioEnv[scenario] ?? {})) if (!(k in extraEnv)) extraEnv[k] = v;
  const root = resolve(option('--app-root', app.root));
  const manifest = option('--manifest', app.manifest);
  const targetDir = env.CARGO_TARGET_DIR || app.targetDir || join(dirname(resolve(root, manifest)), 'target');
  const bin = option('--bin', appBinary(targetDir, profile, app.binary, platform));

  const blocker = launchBlocker(platform);
  if (blocker) refuse(blocker);
  if (!/^[a-z0-9-]+$/.test(scenario)) refuse(`bad scenario name ${scenario}`);
  if (app.forbiddenPorts.includes(port)) refuse(`ports ${app.forbiddenPorts.join('/')} belong to the user's tauri dev`);
  if (profile !== 'debug' && profile !== 'perf') refuse(`--profile is debug or perf, not ${profile}`);
  // A missing or bad list is refused: it must never turn into a run of every step.
  const steps = flag('--steps') ? option('--steps', '').split(',') : [];
  for (const id of steps) if (!/^[A-Za-z0-9-]+$/.test(id) || id.startsWith('--')) refuse(`--steps takes step ids separated by commas, not "${id}"`);
  return { scenario, port, timeoutSec, saveIdle, profile, steps, extraEnv, root, manifest, targetDir, bin, build: !flag('--no-build'), keep: flag('--keep'), verifyLayout: flag('--verify-layout') };
}

/** What the page learns about the run (`__QA_RUN__`); `steps` only when some were chosen. */
export function pageRun(o, platform = process.platform) {
  return { profile: o.profile, env: o.extraEnv, platform, ...(o.steps.length ? { steps: o.steps } : {}) };
}

/** The exit code of an app that a scenario ended on purpose (`RELAUNCH_EXIT` of the Rust side). */
export const RELAUNCH_EXIT = 86;

/**
 * One report of a run whose app was relaunched: the steps of both phases, in order. A chosen step
 * is unknown only when it came up in neither.
 */
export function mergePhases(first, second) {
  const { unseen = [], ...report } = second;
  const cameUp = new Set([...first.steps.map((s) => s.id), ...(first.filtered ?? [])]);
  const unknown = unseen.filter((id) => !cameUp.has(id));
  if (unknown.length) report.error ??= `unknown step ids: ${unknown.join(', ')}`;
  if (first.filtered || second.filtered) report.filtered = [...new Set([...(first.filtered ?? []), ...(second.filtered ?? [])])];
  if (first.metrics !== undefined) report.metrics ??= first.metrics;
  return { ...report, ref: first.ref, title: first.title, startedAt: first.startedAt, steps: [...first.steps, ...second.steps] };
}

/** Cargo's arguments for the app. */
export function buildArgs(app, o) {
  return ['build', ...(o.profile === 'perf' ? ['--profile', 'perf'] : []), '--manifest-path', o.manifest, ...(app.package ? ['-p', app.package] : [])];
}

function portOpen(p) {
  return new Promise((ok) => {
    const s = createConnection({ port: p, host: '127.0.0.1' });
    s.once('connect', () => (s.destroy(), ok(true)));
    s.once('error', () => ok(false));
  });
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * Builds the app, runs one scenario and exits the process: 0 when no step failed, 1 when one did
 * or the run was cut short, 2 when it could not start.
 * @param {QaApp} qa
 * @param {string[]} argv
 */
export async function runQa(qa, argv) {
  let onDie = () => {};
  function die(msg) {
    onDie();
    console.error(`qa: ${msg}`);
    process.exit(2);
  }

  let options;
  try {
    options = parseOptions(qa, argv);
  } catch (e) {
    if (e instanceof UsageError) die(e.message);
    throw e;
  }
  const { scenario, port, timeoutSec, profile, steps, extraEnv, root, targetDir, bin } = options;

  function run(cmd, cmdArgs, env = {}) {
    const r = spawnSync(cmd, cmdArgs, { cwd: root, stdio: 'inherit', env: { ...process.env, ...env } });
    return r.status ?? 1;
  }

  // ─── Build ───
  if (options.build) {
    const refused = qa.beforeBuild(run);
    if (refused) die(refused);
    console.log(`qa: building the ${profile} app into ${targetDir}`);
    if (run('cargo', buildArgs(qa, options), { CARGO_INCREMENTAL: '0', CARGO_TARGET_DIR: targetDir }) !== 0) die('cargo build failed');
  }
  if (!existsSync(bin)) die(`no ${profile} binary at ${bin} (drop --no-build)`);
  const unready = qa.beforeRun(run);
  if (unready) die(unready);

  // ─── Scratch folders and report folder ───
  const scratch = realpathSync(mkdtempSync(join(tmpdir(), 'amba-qa-')));
  const home = join(scratch, 'home');
  const work = join(scratch, 'work');
  mkdirSync(home, { recursive: true });
  mkdirSync(work, { recursive: true });
  const stamp = new Date().toISOString().replace(/[:.]/g, '-').replace('Z', '');
  const outDir = join(qa.reportRoot, scenario, stamp);
  mkdirSync(outDir, { recursive: true });

  let vite = null;
  let app = null;
  function cleanup() {
    try {
      app?.kill('SIGTERM');
    } catch {}
    try {
      vite?.kill('SIGTERM');
    } catch {}
    if (!options.keep) rmSync(scratch, { recursive: true, force: true });
  }
  onDie = cleanup;
  process.on('SIGINT', () => (cleanup(), process.exit(130)));

  // ─── QA Vite server ───
  if (await portOpen(port)) die(`port ${port} is in use; pass --port`);
  const viteLog = createWriteStream(join(outDir, 'vite.log'));
  const [viteCmd, viteArgs] = viteCommand(root);
  vite = spawn(viteCmd, [...viteArgs, '--host', '127.0.0.1', '--port', String(port), '--strictPort'], { cwd: root, env: { ...process.env, AMBA_QA: '1', AMBA_QA_VITE_CACHE: `node_modules/.vite-qa-${port}`, AMBA_QA_RUN: JSON.stringify(pageRun(options)), ...qa.viteEnv(options) }, stdio: ['ignore', 'pipe', 'pipe'] });
  vite.stdout.pipe(viteLog);
  vite.stderr.pipe(viteLog);
  for (let i = 0; i < 100 && !(await portOpen(port)); i++) await sleep(200);
  if (!(await portOpen(port))) die('the QA Vite server did not start (see vite.log)');

  // ─── The app ───
  console.log(`qa: running ${scenario}${steps.length ? `, only ${steps.join(', ')}` : ''} (at most ${timeoutSec} s, report: ${outDir})`);
  const env = { ...process.env };
  for (const k of Object.keys(env)) if (k.startsWith('TAURI_') || k.startsWith('AMBA_')) delete env[k];
  Object.assign(env, {
    HOME: home,
    AMBA_DEV_ISOLATED: '1',
    AMBA_QA: '1',
    AMBA_QA_DEV_URL: `http://127.0.0.1:${port}`,
    AMBA_QA_SCENARIO: scenario,
    AMBA_QA_OUT: outDir,
    AMBA_QA_WORK: work,
    RUST_LOG: process.env.RUST_LOG ?? qa.logFilter,
  });
  // Every incremental Word layout and layout update checked against a full layout (slower).
  if (options.verifyLayout) env.AMBA_LAYOUT_VERIFY = '1';
  for (const [k, v] of Object.entries(extraEnv)) {
    if (v === '') delete env[k];
    else env[k] = v;
  }
  const started = Date.now();
  let stopped = false;
  const launch = (phase) => {
    const appLog = createWriteStream(join(outDir, 'app.log'), { flags: phase === 1 ? 'w' : 'a' });
    app = spawn(bin, [], { cwd: scratch, env: phase === 1 ? env : { ...env, AMBA_QA_PHASE: String(phase) }, stdio: ['ignore', 'pipe', 'pipe'] });
    app.stdout.pipe(appLog);
    app.stderr.pipe(appLog);
    return new Promise((ok) => {
      const timer = setTimeout(() => {
        stopped = true;
        console.error(`qa: stopped after ${timeoutSec} s, the time limit`);
        app.kill('SIGTERM');
        ok(124);
      }, timeoutSec * 1000 - (Date.now() - started));
      app.once('exit', (code) => (clearTimeout(timer), ok(code ?? 1)));
    });
  };
  const guardPath = join(outDir, 'guard.json');
  const firstPath = join(outDir, 'report-1.json');
  let first = null;
  let exit = await launch(1);
  // A scenario ended the app on purpose (`qa_relaunch`): once more, in the same scratch folder.
  if (exit === RELAUNCH_EXIT && existsSync(firstPath) && !existsSync(guardPath)) {
    first = JSON.parse(readFileSync(firstPath, 'utf8'));
    console.log('qa: the app ended as the scenario asked; starting it again');
    exit = await launch(2);
  }
  app = null;
  vite.kill('SIGTERM');
  vite = null;

  // ─── Report ───
  const reportPath = join(outDir, 'report.json');
  let report;
  if (existsSync(reportPath)) report = JSON.parse(readFileSync(reportPath, 'utf8'));
  else report = { scenario, ref: '?', title: scenario, startedAt: new Date(started).toISOString(), finishedAt: new Date().toISOString(), steps: [], error: `the app exited (${exit}) without a report; see app.log` };
  if (first) report = mergePhases(first, report);
  if (stopped) Object.assign(report, { stoppedAfter: timeoutSec, error: `stopped after ${timeoutSec} s, the time limit; see app.log` });
  if (exit === RELAUNCH_EXIT) report.error ??= `the app exited (${exit}) ${first ? 'again after its relaunch' : 'without asking for a relaunch'}`;
  const git = (a) => spawnSync('git', a, { cwd: root, encoding: 'utf8' }).stdout?.trim() ?? '';
  report.commit = `${git(['rev-parse', '--short', 'HEAD'])}${git(['status', '--porcelain', '--untracked-files=no']) ? '+dirty' : ''}`;
  report.profile = profile;
  if (Object.keys(extraEnv).length) report.env = extraEnv;
  report.durationSec = Math.round((Date.now() - started) / 1000);

  if (existsSync(guardPath)) {
    report.guard = JSON.parse(readFileSync(guardPath, 'utf8'));
    report.error = `QA GUARD TRIPPED (${report.guard.why}); the app quit itself. Do not re-run before reviewing.`;
  }
  writeFileSync(reportPath, JSON.stringify(report, null, 2));
  // Perf scenarios: one line per run, so slow drift shows across runs.
  if (report.metrics) appendFileSync(join(qa.reportRoot, scenario, 'trend.jsonl'), `${JSON.stringify({ at: report.finishedAt, commit: report.commit, profile, ...(report.env ? { env: report.env } : {}), failed: report.steps.filter((s) => s.status === 'fail').map((s) => s.id), ...(report.filtered ? { filtered: report.filtered } : {}), metrics: report.metrics })}\n`);

  cleanup();
  if (options.keep) console.log(`qa: scratch folder kept at ${scratch}`);
  console.log(`\n${summarize(report)}\n\nqa: ${reportPath}`);
  const failed = report.error || report.steps.some((s) => s.status === 'fail');
  process.exit(failed ? 1 : 0);
}
