/**
 * The QA runner's step recorder: each step mirrors one line of a test
 * checklist (`id`, `short`, `text`), runs its checks, takes a screenshot of the real webview
 * (`qa_snapshot`) and ends pass, fail or skip with a note. `finish` hands the report to Rust,
 * which writes `report.json` next to the PNGs and quits the app.
 */
import { invoke } from "@tauri-apps/api/core";
import { frames, sleep } from "./dom";
import { qaRun } from "./perfBudget";

export type StepStatus = "pass" | "fail" | "skip";

export interface StepResult {
  id: string;
  short: string;
  text: string;
  status: StepStatus;
  note: string;
  /** PNG file names in the report folder, in order. */
  screenshot: string | null;
  screenshots: string[];
  checks: Array<{ ok: boolean; label: string }>;
  ms: number;
}

export interface QaConfig {
  scenario: string;
  outDir: string;
  workDir: string;
  /** 2 after the relaunch that `allowRelaunch` asked for; 1, or absent, before. */
  phase?: number;
}

export interface Report {
  scenario: string;
  ref: string;
  title: string;
  startedAt: string;
  finishedAt: string;
  /** Filled in by runner/run.mjs (the app does not know its checkout). */
  commit: string | null;
  steps: StepResult[];
  /** With `--steps`: the ids that were not chosen, so did not run. Never counted as passed. */
  filtered?: string[];
  /** Phase 2 only: chosen ids that did not come up in it. The runner knows those of phase 1. */
  unseen?: string[];
  error?: string;
  /** The invisibility guard's state at the end of the run (`qa_guard`). */
  guard?: unknown;
  /** Numbers a perf scenario measured; run.mjs appends them to the trend file. */
  metrics?: unknown;
}

/** Logs to the console and to the run's app.log (`qa_log`). */
export function qaLog(level: "info" | "warn" | "error", ...parts: unknown[]) {
  const line = parts.map((p) => (p instanceof Error ? `${p.message}\n${p.stack ?? ""}` : typeof p === "string" ? p : JSON.stringify(p))).join(" ");
  (level === "error" ? console.error : level === "warn" ? console.warn : console.info)(`[qa] ${line}`);
  void invoke("qa_log", { level, line }).catch(() => {});
}

/** A failed check that ends the step at once. */
export class StepAbort extends Error {}

/** A step ran past `Harness.stepDeadlineMs`: it fails and the scenario stops. */
export class StepDeadline extends Error {}

export class StepContext {
  readonly checks: StepResult["checks"] = [];
  readonly shots: string[] = [];
  readonly notes: string[] = [];
  constructor(
    private readonly prefix: string,
    private readonly snap: (name: string) => Promise<string | null>,
  ) {}

  /** Records a check; the step fails if any check failed. */
  check(ok: boolean, label: string): boolean {
    this.checks.push({ ok, label });
    return ok;
  }

  /** A check the rest of the step depends on. */
  must(ok: boolean, label: string): void {
    if (!this.check(ok, label)) throw new StepAbort(label);
  }

  note(text: string) {
    this.notes.push(text);
  }

  /** Screenshot now, named after the step (`03-b` …). */
  async shot(label = ""): Promise<void> {
    await frames(2);
    await sleep(120);
    const name = `${this.prefix}${label ? `-${label}` : ""}`;
    const file = await this.snap(name);
    if (file) this.shots.push(file);
  }
}

export class Harness {
  readonly steps: StepResult[] = [];
  /** Set by perf scenarios: kept in the report and in `qa-report/<scenario>/trend.jsonl`. */
  metrics: unknown = undefined;
  /**
   * Hard limit per step (0 = none). A step past it fails with a screenshot and ends the run
   * with a report, so a stalled app is a failed step rather than a run killed by its timeout.
   */
  stepDeadlineMs = 0;
  /** Steps this app cannot do, with the reason (`QaHost.differences`): each is skipped with it. */
  differences: Readonly<Record<string, string>> = {};
  /** Steps passed over by the step filter. */
  readonly filtered: string[] = [];
  private readonly seen = new Set<string>();
  private index = 0;

  constructor(
    readonly config: QaConfig,
    readonly ref: string,
    readonly title: string,
    readonly startedAt = new Date().toISOString(),
    /** The step ids to run (`--steps`); undefined runs them all. */
    private readonly only: readonly string[] | undefined = qaRun().steps,
  ) {}

  /** False, and the id noted, when the filter leaves the step out. */
  private chosen(id: string): boolean {
    this.seen.add(id);
    if (!this.only || this.only.includes(id)) return true;
    this.filtered.push(id);
    return false;
  }

  /**
   * Whether something only `steps` need has to be made; without a list it always has. Not when
   * the app can do none of them.
   */
  wants(steps?: readonly string[]): boolean {
    if (steps?.length && steps.every((id) => this.differences[id])) return false;
    return !steps || !this.only || steps.some((id) => this.only!.includes(id) && !this.differences[id]);
  }

  /** Chosen ids that never came up: a typo, or a step the scenario did not reach. */
  unknownSteps(): string[] {
    return (this.only ?? []).filter((id) => !this.seen.has(id));
  }

  private async snap(name: string): Promise<string | null> {
    try {
      return await invoke<string>("qa_snapshot", { name });
    } catch (e) {
      qaLog("warn", "snapshot failed", String(e));
      return null;
    }
  }

  /**
   * Runs one checklist step: a thrown error or a failed check fails it; a screenshot ends it.
   * A step the filter leaves out does nothing and answers true, so the steps after it go on; it
   * still counts for the screenshot names. So does a step this app cannot do, which is reported
   * as skipped, with the reason.
   */
  async step(id: string, short: string, text: string, body: (s: StepContext) => Promise<void>): Promise<boolean> {
    this.index += 1;
    const difference = this.differences[id];
    if (difference) {
      this.skip(id, short, text, `not in this app: ${difference}`);
      return true;
    }
    if (!this.chosen(id)) return true;
    const prefix = `${String(this.index).padStart(2, "0")}-step${id.replace(/[^0-9a-z]/gi, "")}`;
    const ctx = new StepContext(prefix, (n) => this.snap(n));
    const t0 = performance.now();
    let error: string | null = null;
    let overdue = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      const limit = this.stepDeadlineMs;
      if (limit > 0) {
        const deadline = new Promise<never>((_, reject) => {
          timer = setTimeout(() => {
            overdue = true;
            reject(new StepDeadline(`step ${id} still running after its ${Math.round(limit / 1000)} s deadline`));
          }, limit);
        });
        await Promise.race([body(ctx), deadline]);
      } else await body(ctx);
    } catch (e) {
      error = e instanceof StepAbort ? null : e instanceof Error ? e.message : String(e);
      if (error) qaLog("error", `step ${id}`, e);
    } finally {
      clearTimeout(timer);
    }
    if (!ctx.shots.length || error) await ctx.shot(error ? "error" : "");
    const failed = ctx.checks.filter((c) => !c.ok).map((c) => c.label);
    const status: StepStatus = error || failed.length ? "fail" : "pass";
    const note = [error ? `error: ${error}` : "", failed.length ? `failed: ${failed.join("; ")}` : "", ...ctx.notes].filter(Boolean).join(" · ");
    this.steps.push({ id, short, text, status, note, screenshot: ctx.shots[0] ?? null, screenshots: ctx.shots, checks: ctx.checks, ms: Math.round(performance.now() - t0) });
    qaLog(status === "fail" ? "warn" : "info", `${status.toUpperCase()} ${id} ${short}${note ? ` — ${note}` : ""}`);
    // The overdue body may still be driving the app: the run ends here, with this report.
    if (overdue) throw new StepDeadline(error ?? `step ${id} missed its deadline`);
    return status === "pass";
  }

  /** A checklist step that cannot be automated (here, or after an earlier failure). */
  skip(id: string, short: string, text: string, note: string) {
    if (!this.chosen(id)) return;
    this.steps.push({ id, short, text, status: "skip", note, screenshot: null, screenshots: [], checks: [], ms: 0 });
  }

  report(error?: string): Report {
    return { scenario: this.config.scenario, ref: this.ref, title: this.title, startedAt: this.startedAt, finishedAt: new Date().toISOString(), commit: null, steps: this.steps, ...(this.only ? { filtered: this.filtered } : {}), ...(this.metrics === undefined ? {} : { metrics: this.metrics }), ...(error ? { error } : {}) };
  }
}

/** Writes the report and quits the app (exit 0 when no step failed). */
export async function finish(report: Report): Promise<void> {
  const code = report.error || report.steps.some((s) => s.status === "fail") ? 1 : 0;
  await invoke("qa_finish", { report, code });
}

/**
 * For a scenario that ends the app on purpose, called right before: keeps the steps so far. When
 * the app then exits with code 86, the runner starts it once more in the same folders, and the
 * scenario runs again with `h.config.phase === 2`. Refused in phase 2.
 */
export async function allowRelaunch(h: Harness): Promise<void> {
  await invoke("qa_relaunch", { report: h.report() });
}
