// The prompt of a protected file: a wrong password says so and lets the person try again, Cancel leaves
// a short note, and the password goes to the host's `unlock` and nowhere else, however the prompt ends.
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h, ref } from "vue";
import { PasswordPrompt, provideOfficeI18n } from "..";
import source from "./PasswordPrompt.vue?raw";

const SECRET = "s3cret-Ünique";
const unlock = vi.fn<(password: string, signal: AbortSignal) => Promise<unknown>>();
let w: VueWrapper;
const mountPrompt = (props: object = {}) => (w = mount(PasswordPrompt, { props: { unlock, ...props }, attachTo: document.body }));
const $ = (id: string) => w.find(`[data-testid='office-password-${id}']`);
const input = () => $("input").element as HTMLInputElement;
async function submit(password = SECRET) {
  await $("input").setValue(password);
  await $("prompt").trigger("submit");
  await flushPromises();
}

beforeEach(() => void unlock.mockReset().mockResolvedValue(undefined));
afterEach(() => {
  w.unmount();
  vi.restoreAllMocks();
  document.body.innerHTML = "";
});

describe("the password prompt", () => {
  it("opens the file with what was typed, once", async () => {
    let done!: () => void;
    unlock.mockReturnValue(new Promise<void>((r) => (done = r)));
    mountPrompt();
    expect(input().type).toBe("password");
    expect(input().autocomplete).toBe("off");
    await $("prompt").trigger("submit");
    expect(unlock).not.toHaveBeenCalled();
    await submit();
    await $("prompt").trigger("submit");
    expect(unlock.mock.calls.map((c) => c[0])).toEqual([SECRET]);
    expect([input().value, input().readOnly, w.emitted("unlocked")]).toEqual(["", true, undefined]);
    done();
    await flushPromises();
    expect(w.emitted("unlocked")).toEqual([[]]);
    // A try that has its answer is not cancelled any more.
    w.unmount();
    expect(unlock.mock.calls[0][1].aborted).toBe(false);
  });

  it("turns its loading icon while the file is being opened", async () => {
    unlock.mockReturnValue(new Promise(() => {}));
    mountPrompt();
    await submit();
    expect(w.find(".office-password-busy").exists()).toBe(true);
    const turning = /\.office-password-busy \{[^}]*animation: ([\w-]+) [^}]*infinite;/.exec(source)?.[1];
    expect(source).toContain(`@keyframes ${turning} {`);
  });

  it.each([
    [new Error("crypto_wrong_password: no"), "Wrong password. Try again."],
    [{ any: "thing" }, "This file could not be opened."],
  ])("says why the file stays closed, in its own words", async (refusal, said) => {
    mountPrompt();
    unlock.mockRejectedValueOnce(refusal);
    await submit();
    expect($("error").text()).toBe(said);
    expect(w.emitted("unlocked")).toBeUndefined();
    await submit();
    expect($("error").exists()).toBe(false);
    expect(w.emitted("unlocked")).toHaveLength(1);
  });

  it.each([
    ["crypto_unsupported: agile", "This file's kind of password protection is not supported yet."],
    ["crypto_limit: rounds", "This file's kind of password protection is not supported yet."],
    [new Error("crypto_corrupt: hmac"), "This file is damaged and cannot be opened."],
  ])("a file that no password opens has no field", async (refusal, said) => {
    mountPrompt({ name: "Lương.xlsx" });
    unlock.mockRejectedValueOnce(refusal);
    await submit();
    expect($("prompt").exists() || $("input").exists()).toBe(false);
    expect($("closed").attributes("role")).toBe("alert");
    expect($("closed").text()).toContain("Lương.xlsx");
    expect($("error").text()).toBe(said);
  });

  it("after a wrong password the empty field has the focus and is told as wrong", async () => {
    mountPrompt({ autofocus: true });
    expect(document.activeElement).toBe(input());
    unlock.mockRejectedValueOnce("crypto_wrong_password");
    ($("submit").element as HTMLElement).focus();
    await submit();
    expect(document.activeElement).toBe(input());
    expect([input().value, input().readOnly, input().getAttribute("aria-invalid")]).toEqual(["", false, "true"]);
    expect(document.getElementById(input().getAttribute("aria-describedby")!)!.textContent).toContain("Wrong password");
  });

  it("names the file to everybody", () => {
    mountPrompt({ name: "Lương.xlsx" });
    const ids = $("prompt").attributes("aria-labelledby")!.split(" ");
    expect(ids.map((i) => document.getElementById(i)!.textContent)).toEqual(["Password-protected file", "Lương.xlsx"]);
  });

  it("says that it works when that takes long; Cancel and Esc stop it and no late answer counts", async () => {
    vi.useFakeTimers();
    try {
      for (const end of [() => $("cancel").trigger("click"), () => $("input").trigger("keydown", { key: "Escape" })]) {
        let done!: () => void;
        unlock.mockReturnValueOnce(new Promise<void>((r) => (done = r)));
        mountPrompt();
        await submit();
        const signal = unlock.mock.lastCall![1];
        expect($("status").text()).toBe("");
        await vi.advanceTimersByTimeAsync(500);
        expect($("status").text()).toBe("Checking the password…");
        expect($("prompt").attributes("aria-busy")).toBe("true");
        expect(signal.aborted).toBe(false);
        await end();
        await flushPromises();
        expect(signal.aborted).toBe(true);
        expect(document.activeElement).toBe($("retry").element);
        done();
        await flushPromises();
        expect([w.emitted("cancelled"), w.emitted("unlocked")]).toEqual([[[]], undefined]);
        await $("retry").trigger("click");
        await flushPromises();
        expect(document.activeElement).toBe(input());
        expect(input().readOnly).toBe(false);
        w.unmount();
      }
    } finally {
      vi.useRealTimers();
    }
  });

  it("stops the try when it goes", async () => {
    unlock.mockReturnValue(new Promise(() => {}));
    mountPrompt();
    await submit();
    w.unmount();
    expect(unlock.mock.lastCall![1].aborted).toBe(true);
  });

  it("Cancel leaves a note that asks again, with an empty field", async () => {
    mountPrompt();
    await $("input").setValue(SECRET);
    await $("cancel").trigger("click");
    expect($("prompt").exists()).toBe(false);
    expect($("locked").text()).toContain("not opened");
    await $("retry").trigger("click");
    expect(input().value).toBe("");
    expect(unlock).not.toHaveBeenCalled();
  });

  it("the password is in no event, log, text, attribute or storage, and the field is empty after every end", async () => {
    const logs = (["log", "info", "warn", "error", "debug"] as const).map((k) => vi.spyOn(console, k).mockImplementation(() => {}));
    const stored = vi.spyOn(Storage.prototype, "setItem");
    const events: unknown[] = [];
    const warned: unknown[] = [];
    const config = { errorHandler: (e: unknown) => void warned.push(e), warnHandler: (...a: unknown[]) => void warned.push(a[0], a[2]) };
    const seen: string[] = [];
    const look = () => seen.push(document.body.innerHTML);

    const ends: Array<[string, () => Promise<unknown> | void, unknown]> = [
      ["opened", () => submit(), undefined],
      ["refused, the host repeats the password", () => submit(), new Error(`crypto_wrong_password: ${SECRET} is wrong`)],
      ["refused with something else", () => submit(), { password: SECRET }],
      ["cancelled", async () => (await $("input").setValue(SECRET), await $("cancel").trigger("click")), undefined],
      ["closed", async () => void (await $("input").setValue(SECRET)), undefined],
    ];
    for (const [name, end, refusal] of ends) {
      w = mount(PasswordPrompt, { props: { unlock }, attachTo: document.body, global: { config } });
      if (refusal) unlock.mockRejectedValueOnce(refusal);
      const field = input();
      await end();
      look();
      const emitted = w.emitted();
      w.unmount();
      expect(field.value, name).toBe("");
      // Native events carry the field, not its text.
      const said = Object.values(emitted).flat(2).map((v) => (v instanceof Event ? v.type + (v as InputEvent).data : JSON.stringify(v)));
      events.push(...said);
      look();
    }
    const all = JSON.stringify([seen, events, warned.map(String), logs.map((l) => l.mock.calls.map(String)), stored.mock.calls]);
    expect(all).not.toContain(SECRET);
    expect(unlock.mock.calls.map((c) => c[0])).toEqual([SECRET, SECRET, SECRET]);
  });

  it("closed while the host still tries it, it tells nobody", async () => {
    let fail!: (e: unknown) => void;
    unlock.mockReturnValue(new Promise((_, r) => (fail = r)));
    const logs = vi.spyOn(console, "error").mockImplementation(() => {});
    mountPrompt();
    await submit();
    w.unmount();
    fail(new Error(SECRET));
    await flushPromises();
    expect(logs).not.toHaveBeenCalled();
    expect(w.emitted("unlocked")).toBeUndefined();
  });

  it("speaks the host's language, or its own texts", () => {
    const Host = defineComponent({
      setup() {
        provideOfficeI18n(ref("vi"));
        return () => h(PasswordPrompt, { unlock });
      },
    });
    w = mount(Host);
    expect(w.text()).toContain("File có mật khẩu");
    w.unmount();
    mountPrompt({ text: (k: string) => `<${k}>` });
    expect(w.text()).toContain("<office_password_title>");
  });
});
