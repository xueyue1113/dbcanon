import { createApp } from "vue";
import App from "./App.vue";
import UpdatePrompt from "./components/update/UpdatePrompt.vue";
import "./style.css";
import "./styles/workbench.css";

createApp(App).mount("#app");

const updateRoot = document.createElement("div");
updateRoot.id = "update-prompt-root";
document.body.appendChild(updateRoot);
createApp(UpdatePrompt).mount(updateRoot);
