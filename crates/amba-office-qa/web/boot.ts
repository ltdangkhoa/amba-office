/**
 * Entry of the in-app QA runner. Injected by the Vite dev server only when it runs
 * with AMBA_QA=1 (vite.config.ts `qaRunner`), never part of a build. It asks the host for the
 * run (`qa_config`, refused unless the app is a debug build in isolated QA mode), runs the
 * scenario against the real app and hands the report to `qa_finish`.
 */
import { invoke } from "@tauri-apps/api/core";
import { finish, Harness, qaLog, type QaConfig } from "./harness";
import { setHost, type QaHost } from "./host";
import type { ScenarioTable } from "./scenario";

const w = window as unknown as { __AMBA_QA__?: { harness?: Harness }; __TAURI_INTERNALS__?: unknown };

/** Runs the scenario this app was started for, if it is in QA mode. */
export async function startQa(host: QaHost, scenarios: ScenarioTable): Promise<void> {
  setHost(host);
  if (!w.__TAURI_INTERNALS__ || w.__AMBA_QA__) return;
  // A project window loads the same page: the scenario runs in the main window only.
  const label = (w.__TAURI_INTERNALS__ as { metadata?: { currentWindow?: { label?: string } } }).metadata?.currentWindow?.label;
  if (label && label !== "main") return;
  let config: QaConfig;
  try {
    config = await invoke<QaConfig>("qa_config");
  } catch (e) {
    console.warn("[qa] runner idle: the app is not in QA mode", e);
    return;
  }
  w.__AMBA_QA__ = {};
  qaLog("info", `runner started: ${config.scenario} (${location.href}, hidden=${document.hidden}, visibility=${document.visibilityState})`);
  const load = scenarios[config.scenario];
  if (!load) {
    const h = new Harness(config, "?", config.scenario);
    await finish(h.report(`unknown scenario ${config.scenario}; known: ${Object.keys(scenarios).join(", ")}`));
    return;
  }
  const scenario = (await load()).default;
  const h = new Harness(config, scenario.ref, scenario.title);
  h.differences = host.differences ?? {};
  w.__AMBA_QA__.harness = h;
  let error: string | undefined;
  let unseen: string[] = [];
  try {
    await host.appReady();
    qaLog("info", "app shell ready");
    await scenario.run(h);
    const unknown = h.unknownSteps();
    if (config.phase === 2) unseen = unknown;
    else if (unknown.length) error = `unknown step ids: ${unknown.join(", ")}`;
  } catch (e) {
    error = e instanceof Error ? e.message : String(e);
    const links = Array.from(document.querySelectorAll("a[href]")).map((a) => a.getAttribute("href")).slice(0, 20);
    qaLog("error", `aborted at ${location.pathname}: ${error}; links ${JSON.stringify(links)}; page: ${(document.body.innerText ?? "").slice(0, 600)}`);
    await invoke("qa_snapshot", { name: "abort" }).catch(() => {});
    console.error("[qa] scenario aborted", e);
  }
  const report = h.report(error);
  if (unseen.length) report.unseen = unseen;
  try {
    report.guard = await invoke("qa_guard");
  } catch (e) {
    report.guard = { error: String(e) };
  }
  await finish(report);
}
