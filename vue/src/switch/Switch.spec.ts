import { describe, expect, it } from "vitest";
import { mount } from "@vue/test-utils";
import { ref } from "vue";
import { Switch } from ".";

describe("Switch primitive", () => {
  it("renders switch root with thumb", () => {
    const wrapper = mount(Switch, {
      props: {
        checked: false,
      },
    });

    const button = wrapper.find("button");
    expect(button.exists()).toBe(true);
    expect(button.attributes("role")).toBe("switch");
    expect(button.attributes("data-state")).toBe("unchecked");

    const thumb = wrapper.find("span");
    expect(thumb.exists()).toBe(true);
    expect(thumb.classes()).toContain("ao:rounded-full");
  });

  it("reflects checked state via data-state attribute", () => {
    const wrapper = mount(Switch, {
      props: {
        checked: true,
      },
    });

    const button = wrapper.find("button");
    expect(button.attributes("data-state")).toBe("checked");
  });

  it("toggles value on click and emits update:checked", async () => {
    const TestComponent = {
      components: { Switch },
      setup() {
        const isEnabled = ref(false);
        return { isEnabled };
      },
      template: `<Switch v-model:checked="isEnabled" />`,
    };

    const wrapper = mount(TestComponent);
    const button = wrapper.find("button");

    expect(wrapper.vm.isEnabled).toBe(false);
    expect(button.attributes("data-state")).toBe("unchecked");

    await button.trigger("click");
    expect(wrapper.vm.isEnabled).toBe(true);
    expect(button.attributes("data-state")).toBe("checked");
  });

  it("supports disabled state and prevents toggle", async () => {
    const TestComponent = {
      components: { Switch },
      setup() {
        const isEnabled = ref(false);
        return { isEnabled };
      },
      template: `<Switch v-model:checked="isEnabled" disabled />`,
    };

    const wrapper = mount(TestComponent);
    const button = wrapper.find("button");

    expect(button.attributes("disabled")).toBeDefined();
    await button.trigger("click");
    expect(wrapper.vm.isEnabled).toBe(false);
  });

  it("merges custom class with default styling", () => {
    const wrapper = mount(Switch, {
      props: {
        class: "custom-switch-class",
      },
    });

    const button = wrapper.find("button");
    expect(button.classes()).toContain("custom-switch-class");
    expect(button.classes()).toContain("ao:rounded-full");
  });
});
