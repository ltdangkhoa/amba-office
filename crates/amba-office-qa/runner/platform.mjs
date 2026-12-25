/**
 * What the QA runner (run.mjs) does differently per OS. macOS keeps its exact behaviour;
 * Windows gets the `.exe` binary and starts Vite through node (the `.bin/vite` shim is a shell
 * script there, and killing a `.cmd` wrapper would leave Vite running).
 */
import { join } from 'node:path';

/** The app binary (`binary` without an extension) a build leaves in `<targetDir>/<profile>/`. */
export function appBinary(targetDir, profile, binary, platform = process.platform) {
  return join(targetDir, profile, platform === 'win32' ? `${binary}.exe` : binary);
}

/** How to start the QA Vite server: [command, leading args]; the caller appends Vite's own args. */
export function viteCommand(root, platform = process.platform, node = process.execPath) {
  if (platform === 'win32') return [node, [join(root, 'node_modules', 'vite', 'bin', 'vite.js')]];
  return [join(root, 'node_modules', '.bin', 'vite'), []];
}

/**
 * Why the runner must not launch the app on this OS, or null when it may.
 * Windows is allowed because an isolated debug/perf build takes its home folder from the
 * scratch HOME (`security::home_dir`), not from the Windows Profile folder.
 */
export function launchBlocker(platform = process.platform) {
  if (platform === 'darwin' || platform === 'win32') return null;
  return 'the QA harness runs on macOS and Windows, not Linux';
}
