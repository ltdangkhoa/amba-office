/**
 * One line per step of a QA report. Prints only; calls no service. An app's own script passes
 * its report folder and its arguments to `summaryCli`:
 *
 *   <script> <report root>/<scenario>/<stamp>/report.json
 *   <script> <report root>/<scenario>          (the latest run of a scenario)
 *   <script>                                   (the latest run of any scenario)
 *   --markdown   a Markdown list with the screenshot file names
 */
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';

const MARK = { pass: '✓', fail: '✗', skip: '–' };

/** Newest `report.json` under `dir` (a scenario folder or the report root). */
function latest(dir) {
  const found = [];
  (function walk(d, depth) {
    if (depth > 2 || !existsSync(d)) return;
    for (const name of readdirSync(d)) {
      const p = join(d, name);
      if (name === 'report.json') found.push(p);
      else if (statSync(p).isDirectory()) walk(p, depth + 1);
    }
  })(dir, 0);
  return found.sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs)[0];
}

/** The report `arg` names (a file, a scenario's folder), or the newest one under `reportRoot`. */
export function resolveReport(arg, reportRoot) {
  const p = resolve(arg ?? reportRoot);
  if (existsSync(p) && statSync(p).isFile()) return p;
  const r = existsSync(join(p, 'report.json')) ? join(p, 'report.json') : latest(p);
  if (!r) throw new Error(`no report.json under ${p}`);
  return r;
}

/** Why a run has no complete result: its time limit, or what went wrong. */
function ending(report) {
  if (report.stoppedAfter && !report.guard) return ` · stopped after ${report.stoppedAfter} s (time limit)`;
  return report.error ? ` · aborted: ${report.error}` : '';
}

/** The summary lines of a report object. */
export function summarize(report, { markdown = false } = {}) {
  const steps = report.steps ?? [];
  const n = (s) => steps.filter((x) => x.status === s).length;
  const head = `${report.ref} ${report.title ?? report.scenario} — ${n('pass')} pass · ${n('fail')} fail · ${n('skip')} skip` + (report.commit ? ` · ${report.commit}` : '') + ending(report) + (report.filtered?.length ? ` · ${report.filtered.length} filtered` : '');
  const lines = steps.map((s) => {
    const note = s.note ? ` — ${s.note}` : '';
    const shot = markdown && s.screenshot ? ` (${s.screenshots?.join(', ') || s.screenshot})` : '';
    return `${markdown ? '- ' : ''}${MARK[s.status] ?? '?'} ${s.id}. ${s.short}${note}${shot}`;
  });
  return [markdown ? `**${head}**` : head, ...lines].join('\n');
}

/** The command line: prints the summary of the report `argv` names. */
export function summaryCli(reportRoot, argv) {
  const markdown = argv.includes('--markdown');
  const path = resolveReport(argv.find((a) => !a.startsWith('--')), reportRoot);
  console.log(summarize(JSON.parse(readFileSync(path, 'utf8')), { markdown }));
  console.log(`\n(${path})`);
}
