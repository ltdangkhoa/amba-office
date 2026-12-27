import { invoke } from "@tauri-apps/api/core";
import { createApp } from "vue";
import App from "./App.vue";
import "./styles.css";

createApp(App, { folder: await invoke<string>("folder") }).mount("#app");
