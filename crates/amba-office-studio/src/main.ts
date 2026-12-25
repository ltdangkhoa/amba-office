import { setFontRequester } from "amba-office-render";
import "amba-office-vue/dist/amba-office-vue.css";
import "amba-office-vue/dist/word.css";
import "amba-office-vue/dist/slides.css";
import { installDocumentFonts } from "amba-office-vue/sheet";
import { createApp } from "vue";
import App from "./App.vue";
import { onFontsLoaded, requestFonts } from "./host/fonts";
import { followTheme } from "./host/theme";
import "./styles.css";

followTheme();
setFontRequester(requestFonts);
installDocumentFonts({ onLoaded: onFontsLoaded, request: requestFonts });
createApp(App).mount("#app");
