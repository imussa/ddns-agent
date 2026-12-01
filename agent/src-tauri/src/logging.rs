use serde::Serialize;
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize)]
pub struct LogLine {
    /// 毫秒时间戳，交给前端按本地时区格式化
    pub ts: u64,
    pub level: String,
    pub msg: String,
}

pub fn emit(app: &AppHandle, level: &str, msg: impl Into<String>) {
    let msg = msg.into();
    eprintln!("[{level}] {msg}");
    let line = LogLine {
        ts: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0),
        level: level.into(),
        msg,
    };
    let _ = app.emit("app://log", line);
}
