import { createApp } from "vue";
import App from "./App.vue";
import UpdatePrompt from "./components/update/UpdatePrompt.vue";
import { workbench } from "./stores/workbench";
import "./style.css";
import "./styles/workbench.css";
import "./styles/canon.css";

workbench.setTab("dictionary");

createApp(App).mount("#app");

const updateRoot = document.createElement("div");
updateRoot.id = "update-prompt-root";
document.body.appendChild(updateRoot);
createApp(UpdatePrompt).mount(updateRoot);
