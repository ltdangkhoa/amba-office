import { describe, expect, it } from "vitest";
import { BudgetLru } from "./budgetLru.js";

describe("BudgetLru", () => {
  it("evicts the least recently used entries once the bytes pass the budget", () => {
    const c = new BudgetLru<string, number>(100);
    c.set("a", 1, 40);
    c.set("b", 2, 40);
    expect(c.get("a")).toBe(1); // a is now the most recent
    c.set("c", 3, 40);
    expect(c.has("b")).toBe(false);
    expect([c.has("a"), c.has("c")]).toEqual([true, true]);
    expect(c.bytes).toBe(80);
  });

  it("keeps the entries `keep` protects and the newest one even when oversized", () => {
    const c = new BudgetLru<string, number>(100);
    c.set("a", 1, 60);
    c.set("b", 2, 30);
    c.set("big", 3, 90, (k) => k === "a");
    expect(c.has("a")).toBe(true);
    expect(c.has("b")).toBe(false);
    expect(c.has("big")).toBe(true);
    expect(c.bytes).toBe(150);
  });

  it("peeks without touching, replaces in place, and tells what fits", () => {
    const c = new BudgetLru<string, number>(100);
    c.set("a", 1, 50);
    c.set("b", 2, 30);
    expect(c.peek("a")).toBe(1);
    c.set("b", 5, 10);
    expect(c.bytes).toBe(60);
    expect(c.fits(40)).toBe(true);
    expect(c.fits(41)).toBe(false);
    c.set("c", 3, 45);
    expect(c.has("a")).toBe(false); // peek did not refresh it
    expect(c.delete("b")).toBe(true);
    c.clear();
    expect([c.size, c.bytes]).toEqual([0, 0]);
  });
});
