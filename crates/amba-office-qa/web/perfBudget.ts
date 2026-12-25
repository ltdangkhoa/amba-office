/**
 * Which build a QA run measures, and the budgets that apply to it.
 *
 * `runner/run.mjs` passes the run's profile (`debug` or `perf`), the extra app variables
 * (`--env`, plus a scenario's defaults such as office-mem's `MallocSpaceEfficient=1`) and its OS
 * to the QA Vite server, which defines them as `__QA_RUN__` (vite.config.ts). Perf scenarios keep
 * their debug budgets and override some of them on the perf profile, where the numbers are lower
 * and steadier (perf medians + 25 %, see each scenario's table).
 *
 * The budgets were measured on macOS. On any other OS (Windows) every budget is a
 * "report only" note until that OS has its own baselines; functional checks still fail the run.
 */
import type { StepContext } from "./harness";

/** Defined by the app's QA Vite server from `AMBA_QA_RUN`; null or absent outside a run. */
declare const __QA_RUN__: { profile: string; env: Record<string, string>; platform?: string; steps?: string[] } | null | undefined;

export interface QaRun {
  profile: "debug" | "perf";
  /** Extra variables set on the app process; an empty value means the variable was removed. */
  env: Record<string, string>;
  /** The runner's `process.platform` (`darwin` when the runner did not say: it ran on macOS only). */
  platform: string;
  /** The step ids chosen with `--steps`; absent when the whole scenario runs. */
  steps?: string[];
}

/** The run's profile, extra variables and OS (debug, none and macOS when the runner did not say). */
export function qaRun(): QaRun {
  const r = typeof __QA_RUN__ === "undefined" ? null : __QA_RUN__;
  return { profile: r?.profile === "perf" ? "perf" : "debug", env: r?.env ?? {}, platform: r?.platform ?? "darwin", ...(r?.steps?.length ? { steps: r.steps } : {}) };
}

export const isPerf = () => qaRun().profile === "perf";

/**
 * Budgets fail a step only where they were measured: macOS. A run with `--env QA_BUDGETS=report`
 * only notes them, for a window size or a machine they were not made for.
 */
export const budgetsApply = () => qaRun().platform === "darwin" && qaRun().env.QA_BUDGETS !== "report";

/** The debug budgets, with the perf overrides applied on a perf run. */
export function budgetFor<T extends object>(debug: T, perf: Partial<T>): T {
  return isPerf() ? { ...debug, ...perf } : debug;
}

/**
 * A budget check that fails the step when `enforce` is set (and the OS is macOS) and only notes
 * the result otherwise (a debug run of a perf-only budget, an A/B run without the shipped
 * setting, or a run on Windows).
 */
export function budgetCheck(s: StepContext, enforce: boolean, ok: boolean, label: string): boolean {
  if (enforce && budgetsApply()) return s.check(ok, label);
  s.note(`report only (${ok ? "within" : "over"}): ${label}`);
  return ok;
}

/** A budget that always applies on macOS (`budgetCheck` with `enforce` set). */
export const budgetOk = (s: StepContext, ok: boolean, label: string) => budgetCheck(s, true, ok, label);
