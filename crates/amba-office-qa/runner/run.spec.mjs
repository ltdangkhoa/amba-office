// @vitest-environment node
import { existsSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { buildArgs, mergePhases, pageRun, parseOptions, UsageError } from './run.mjs';
import { summarize } from './summary.mjs';

const APP = {
  name: 'Demo',
  root: '/demo',
  manifest: 'app/Cargo.toml',
  package: null,
  binary: 'demo',
  defaultScenario: 'first',
  forbiddenPorts: [1420, 1421],
  reportRoot: '/demo/report',
  scenarioEnv: { heavy: { Saver: '1' } },
  beforeBuild: () => null,
  beforeRun: () => null,
  viteEnv: () => ({}),
  logFilter: 'warn',
};
const parse = (args, over = {}, at = {}) => parseOptions({ ...APP, ...over }, args, { env: {}, platform: 'darwin', ...at });
const refusal = (args, over, at) => {
  try {
    parse(args, over, at);
  } catch (e) {
    expect(e).toBeInstanceOf(UsageError);
    return e.message;
  }
  return null;
};

describe('run options', () => {
  it('has the app and the defaults without arguments', () => {
    const target = resolve('/demo/app/target');
    expect(parse([])).toEqual({
      scenario: 'first', port: 1441, timeoutSec: 600, saveIdle: '', profile: 'debug', steps: [], extraEnv: {}, root: resolve('/demo'), manifest: 'app/Cargo.toml',
      targetDir: target, bin: join(target, 'debug', 'demo'), build: true, keep: false, verifyLayout: false,
    });
  });

  it('builds where the variable, then the app, says', () => {
    expect(parse([], { targetDir: '/cache' }).targetDir).toBe('/cache');
    expect(parse([], { targetDir: '/cache' }, { env: { CARGO_TARGET_DIR: '/t' } }).targetDir).toBe('/t');
  });

  it('reads the flags', () => {
    const o = parse(['--scenario', 'x-1', '--port', '1500', '--timeout', '9', '--save-idle', '250', '--profile', 'perf', '--no-build', '--keep', '--verify-layout'], {}, { env: { CARGO_TARGET_DIR: '/t' } });
    expect(o).toMatchObject({ scenario: 'x-1', port: 1500, timeoutSec: 9, saveIdle: '250', profile: 'perf', build: false, keep: true, verifyLayout: true, bin: join('/t', 'perf', 'demo') });
  });

  it('lets --bin, --app-root and --manifest win over the app', () => {
    expect(parse(['--bin', '/b/other', '--app-root', '/else', '--manifest', 'x/Cargo.toml'])).toMatchObject({ bin: '/b/other', root: resolve('/else'), manifest: 'x/Cargo.toml' });
    expect(parse([], {}, { env: { CARGO_TARGET_DIR: '/t' }, platform: 'win32' }).bin).toBe(join('/t', 'debug', 'demo.exe'));
  });

  it('adds the variables of the scenario, unless --env sets them', () => {
    expect(parse(['--scenario', 'heavy', '--env', 'A=b=c']).extraEnv).toEqual({ A: 'b=c', Saver: '1' });
    expect(parse(['--scenario', 'heavy', '--env', 'Saver=']).extraEnv).toEqual({ Saver: '' });
  });

  it('gives a long scenario its own time limit, unless --timeout is given', () => {
    expect(parse(['--scenario', 'w-hunt3-perf']).timeoutSec).toBe(1800);
    expect(parse(['--scenario', 'x-edit-sweep']).timeoutSec).toBe(9000);
    expect(parse(['--scenario', 'w-hunt3-perf', '--timeout', '60']).timeoutSec).toBe(60);
    const limits = JSON.parse(readFileSync(join(import.meta.dirname, 'limits.json'), 'utf8'));
    for (const [name, seconds] of Object.entries(limits)) {
      expect(existsSync(join(import.meta.dirname, '../web/scenarios', `${name}.ts`)), `the scenario ${name}`).toBe(true);
      expect(seconds).toBeGreaterThan(600);
    }
  });

  it('refuses what it cannot run', () => {
    expect(refusal(['--port', '1420'])).toBe("ports 1420/1421 belong to the user's tauri dev");
    expect(refusal(['--port', '1420'], { forbiddenPorts: [] })).toBeNull();
    expect(refusal(['--scenario', 'Bad Name'])).toBe('bad scenario name Bad Name');
    expect(refusal(['--profile', 'release'])).toBe('--profile is debug or perf, not release');
    expect(refusal(['--save-idle', 'soon'])).toBe('--save-idle takes a number of milliseconds');
    expect(refusal(['--env', 'AMBA_QA=0'])).toMatch(/^--env takes KEY=VALUE/);
    expect(refusal(['--env', 'AMBA_NO_MALLOC_REEXEC=1'])).toBeNull();
    expect(refusal([], {}, { platform: 'linux' })).toMatch(/not Linux/);
  });

  it('builds the manifest, and one package of it when the app names one', () => {
    expect(buildArgs(APP, parse([]))).toEqual(['build', '--manifest-path', 'app/Cargo.toml']);
    expect(buildArgs({ ...APP, package: 'demo-app' }, parse(['--profile', 'perf']))).toEqual(['build', '--profile', 'perf', '--manifest-path', 'app/Cargo.toml', '-p', 'demo-app']);
  });
});

describe('--steps', () => {
  it('reaches the page only when given', () => {
    expect(pageRun(parse([]), 'darwin')).toEqual({ profile: 'debug', env: {}, platform: 'darwin' });
    expect(pageRun(parse(['--steps', 'x-a-1,x-a-2']), 'darwin')).toEqual({ profile: 'debug', env: {}, platform: 'darwin', steps: ['x-a-1', 'x-a-2'] });
  });

  it('refuses a missing or bad list instead of running every step', () => {
    expect(refusal(['--steps'])).toMatch(/^--steps takes step ids/);
    expect(refusal(['--steps', '--no-build'])).toMatch(/not "--no-build"/);
    expect(refusal(['--steps', 'a,,b'])).toMatch(/not ""/);
    expect(refusal(['--steps', 'a, b'])).toMatch(/not " b"/);
  });
});

describe('a relaunched run', () => {
  const step = (id, status = 'pass') => ({ id, status });
  const first = { ref: 'R', title: 'T', startedAt: '1', finishedAt: '2', steps: [step('a-1')] };

  it('is one report with the steps of both phases', () => {
    const second = { ref: 'R', title: 'T', startedAt: '3', finishedAt: '4', steps: [step('a-2', 'fail')], guard: {} };
    expect(mergePhases(first, second)).toEqual({ ref: 'R', title: 'T', startedAt: '1', finishedAt: '4', steps: [step('a-1'), step('a-2', 'fail')], guard: {} });
  });

  it('keeps the first steps and the error when the second phase left no report', () => {
    const r = mergePhases(first, { ref: '?', title: 'x', startedAt: '3', finishedAt: '4', steps: [], error: 'the app exited (86) without a report' });
    expect(r).toMatchObject({ ref: 'R', title: 'T', steps: [step('a-1')], error: 'the app exited (86) without a report' });
  });

  it('knows a chosen step from either phase', () => {
    const one = { ...first, filtered: ['a-3'] };
    const two = (unseen) => ({ ...first, steps: [step('a-2')], filtered: ['a-3', 'a-4'], unseen });
    expect(mergePhases(one, two(['a-1']))).not.toHaveProperty('error');
    expect(mergePhases(one, two(['a-1']))).not.toHaveProperty('unseen');
    expect(mergePhases(one, two(['a-1']))).toMatchObject({ filtered: ['a-3', 'a-4'] });
    expect(mergePhases(one, two(['a-1', 'a-9'])).error).toBe('unknown step ids: a-9');
  });
});

describe('summary', () => {
  const report = { ref: 'R', title: 'T', commit: 'abc', steps: [{ id: 'a-1', short: 'Opens', status: 'pass', note: '' }] };

  it('says that a run was stopped by its time limit, not that it failed', () => {
    const cut = { ...report, stoppedAfter: 600, error: 'stopped after 600 s, the time limit; see app.log' };
    expect(summarize(cut).split('\n')[0]).toBe('R T — 1 pass · 0 fail · 0 skip · abc · stopped after 600 s (time limit)');
    expect(summarize({ ...cut, guard: {}, error: 'x' }).split('\n')[0]).toMatch(/aborted: x$/);
  });

  it('says how many steps were filtered, at the end of its first line', () => {
    expect(summarize(report)).toBe('R T — 1 pass · 0 fail · 0 skip · abc\n✓ a-1. Opens');
    expect(summarize({ ...report, filtered: [] })).toBe(summarize(report));
    expect(summarize({ ...report, error: 'x', filtered: ['a-2', 'a-3'] }).split('\n')[0]).toBe('R T — 1 pass · 0 fail · 0 skip · abc · aborted: x · 2 filtered');
  });
});
