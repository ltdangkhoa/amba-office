import { describe, expect, it } from "vitest";
import { flushPromises } from "@vue/test-utils";
import { mount } from "@vue/test-utils";
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from ".";

describe("Tooltip primitives", () => {
  it("renders trigger element within provider", () => {
    const wrapper = mount(
      {
        components: { TooltipProvider, Tooltip, TooltipTrigger, TooltipContent },
        template: `
          <TooltipProvider>
            <Tooltip>
              <TooltipTrigger as-child>
                <button class="test-trigger">Hover Me</button>
              </TooltipTrigger>
              <TooltipContent>Tooltip Information</TooltipContent>
            </Tooltip>
          </TooltipProvider>
        `,
      },
      {
        attachTo: document.body,
      },
    );

    const trigger = wrapper.find(".test-trigger");
    expect(trigger.exists()).toBe(true);
    expect(trigger.text()).toBe("Hover Me");

    wrapper.unmount();
  });

  it("renders open tooltip content with proper styling classes", async () => {
    const wrapper = mount(
      {
        components: { TooltipProvider, Tooltip, TooltipTrigger, TooltipContent },
        template: `
          <TooltipProvider :delay-duration="0">
            <Tooltip :open="true">
              <TooltipTrigger as-child>
                <button>Trigger</button>
              </TooltipTrigger>
              <TooltipContent class="custom-tooltip-content">
                <span>Detailed Help Info</span>
              </TooltipContent>
            </Tooltip>
          </TooltipProvider>
        `,
      },
      {
        attachTo: document.body,
      },
    );

    await flushPromises();
    const content = document.body.querySelector(".custom-tooltip-content");
    expect(content).not.toBeNull();
    expect(content?.textContent).toContain("Detailed Help Info");
    expect(content?.className).toContain("ao:bg-primary");
    expect(content?.className).toContain("ao:text-primary-foreground");
    expect(content?.className).toContain("ao:rounded-md");
    expect(content?.className).toContain("custom-tooltip-content");

    wrapper.unmount();
  });
});
