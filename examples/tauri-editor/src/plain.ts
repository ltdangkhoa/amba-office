import { invoke } from "@tauri-apps/api/core";
import { guardWindow, mountOffice } from "amba-office-vue/tauri";
import "./styles.css";

const by = (id: string) => document.getElementById(id)!;

const office = mountOffice(by("editor"), {
  path: `${await invoke<string>("folder")}/Letter.docx`,
  onState: (_, now) => (by("state").textContent = now.text),
});
by("copy").onclick = () => office.saveCopy();
void guardWindow(); // The window stays open while something is not saved.
