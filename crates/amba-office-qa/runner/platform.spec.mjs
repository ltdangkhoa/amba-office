// @vitest-environment node
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { appBinary, launchBlocker, viteCommand } from './platform.mjs';

describe('qa platform', () => {
  it('names the binary per OS', () => {
    expect(appBinary('/t', 'perf', 'amba', 'darwin')).toBe(join('/t', 'perf', 'amba'));
    expect(appBinary('/t', 'debug', 'amba', 'win32')).toBe(join('/t', 'debug', 'amba.exe'));
  });

  it('keeps the .bin/vite shim on macOS and starts vite.js through node on Windows', () => {
    expect(viteCommand('/r', 'darwin', '/node')).toEqual([join('/r', 'node_modules', '.bin', 'vite'), []]);
    expect(viteCommand('/r', 'win32', 'C:/node.exe')).toEqual(['C:/node.exe', [join('/r', 'node_modules', 'vite', 'bin', 'vite.js')]]);
  });

  it('launches on macOS and Windows (scratch HOME on both), not Linux', () => {
    expect(launchBlocker('darwin')).toBeNull();
    expect(launchBlocker('win32')).toBeNull();
    expect(launchBlocker('linux')).toMatch(/not Linux/);
  });
});
