// What the sampling of drawn text says when there was nothing to judge, and of the line the layout answered.
import { afterAll, beforeEach, expect, it, vi } from "vitest";

const at = vi.hoisted(() => ({ el: null as unknown as HTMLElement, key: (_: string) => {} }));
vi.mock("../word", async (real) => ({ ...(await real<object>()), wordView: () => ({ el: at.el }), typeText: async (t: string) => at.key(t) }));
import { typeSampled } from "./w-format-select";
import { traceIpc } from "../wordFeel";

const real = window.fetch;
let answer: "ok" | "error" = "ok";
window.fetch = (async () => new Response("[]", { headers: { "Tauri-Response": answer } })) as typeof fetch;
traceIpc();
afterAll(() => void (window.fetch = real));

type Piece = [text: string, bold: boolean];
const draw = (pieces: Piece[]) => {
  at.el.innerHTML = `<svg data-patch="true"><text>${pieces.map(([t, b]) => `<tspan style="font-weight: ${b ? 700 : 400}">${t}</tspan>`).join("")}</text></svg>`;
};
/** Each key is drawn at once; the layout's answer to the last one is drawn as `answered`. */
function page(answered: Piece[], asks = true) {
  let typed = "";
  at.key = (ch) => {
    typed += ch;
    draw([["Chữ ", false], [`đậm${typed}`, true]]);
    if (typed !== " và") return;
    void window.fetch("ipc://localhost/docx_page_layout_update");
    if (asks) void window.fetch("ipc://localhost/docx_typed_lines").then(() => answer === "ok" && draw(answered));
  };
}
const bold = (l: { bold: boolean }) => l.bold;
beforeEach(() => {
  at.el = document.body.appendChild(document.createElement("div"));
  answer = "ok";
});

it("judges the line the layout answered, whose runs have no blanks between them", async () => {
  page([["Chữ", false], ["đậm", true], ["và", true]]);
  const r = await typeSampled("Chữ ", "đậm", " và", bold);
  expect(r).toMatchObject({ wordBad: 0, typedBad: 0, unread: null });
  expect(r.before).toBeGreaterThan(0);
  expect(r.answered).toBe(3);
});

it("sees a format that only the answered line has wrong", async () => {
  page([["Chữ", false], ["đậm", true], ["và", false]]);
  const r = await typeSampled("Chữ ", "đậm", " và", bold);
  expect(r.wordBad).toBe(0);
  expect(r.typedBad).toBeGreaterThanOrEqual(3);
});

it("names a line that does not have the text", async () => {
  page([["Chữ", false], ["đậm", true]]);
  const r = await typeSampled("Chữ ", "đậm", " và", bold);
  expect(r.answered).toBe(0);
  expect(r.unread).toBe("Chữđậm");
});

it("has judged no answered line when the layout refused the question or was not asked", { timeout: 30_000 }, async () => {
  answer = "error";
  page([]);
  expect((await typeSampled("Chữ ", "đậm", " và", bold)).answered).toBe(0);
  answer = "ok";
  page([], false);
  expect((await typeSampled("Chữ ", "đậm", " và", bold)).answered).toBe(0);
});
