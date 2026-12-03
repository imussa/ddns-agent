import React from "react";
import ReactDOM from "react-dom/client";
import TrayPanel from "./TrayPanel";
import "../styles.css";
import "./tray-panel.css";

// 面板的右键菜单同样没意义
document.addEventListener("contextmenu", (event) => event.preventDefault());

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <TrayPanel />
  </React.StrictMode>,
);
