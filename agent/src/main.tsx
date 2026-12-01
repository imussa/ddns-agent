import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./styles.css";

// 右键弹出 "重新加载 / 检查" 是网页特有的，桌面应用里很出戏
document.addEventListener("contextmenu", (event) => {
  const target = event.target as HTMLElement | null;
  if (target?.closest("input, textarea, [data-selectable]")) return;
  event.preventDefault();
});

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
