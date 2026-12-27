import { guardWindow, mountOffice } from "amba-office-vue/tauri";

const by = (id: string) => document.getElementById(id)!;

const office = mountOffice(by("editor"), {
  path: "/home/kim/Documents/Budget.xlsx",
  author: "Kim",
  onState: (_, now) => (by("state").textContent = now.text),
});
void guardWindow();

by("letter").onclick = async () => {
  if (await office.canClose()) office.update({ path: "/home/kim/Documents/Letter.docx" });
};
