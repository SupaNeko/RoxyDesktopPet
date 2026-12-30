//! 手动启用的 Windows 集成测试。使用真实 WebView2、生产命令和临时数据库，
//! 不装载 .env、不注册托盘/自启/钩子，不启动麦克风、语音服务或后台调度。
use crate::{db, llm, AsrEnvConfig};
use serde_json::json;
use std::{
    collections::BTreeMap,
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};
use tauri::{
    webview::PageLoadEvent, AppHandle, Emitter, Manager, State, Webview, WebviewWindowBuilder,
};

struct Reports {
    action_dir: std::path::PathBuf,
    book_stage: std::sync::atomic::AtomicU8,
    paused: Arc<tokio::sync::Notify>,
    expected: usize,
    results: Arc<Mutex<BTreeMap<String, String>>>,
}

#[tauri::command]
fn smoke_report(app: AppHandle, view: Webview, reports: State<'_, Reports>, status: String) {
    eprintln!("隐藏窗口 {} 验收结果 {status}", view.label());
    let mut results = reports.results.lock().unwrap();
    results.insert(view.label().to_string(), status);
    if results.len() == reports.expected {
        drop(results);
        app.exit(0);
    }
}

#[tauri::command]
async fn smoke_wait_for_worker(reports: State<'_, Reports>) -> Result<(), String> {
    tokio::time::timeout(Duration::from_secs(8), reports.paused.notified())
        .await
        .map_err(|_| "后台请求尚未到达".to_string())
}

/// 只有这个测试二进制包含临时脚本和路径，实际安装包不开放这两个命令。
#[tauri::command]
fn smoke_action_fixture(reports: State<'_, Reports>) -> serde_json::Value {
    let dir = &reports.action_dir;
    let program = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    json!({"program":program,"cwd":dir,"args":["-NoProfile","-NonInteractive","-File",dir.join("临时 检查.ps1"),"测试 参数"]})
}

#[tauri::command]
fn smoke_saw_progress(reports: State<'_, Reports>) {
    std::fs::write(reports.action_dir.join("progress.flag"), "ok").unwrap();
}

// 只在隐藏的验收窗口模拟交互，不移动用户的鼠标、不开启麦克风，也不把测试入口编进发布版。
#[tauri::command]
fn smoke_pet_motion(
    window: tauri::WebviewWindow,
    hovered: Option<bool>,
    at_taskbar: Option<bool>,
    dragging: Option<bool>,
    tapped: Option<bool>,
    playing: Option<bool>,
    speaking: Option<bool>,
    reminder: Option<u32>,
    points: Option<Vec<[f64; 2]>>,
) -> Vec<bool> {
    assert_eq!(window.label(), "pet");
    if let Some(value) = hovered {
        window.emit("pet-hover-changed", value).unwrap();
    }
    if dragging == Some(true) {
        window.emit_to("pet", "pet-dragged", ()).unwrap();
    }
    if tapped == Some(true) {
        window.emit_to("pet", "pet-tapped", ()).unwrap();
    }
    if let Some(index) = reminder {
        // 用同一条通知链路覆盖连续到期、重复投递和普通回复的恢复，不创建真实待办。
        let message = json!({
            "id": format!("notice-{index}"),
            "trigger_type": if index == 0 { "user_text" } else { "reminder_due" },
            "content": format!("临时消息 <b>{index}</b>"),
            "japanese_text": "読み上げ専用",
            "created_at": 1700000000000_u64,
            "emotion": "calm"
        });
        window.emit_to("pet", "assistant-message", message).unwrap();
    }
    if let Some(speaking) = speaking {
        let state = if speaking { "speaking" } else { "listening" };
        window
            .emit_to("pet", "voice-status", json!({ "state": state }))
            .unwrap();
    }
    if let Some(playing) = playing {
        window
            .emit_to(
                "pet",
                "pet-playback",
                json!({"id": "smoke", "playing": playing}),
            )
            .unwrap();
    }
    if let Some(at_bar) = at_taskbar {
        window
            .emit_to("pet", "pet-dropped", json!({ "atTaskbar": at_bar }))
            .unwrap();
    }
    crate::native_hit_test::smoke_hits(window.app_handle(), &points.unwrap_or_default())
}

// 按真实按钮的 CSS 坐标走物理像素命中和跨窗事件，不向系统注入输入。
#[tauri::command]
fn smoke_control_point(window: tauri::WebviewWindow, x: f64, y: f64) -> Result<bool, String> {
    assert_eq!(window.label(), crate::pet_controls::PANEL);
    assert!(!window.is_visible().unwrap());
    let origin = window.outer_position().unwrap();
    let dpi = window.scale_factor().unwrap();
    let hit = crate::pet_controls::pointer(
        window.app_handle(),
        origin.x + (x * dpi).round() as i32,
        origin.y + (y * dpi).round() as i32,
    );
    check_control_frame(&window)?;
    Ok(hit)
}

// 在隐藏的真实 WebView2 上复现单击的激活和非客户区重绘，不操作系统光标或当前前台应用。
fn check_control_frame(window: &tauri::WebviewWindow) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let hwnd = window.hwnd().map_err(|e| e.to_string())?.0 as _;
    unsafe {
        let click = ((WM_LBUTTONDOWN << 16) | HTCLIENT) as isize;
        if SendMessageW(hwnd, WM_MOUSEACTIVATE, hwnd as usize, click) != MA_NOACTIVATE as isize {
            return Err("点击悬浮按钮会激活窗口或吞掉点击".into());
        }
        SendMessageW(hwnd, WM_NCACTIVATE, 1, 0);
        SendMessageW(hwnd, WM_NCPAINT, 1, 0);
        SendMessageW(hwnd, WM_NCACTIVATE, 0, 0);
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if style & (WS_CAPTION | WS_THICKFRAME | WS_SYSMENU) != 0
            || style & WS_POPUP == 0
            || ex & (WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE) != 0
            || ex & WS_EX_NOACTIVATE == 0
        {
            return Err(format!("悬浮按钮恢复了系统边框 {style:08x} / {ex:08x}"));
        }
    }
    Ok(())
}

// 在有底部任务栏的显示器中优先选择最上面的一块，只动隔离的隐藏窗口。
#[tauri::command]
async fn smoke_taskbar(
    window: tauri::WebviewWindow,
    align: bool,
    restore: Option<bool>,
) -> Result<serde_json::Value, String> {
    assert_eq!(window.label(), "pet");
    assert!(!window.is_visible().map_err(|e| e.to_string())?);
    let feet = crate::native_hit_test::pet_feet(window.app_handle(), false)
        .ok_or("没有收到桌宠锚点")?
        .round() as i32;
    let size = window.outer_size().map_err(|e| e.to_string())?;
    let Some(monitor) = window
        .available_monitors()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|m| {
            let work = m.work_area();
            let depth =
                m.position().y + m.size().height as i32 - work.position.y - work.size.height as i32;
            f64::from(depth) >= 16. * m.scale_factor()
        })
        .min_by_key(|m| m.position().y)
    else {
        return Ok(serde_json::Value::Null);
    };
    let work = monitor.work_area();
    let edge = work.position.y + work.size.height as i32;
    if restore == Some(true) {
        let saved = crate::PetWindowPosition {
            x: work.position.x + work.size.width as i32 / 2,
            y: edge - 24,
            anchored: true,
        };
        let origin = saved.anchored_origin(&window).ok_or("无法换算启动锚点")?;
        let from = window.scale_factor().map_err(|e| e.to_string())?;
        window.set_position(origin).map_err(|e| e.to_string())?;
        eprintln!("隐藏桌宠启动定位，缩放 {from} → {}", monitor.scale_factor());
        return Ok(json!({ "center": saved.x, "windowBottom": saved.y }));
    }
    if align {
        window
            .set_position(tauri::PhysicalPosition::new(
                work.position.x + (work.size.width as i32 - size.width as i32) / 2,
                edge - feet,
            ))
            .map_err(|e| e.to_string())?;
    }
    let pos = window.outer_position().map_err(|e| e.to_string())?;
    let status = json!({
        "edge": edge,
        "anchor": pos.y + feet,
        "screenBottom": monitor.position().y + monitor.size().height as i32,
        "windowBottom": pos.y + size.height as i32,
        "center": pos.x + size.width as i32 / 2,
        "x": pos.x,
    });
    eprintln!("隐藏桌宠任务栏验收 {status}");
    Ok(status)
}

// 只有测试进程可以同步各个隐藏窗口的步骤。用原生移动事件验收，不接管用户的真实光标。
#[tauri::command]
fn smoke_book_stage(reports: State<'_, Reports>, step: Option<u8>) -> u8 {
    use std::sync::atomic::Ordering;
    if let Some(value) = step {
        reports.book_stage.fetch_max(value, Ordering::SeqCst);
    }
    reports.book_stage.load(Ordering::SeqCst)
}

#[tauri::command]
async fn smoke_book_position(
    window: tauri::WebviewWindow,
    book: State<'_, crate::action_book::ActionBook>,
    move_panel: bool,
) -> Result<serde_json::Value, String> {
    assert_eq!(window.label(), crate::action_book::PANEL);
    let mut point = window.outer_position().map_err(|e| e.to_string())?;
    if move_panel {
        book.start_move(&window)?;
        let work = window.current_monitor().unwrap().unwrap();
        let x = work.work_area().position.x;
        point.x += if point.x > x + 80 { -48 } else { 48 };
        window.set_position(point).map_err(|e| e.to_string())?;
    }
    Ok(json!([point.x, point.y]))
}

fn report_handler() -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        smoke_report,
        smoke_wait_for_worker,
        smoke_action_fixture,
        smoke_book_stage,
        smoke_book_position,
        smoke_pet_motion,
        smoke_control_point,
        smoke_taskbar,
        smoke_saw_progress
    ]
}

#[test]
fn desktop_smoke() {
    let dir = tempfile::tempdir().unwrap();
    let action_dir = dir.path().join("临时 动作");
    std::fs::create_dir(&action_dir).unwrap();
    std::fs::write(
        action_dir.join("临时 检查.ps1"),
        concat!(
            "\u{feff}",
            r#"
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
if ($args.Count -ne 1 -or $args[0] -ne '测试 参数') { exit 5 }
if ($env:ROXY_TEST_NO_INHERIT) { exit 6 }
if ([IO.File]::Exists('progress.flag')) { Start-Sleep -Seconds 12 }
[Console]::Error.WriteLine('ROXY {"type":"result","message":"错误流内容"}')
[Console]::WriteLine('ROXY {"type":"progress","message":"临时进度标记"}')
[Console]::Out.Flush()
for ($i=0; $i -lt 150; $i++) {
    if ([IO.File]::Exists('progress.flag')) { break }
    Start-Sleep -Milliseconds 80
}
if (-not [IO.File]::Exists('progress.flag')) { exit 7 }
[Console]::WriteLine('ROXY {"type":"result","message":"<b>临时结果标记</b>"}')
"#
        ),
    )
    .unwrap();
    let mut conn = db::open(&dir.path().join("smoke.db")).unwrap();
    crate::learning_store::install(&mut conn).unwrap();
    conn.execute("UPDATE app_settings SET search_api_key='test-only-key'", [])
        .unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let paused = Arc::new(tokio::sync::Notify::new());
    let (model, server) = rt.block_on(llm::fixture::mock_with_pause(vec![json!({
        "role":"assistant", "content":"[12-26 16:32] 一起庆祝吧。\n\n一緒にお祝いしましょう。"
    }),json!({"role":"assistant","content":"我们再练一练。"}),json!({"role":"assistant","content":json!({"edits":[
        {"action":"add","word":"傘","kana":"かさ","meaning":"雨伞","example":"傘を持って行きます。","example_zh":"我会带伞去。"}
    ]}).to_string()}), json!({"role":"assistant","content":json!({
        "edits":[],"guide":{"observation":"今天练习过读音。","next_step":"下一题练习「駅」的读音。",
        "focus":"reading","word_ids":[8]}
    }).to_string()}),
        json!({"role":"assistant","content":"先看第一章，再回顾笔记。"}),
        json!({"role":"assistant","content":"泡好茶了呀。"}),
        json!({"role":"assistant","content":"周末读书计划已经整理好。"})
    ],Some((5,paused.clone()))));
    let asr = AsrEnvConfig {
        app_id: String::new(),
        api_key: String::new(),
        api_secret: String::new(),
    };
    let mut context = tauri::generate_context!();
    let config = context.config_mut();
    config.identifier = "com.roxydesktoppet.smoke".into();
    config.build.dev_url = None;
    let mut windows = std::mem::take(&mut config.app.windows);
    let expected = windows.len();
    // 面板使用和发布版相同的懒加载路径，其他窗口在下方显式创建。
    let index = windows
        .iter()
        .position(|w| w.label == crate::action_book::PANEL)
        .unwrap();
    let mut book = windows.remove(index);
    assert!(!book.create && !book.visible);
    book.always_on_top = false;
    book.data_directory = Some(dir.path().join("webview"));
    config.app.windows.push(book);
    let results = Arc::new(Mutex::new(BTreeMap::new()));
    let commands = super::command_handler();
    let reporting = report_handler();
    let cache = dir.path().join("webview");
    let app = super::app_builder(conn, model, asr, dir.path())
        .any_thread()
        .manage(Reports {
            action_dir,
            book_stage: std::sync::atomic::AtomicU8::new(0),
            paused,
            expected,
            results: results.clone(),
        })
        .invoke_handler(move |request| {
            if matches!(
                request.message.command(),
                "smoke_report"
                    | "smoke_wait_for_worker"
                    | "smoke_action_fixture"
                    | "smoke_book_stage"
                    | "smoke_book_position"
                    | "smoke_pet_motion"
                    | "smoke_control_point"
                    | "smoke_taskbar"
                    | "smoke_saw_progress"
            ) {
                reporting(request)
            } else {
                commands(request)
            }
        })
        .on_page_load(|view, payload| {
            if matches!(payload.event(), PageLoadEvent::Finished) {
                view.eval(include_str!("desktop_smoke.js")).unwrap();
            }
        })
        .setup(move |app| {
            for mut window in windows {
                window.visible = false;
                window.focus = false;
                window.always_on_top = false;
                let view = WebviewWindowBuilder::from_config(app, &window)?
                    .data_directory(cache.clone())
                    .build()?;
                if window.label == crate::pet_controls::PANEL {
                    crate::pet_controls_frame::install(&view)?;
                    check_control_frame(&view)?;
                }
                // 固定测试桌宠的脚底和水平中心。系统随机摆放的隐藏窗口可能贴近屏幕上沿，
                // 气泡收起时面板会从侧面切回上方，不能直接比较两次定位的横坐标。
                if window.label == "pet" {
                    if let Some(monitor) = view.current_monitor()? {
                        let work = monitor.work_area();
                        let size = view.outer_size()?;
                        view.set_position(tauri::PhysicalPosition::new(
                            work.position.x + work.size.width.saturating_sub(size.width) as i32 / 2,
                            work.position.y + work.size.height.saturating_sub(size.height) as i32,
                        ))?;
                    }
                }
            }
            Ok(())
        })
        .build(context)
        .unwrap();
    let handle = app.handle().clone();
    let (stop, wait) = mpsc::channel();
    let watchdog = std::thread::spawn(move || {
        if wait.recv_timeout(Duration::from_secs(155)).is_err() {
            handle.exit(1);
        }
    });
    let exit = app.run_return(|_, _| {});
    let _ = stop.send(());
    watchdog.join().unwrap();
    let results = results.lock().unwrap();
    eprintln!("隐藏窗口验收：{results:?}");
    assert_eq!(exit, 0);
    assert_eq!(results.len(), expected);
    assert!(results.values().all(|status| status == "ok"));
    let requests = rt.block_on(server).unwrap();
    assert_eq!(requests.len(), 7);
    let mut persisted = Vec::new();
    for name in [
        "smoke.db",
        "smoke.db-wal",
        "local-actions.json",
        "action-book-position.json",
        "logs/roxydesktoppet.log",
    ] {
        let path = dir.path().join(name);
        if path.is_file() {
            persisted.push(std::fs::read(path).unwrap());
        }
    }
    assert!(dir.path().join("local-actions.json").is_file());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("action-book-position.json")).unwrap(),
        "null"
    );
    for marker in [
        "临时进度标记",
        "临时结果标记",
        "错误流内容",
        "临时 检查.ps1",
        "测试 参数",
    ] {
        assert!(requests
            .iter()
            .all(|request| !request.to_string().contains(marker)));
        assert!(persisted.iter().all(|file| !file
            .windows(marker.len())
            .any(|bytes| bytes == marker.as_bytes())));
    }
    assert!(requests[4].to_string().contains("独立处理"));
    assert!(requests[5].to_string().contains("刚泡了杯茶"));
    assert_eq!(requests[5]["tools"].as_array().unwrap().len(), 1);
    assert!(requests[6].to_string().contains("核对这份成稿"));
    assert!(requests[3].to_string().contains("需要教学建议"));
    assert!(requests[3].to_string().contains("今日答题"));
    assert!(!requests[3].to_string().contains("喜欢散步"));
    assert!(requests[2].to_string().contains("学习偏好"));
    assert!(!requests[2].to_string().contains("一起庆祝吧"));
    assert!(!requests[2].to_string().contains("喜欢散步"));
    assert_eq!(requests[0]["tools"].as_array().unwrap().len(), 1);
    assert_eq!(requests[0]["tools"][0]["function"]["name"], "reply_to_user");
    assert!(!requests[0].to_string().contains("test-only-key"));
}

/// 仅用主动指定的、已停止写入的备份做升级验收。SQLite 只打开临时副本，
/// WAL 随库复制，不能丢掉尚未执行检查点的最后几次提交。
#[test]
#[ignore = "需要显式提供关闭桌宠后备份的 data 目录"]
fn upgrade_snapshot() {
    use rusqlite::Connection;
    use std::{fs, path::PathBuf};

    let source = PathBuf::from(std::env::var_os("ROXY_UPGRADE_FIXTURE").expect("缺少升级样本目录"));
    let temp = tempfile::tempdir().unwrap();
    let before = temp.path().join("before.db");
    let after = temp.path().join("after.db");
    fs::copy(source.join("roxydesktoppet.db"), &before).unwrap();
    let wal = source.join("roxydesktoppet.db-wal");
    if wal.try_exists().unwrap() {
        fs::copy(wal, temp.path().join("before.db-wal")).unwrap();
    }
    let check = |conn: &Connection| {
        let state: String = conn
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .unwrap();
        assert!(state == "ok", "数据库完整性检查失败");
    };
    {
        let conn = Connection::open(&before).unwrap();
        check(&conn);
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .unwrap();
    }
    fs::copy(&before, &after).unwrap();
    let mut installed_counts = None;
    for _ in 0..2 {
        let mut conn = db::open(&after).expect("升级副本迁移失败");
        crate::learning_store::install(&mut conn).unwrap();
        assert!(db::get_settings(&conn).is_ok(), "迁移后的设置无法载入");
        check(&conn);
        conn.execute("ATTACH DATABASE ? AS old", [before.to_str().unwrap()])
            .unwrap();
        for (table, columns) in [
            ("messages", "id, role, content, created_at"),
            ("todos", "id, title, status, due_at_utc"),
            ("words", "id, group_id, word, kana, meaning, correct_count, wrong_count, streak"),
            ("quiz_records", "id, word_id, question, options_json, correct_index, selected_index, is_correct, created_at, answered_at"),
            ("memories", "*"),
            ("mcp_servers", "id, name, enabled"),
        ] {
            let exists: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM old.sqlite_master WHERE type='table' AND name=?)",
                [table], |row| row.get(0)).unwrap();
            if exists {
                let lost: bool = conn.query_row(
                    &format!("SELECT EXISTS(SELECT {columns} FROM old.{table} EXCEPT SELECT {columns} FROM main.{table})"),
                    [], |row|row.get(0)).unwrap();
                assert!(!lost, "旧表 {table} 的记录在迁移后存在差异");
            }
        }
        let counts: (i64, i64, i64, i64) = conn.query_row(
            "SELECT (SELECT count(*) FROM memory_documents), (SELECT sum(length(body)) FROM memory_documents),
             (SELECT count(*) FROM words), (SELECT count(*) FROM word_groups)", [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
        assert!(counts.0 == 5 && counts.2 > 0);
        if let Some(previous) = installed_counts {
            assert!(counts == previous, "重复启动改变了记忆或词本");
        }
        installed_counts = Some(counts);
    }
}
