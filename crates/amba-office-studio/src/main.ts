import "amba-office-vue/dist/amba-office-vue.css";
import "amba-office-vue/dist/word.css";
import "amba-office-vue/dist/slides.css";
import "amba-office-vue/dist/tauri.css";
import { createApp } from "vue";
import App from "./App.vue";
import { followTheme } from "./host/theme";
import "./styles.css";

followTheme();
createApp(App).mount("#app");
