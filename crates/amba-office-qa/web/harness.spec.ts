// The step filter (`--steps`): which steps run, what the report says about the others, and which
// fixtures are made.
import { beforeEach, describe, expect, it, vi } from "vitest";

const { calls } = vi.hoisted(() => ({ calls: [] as Array<[string, Record<string, unknown> | undefined]> }));
let scenario = "demo";
let phase = 1;
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args?: Record<string, unknown>) => {
    calls.push([cmd, args]);
    if (cmd === "qa_config") return { scenario, outDir: "/o", workDir: "/w", phase };
    return cmd === "qa_snapshot" ? `${String(args?.name)}.png` : null;
  },
}));

import { startQa } from "./boot";
import { projectWith } from "./files";
import { allowRelaunch, Harness, type Report } from "./harness";
import { host, setHost, type QaFixture, type QaHost } from "./host";
import { qaRun } from "./perfBudget";
import type { Scenario } from "./scenario";

const CONFIG = { scenario: "demo", outDir: "/o", workDir: "/w" };
const harness = (only?: string[]) => new Harness(CONFIG, "R", "T", "2026-01-01T00:00:00.000Z", only);

async function three(h: Harness) {
  const ran: string[] = [];
  const answers: boolean[] = [];
  for (const id of ["s-1", "s-2", "s-3"]) {
    answers.push(
      await h.step(id, id, "", async (s) => {
        ran.push(id);
        s.check(id !== "s-3", "is not the third");
      }),
    );
  }
  h.skip("s-4", "", "", "cannot run here");
  return { ran, answers };
}

beforeEach(() => {
  calls.length = 0;
  scenario = "demo";
  phase = 1;
});

describe("step filter", () => {
  it("without one, runs every step and reports nothing new", async () => {
    const h = harness();
    expect((await three(h)).ran).toEqual(["s-1", "s-2", "s-3"]);
    const r = h.report();
    expect(r.steps.map((s) => s.status)).toEqual(["pass", "pass", "fail", "skip"]);
    expect(Object.keys(r)).toEqual(["scenario", "ref", "title", "startedAt", "finishedAt", "commit", "steps"]);
    expect(h.unknownSteps()).toEqual([]);
    expect("steps" in qaRun()).toBe(false);
  });

  it("runs the chosen steps only; the others answer true and are listed, not passed", async () => {
    const h = harness(["s-2"]);
    expect(await three(h)).toEqual({ ran: ["s-2"], answers: [true, true, true] });
    const r = h.report();
    expect(r.steps.map((s) => [s.id, s.status])).toEqual([["s-2", "pass"]]);
    expect(r.filtered).toEqual(["s-1", "s-3", "s-4"]);
  });

  it("keeps the screenshot names of a full run", async () => {
    const h = harness(["s-3"]);
    await three(h);
    expect(h.steps[0].screenshot).toBe("03-steps3.png");
    expect(calls.filter(([c]) => c === "qa_snapshot")).toHaveLength(1);
  });

  it("keeps a chosen step that the scenario skips", async () => {
    const h = harness(["s-4"]);
    await three(h);
    expect(h.report().steps.map((s) => [s.id, s.status])).toEqual([["s-4", "skip"]]);
    expect(h.unknownSteps()).toEqual([]);
  });

  it("names the chosen ids that never came up", async () => {
    const h = harness(["s-1", "s-9", "nope"]);
    await three(h);
    expect(h.unknownSteps()).toEqual(["s-9", "nope"]);
  });
});

describe("fixture filter", () => {
  const FIXTURES: QaFixture[] = [
    ["a", "a.xls"],
    ["b", "b.xls", ["s-2"]],
    ["c", "c.xls", ["s-2", "s-3"]],
  ];
  const made = async (only?: string[]) => {
    const got: string[] = [];
    setHost({ projectWith: async (_h: Harness, _n: string, fs: QaFixture[]) => (got.push(...fs.map((f) => f[0])), { project: { id: "" }, dir: "", abs: (r: string) => r }) } as unknown as QaHost);
    await projectWith(harness(only), "Demo", FIXTURES);
    return got;
  };

  it("makes a fixture with a step list only for its steps, and one without a list always", async () => {
    expect(await made()).toEqual(["a", "b", "c"]);
    expect(await made(["s-1"])).toEqual(["a"]);
    expect(await made(["s-3"])).toEqual(["a", "c"]);
  });
});

describe("steps the app cannot do", () => {
  const without = (differences: Record<string, string>, only?: string[]) => Object.assign(harness(only), { differences });

  it("are skipped with the reason, and the steps after them run", async () => {
    const h = without({ "s-2": "no such tool" });
    expect(await three(h)).toEqual({ ran: ["s-1", "s-3"], answers: [true, true, false] });
    expect(h.report().steps.map((s) => [s.id, s.status, s.note])).toEqual([
      ["s-1", "pass", ""],
      ["s-2", "skip", "not in this app: no such tool"],
      ["s-3", "fail", "failed: is not the third"],
      ["s-4", "skip", "cannot run here"],
    ]);
    expect(h.steps[2].screenshot).toBe("03-steps3.png");
  });

  it("are skipped when chosen, and filtered when not", async () => {
    const chosen = without({ "s-2": "no such tool" }, ["s-2"]);
    await three(chosen);
    expect(chosen.report().steps.map((s) => [s.id, s.status])).toEqual([["s-2", "skip"]]);
    expect(chosen.unknownSteps()).toEqual([]);
    const other = without({ "s-2": "no such tool" }, ["s-1"]);
    await three(other);
    expect(other.report().filtered).toEqual(["s-2", "s-3", "s-4"]);
  });

  it("need no fixture of their own", () => {
    const h = without({ "s-2": "no such tool" });
    expect([h.wants(), h.wants(["s-2"]), h.wants(["s-2", "s-3"])]).toEqual([true, false, true]);
    const chosen = without({ "s-2": "no such tool" }, ["s-2"]);
    expect([chosen.wants(), chosen.wants(["s-2"]), chosen.wants(["s-2", "s-3"])]).toEqual([true, false, false]);
  });
});

describe("a run", () => {
  const appHost = { appReady: async () => null } as unknown as QaHost;
  const start = async (run: Scenario["run"], steps?: string[]): Promise<{ report: Report; code: number }> => {
    const w = window as unknown as Record<string, unknown>;
    w.__TAURI_INTERNALS__ = {};
    delete w.__AMBA_QA__;
    // The Vite define is null in specs, so the run's filter is put on the harness itself.
    await startQa(appHost, { demo: async () => ({ default: { ref: "R", title: "T", run: (h) => run(steps ? Object.assign(h, { only: steps }) : h) } }) });
    return calls.find(([c]) => c === "qa_finish")![1] as unknown as { report: Report; code: number };
  };

  it("sets the host and finishes with the report", async () => {
    const { report, code } = await start(async (h) => void (await h.step("s-1", "", "", async () => {})));
    expect(host()).toBe(appHost);
    expect([code, report.error, report.steps.length]).toEqual([0, undefined, 1]);
  });

  it("skips what the host names as a difference", async () => {
    Object.assign(appHost, { differences: { "s-1": "no such tool" } });
    const { report, code } = await start(async (h) => void (await h.step("s-1", "", "", async () => {})));
    delete appHost.differences;
    expect([code, report.steps.map((s) => s.status)]).toEqual([0, ["skip"]]);
  });

  it("fails when a chosen id never came up", async () => {
    const { report, code } = await start(async (h) => void (await h.step("s-1", "", "", async () => {})), ["s-1", "s-7"]);
    expect([code, report.error]).toEqual([1, "unknown step ids: s-7"]);
    expect(report.steps.map((s) => s.status)).toEqual(["pass"]);
  });

  it("keeps the first error of an aborted run", async () => {
    const { report } = await start(() => Promise.reject(new Error("boom")), ["s-7"]);
    expect(report.error).toBe("boom");
  });

  it("in phase 2 leaves the ids that did not come up to the runner", async () => {
    phase = 2;
    const { report, code } = await start(async (h) => void (await h.step("s-2", "", "", async () => {})), ["s-1", "s-2"]);
    expect([code, report.error, report.unseen]).toEqual([0, undefined, ["s-1"]]);
  });

  it("hands over the steps so far before a relaunch", async () => {
    const h = harness();
    await h.step("s-1", "", "", async () => {});
    await allowRelaunch(h);
    const [, args] = calls.find(([c]) => c === "qa_relaunch")!;
    expect((args as unknown as { report: Report }).report.steps.map((s) => s.id)).toEqual(["s-1"]);
  });

  it("names the known scenarios when asked for another", async () => {
    scenario = "other";
    const { report, code } = await start(async () => {});
    expect([code, report.error]).toEqual([1, "unknown scenario other; known: demo"]);
  });
});
