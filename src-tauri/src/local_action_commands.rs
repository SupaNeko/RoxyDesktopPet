//! 本地动作的 IPC 边界。只信任 Tauri 注入的实际窗口和应用来源，不读取调用参数里的窗口名。
use crate::{
    action_book::{self, PANEL},
    local_action_store::Change,
    local_actions::{LocalActions, Notice, Phase, QuickAction, Snapshot},
};
use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use url::Url;

const SETTINGS: &str = "settings";
const MENU: &str = "pet-menu";
const PET: &str = "pet";

fn allowed(label: &str, url: &Url, labels: &[&str]) -> bool {
    let source = (url.scheme(), url.host_str(), url.port());
    let origin = matches!(
        source,
        ("http" | "https", Some("tauri.localhost"), None) | ("tauri", Some("localhost"), None)
    ) || (cfg!(debug_assertions) && source == ("http", Some("127.0.0.1"), Some(1421)));
    labels.contains(&label)
        && origin
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(url.path(), "/" | "/index.html")
}

pub(super) fn check(window: &WebviewWindow, labels: &[&str]) -> Result<(), String> {
    let url = window.url().map_err(|_| "无法核对窗口来源")?;
    if allowed(window.label(), &url, labels) {
        Ok(())
    } else {
        Err("当前窗口无权执行这项插件操作".into())
    }
}

fn changed(app: &AppHandle, menu: bool) {
    let _ = app.emit_to(SETTINGS, "local-actions-changed", ());
    if menu {
        let _ = app.emit("quick-actions-changed", ());
    }
}

#[tauri::command]
pub(super) async fn get_local_actions(
    window: WebviewWindow,
    state: State<'_, LocalActions>,
) -> Result<Snapshot, String> {
    check(&window, &[SETTINGS])?;
    state.snapshot()
}

#[tauri::command]
pub(super) async fn update_local_actions(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, LocalActions>,
    revision: u64,
    change: Change,
) -> Result<(), String> {
    check(&window, &[SETTINGS])?;
    let actions = state.inner().clone();
    tokio::task::spawn_blocking(move || actions.change(revision, change))
        .await
        .map_err(|_| "保存本地插件时遇到异常")??;
    changed(&app, true);
    action_book::registry_changed(&app);
    Ok(())
}

#[tauri::command]
pub(super) async fn list_quick_actions(
    window: WebviewWindow,
    state: State<'_, LocalActions>,
) -> Result<Vec<QuickAction>, String> {
    check(&window, &[MENU, PANEL])?;
    Ok(state.quick())
}

#[tauri::command]
pub(super) async fn run_local_action(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, LocalActions>,
    id: String,
) -> Result<(), String> {
    check(&window, &[SETTINGS, MENU, PANEL])?;
    if window.label() == PANEL && !app.state::<action_book::ActionBook>().is_open() {
        return Err("请先打开魔法书".into());
    }
    state
        .start(id, move |phase| {
            changed(&app, phase != Phase::Progress);
            // 全局订阅者也可能听见定向事件，事件只传失效通知。正文只能由桌宠窗口主动领取。
            let _ = app.emit_to(PET, "local-action-notices", ());
        })
        .await
}

#[tauri::command]
pub(super) async fn take_local_action_notices(
    window: WebviewWindow,
    state: State<'_, LocalActions>,
) -> Result<Vec<Notice>, String> {
    check(&window, &[PET])?;
    Ok(state.take_notices())
}

#[tauri::command]
pub(super) async fn cancel_local_action(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, LocalActions>,
    id: String,
    run_id: String,
) -> Result<(), String> {
    check(&window, &[SETTINGS])?;
    state.cancel(&id, &run_id)?;
    changed(&app, false);
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum PathKind {
    Program,
    Directory,
    Argument,
}

#[tauri::command]
pub(super) async fn choose_local_action_path(
    window: WebviewWindow,
    kind: PathKind,
) -> Result<Option<String>, String> {
    check(&window, &[SETTINGS])?;
    let dialog = rfd::AsyncFileDialog::new().set_parent(&window);
    let selected = match kind {
        PathKind::Program => {
            dialog
                .set_title("选择解释器或可执行程序")
                .add_filter("可执行程序", &["exe"])
                .pick_file()
                .await
        }
        PathKind::Directory => dialog.set_title("选择工作目录").pick_folder().await,
        PathKind::Argument => {
            dialog
                .set_title("选择作为参数传递的脚本或文件")
                .pick_file()
                .await
        }
    };
    selected
        .map(|file| {
            file.path()
                .to_str()
                .map(str::to_owned)
                .ok_or_else(|| "所选路径无法以 Unicode 表示".into())
        })
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn denies_unrelated_labels_external_pages_and_misleading_urls() {
        let local = Url::parse("http://tauri.localhost/index.html?view=settings").unwrap();
        assert!(allowed(SETTINGS, &local, &[SETTINGS]));
        for label in [MENU, PANEL, PET, "history", "todos", "usage", "other"] {
            assert!(!allowed(label, &local, &[SETTINGS]));
        }
        for url in [
            "https://example.org/?view=settings",
            "https://tauri.localhost.example.org/",
            "http://tauri.localhost:8123/",
            "http://tauri.localhost/extra.html",
            "data:text/html,test",
            "file:///index.html",
            "https://evil@tauri.localhost/",
        ] {
            assert!(!allowed(
                SETTINGS,
                &Url::parse(url).unwrap(),
                &[SETTINGS, MENU]
            ));
        }
    }
}
