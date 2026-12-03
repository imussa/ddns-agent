//! 托盘面板。
//!
//! 一个无边框的小 WebView 窗口，替代系统原生托盘菜单。做法照 cc-switch 的
//! `tray_panel.rs`：点托盘图标时按图标矩形算位置弹出，失焦自动收起，窗口懒创建。
//!
//! 窗口是隐藏状态挂着而不是每次销毁重建——重建要等 WebView 重新初始化，会看见
//! 一个空窗口先闪出来。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

const LABEL: &str = "tray-panel";
/// 逻辑像素。内容就一屏状态加三个按钮，不用更大。
const WIDTH: f64 = 340.0;
const HEIGHT: f64 = 330.0;
/// 和图标之间的空隙
const GAP: f64 = 8.0;

/// 面板收起那一刻。点托盘图标时鼠标会先让面板失焦，两个事件几乎同时到；
/// 不认这个时间差，就会「关掉又立刻弹出来」。
static LAST_BLUR: Mutex<Option<Instant>> = Mutex::new(None);
const BLUR_GRACE: Duration = Duration::from_millis(250);
/// 失焦后等这么久再确认。窗口刚显示出来时焦点会抖几下，立刻收会把面板自己关掉。
const BLUR_SETTLE: Duration = Duration::from_millis(250);

/// 这个面板有没有真正拿到过焦点。
///
/// 窗口刚显示出来、还没被激活时会先来一发 `Focused(false)`，只看 `is_visible()`
/// 就收起的话，面板会一弹出来就把自己关掉。
static HAS_FOCUS: AtomicBool = AtomicBool::new(false);

fn panel(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(LABEL)
}

fn ensure(app: &AppHandle) -> Option<WebviewWindow> {
    if let Some(window) = panel(app) {
        return Some(window);
    }
    match build(app) {
        Ok(window) => Some(window),
        Err(err) => {
            eprintln!("创建托盘面板失败：{err}");
            None
        }
    }
}

/// 启动时先把窗口建出来、藏着。
///
/// 第一次点托盘时才建的话，show 之后 WebView2 还在初始化，窗口会先丢一次焦点，
/// 面板刚弹出来就把自己收起来。
pub fn prewarm(app: &AppHandle) {
    let _ = ensure(app);
}

fn build(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("tray-panel.html".into()))
        .title("DDNS Agent")
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        // 透明画布再叠一层系统阴影，会露出画布边角
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .focused(false)
        .build()?;

    let handle = window.clone();
    window.on_window_event(move |event| match event {
        tauri::WindowEvent::Focused(true) => {
            HAS_FOCUS.store(true, Ordering::Release);
        }
        tauri::WindowEvent::Focused(false)
            if handle.is_visible().unwrap_or(false)
                && HAS_FOCUS.swap(false, Ordering::AcqRel) =>
        {
            // 刚显示出来那一下，WebView 初始化、窗口激活会有几次焦点来回，
            // 等一小会儿再确认：焦点回来了就不算「用户点走了」。
            let window = handle.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(BLUR_SETTLE).await;
                if !window.is_visible().unwrap_or(false) {
                    return;
                }
                if window.is_focused().unwrap_or(false) {
                    HAS_FOCUS.store(true, Ordering::Release);
                    return;
                }
                if let Ok(mut slot) = LAST_BLUR.lock() {
                    *slot = Some(Instant::now());
                }
                let _ = window.hide();
            });
        }
        tauri::WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            let _ = handle.hide();
        }
        _ => {}
    });

    Ok(window)
}

/// 点托盘图标：开着就收起，关着就贴着图标弹出来。
///
/// 左右键都走这里——原生菜单不再用了，面板是唯一的托盘入口。
pub fn toggle(app: &AppHandle, rect: &tauri::Rect) {
    if let Some(window) = panel(app) {
        if window.is_visible().unwrap_or(false) {
            let _ = window.hide();
            HAS_FOCUS.store(false, Ordering::Release);
            return;
        }
    }

    let just_blurred = LAST_BLUR
        .lock()
        .ok()
        .and_then(|mut slot| slot.take())
        .is_some_and(|at| at.elapsed() < BLUR_GRACE);
    if just_blurred {
        return;
    }

    let Some(window) = ensure(app) else {
        return;
    };

    place(&window, rect);
    let _ = window.show();
    let _ = window.set_focus();
    // 让面板每次弹出都重新读一遍状态，不用等轮询
    let _ = window.emit_to(LABEL, "tray-panel://opened", ());
}

/// 把面板放到图标旁边。
///
/// 托盘给的矩形是物理像素，窗口定位也用物理像素，所以全程不换算逻辑坐标，
/// 只把面板尺寸乘一下缩放。
fn place(window: &WebviewWindow, rect: &tauri::Rect) {
    let pos = rect.position.to_physical::<f64>(1.0);
    let size = rect.size.to_physical::<f64>(1.0);
    let scale = window.scale_factor().unwrap_or(1.0);
    let panel_w = WIDTH * scale;
    let panel_h = HEIGHT * scale;

    let Ok(Some(monitor)) =
        window.monitor_from_point(pos.x + size.width / 2.0, pos.y + size.height / 2.0)
    else {
        return;
    };

    // 用工作区而不是整块屏幕：任务栏占掉的那条不能压
    let work = monitor.work_area();
    let left = work.position.x as f64;
    let top = work.position.y as f64;
    let right = left + work.size.width as f64;
    let bottom = top + work.size.height as f64;
    let margin = GAP * scale;

    // 贴着图标右下角，右边对齐
    let mut x = pos.x + size.width - panel_w;
    let mut y = pos.y + size.height + margin;

    // 下面放不下（任务栏在底部）就翻到图标上方
    if y + panel_h > bottom {
        y = pos.y - panel_h - margin;
    }

    x = x.max(left + margin).min(right - panel_w - margin);
    y = y.max(top + margin).min(bottom - panel_h - margin);

    let _ = window.set_position(PhysicalPosition::new(x, y));
}

/// 面板里点了某一项之后收起自己。
pub fn hide(app: &AppHandle) {
    HAS_FOCUS.store(false, Ordering::Release);
    if let Some(window) = panel(app) {
        let _ = window.hide();
    }
}
