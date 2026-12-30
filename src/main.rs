//! KasaDesk — 다른 기기 화면을 보는 따로 띄우는 앱(`kasaterm/docs/screen-service-split.md` 「보기 앱」). 본 앱(카사텀)과 따로 돌아 본 앱이
//! 꺼지거나 다시 떠도 화면이 이어진다. 자기 카사넷 키로 그 기기 화면 서비스(없으면 앱)에 바로 붙는다 — 그 기기는 이 기기 본 앱이
//! `/version` 에 알린 보기 앱 id(`view_id`)를 배워 화면만 내준다. 명부는 이 기기 본 앱에서 배우고 상태 폴더에 남긴다.
//!
//! `kasadesk [--machine <기기>] [--app <본 앱 base>]` — 이미 떠 있으면 그쪽에 넘기고 끝난다.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod account;
mod awake;
mod desk;
mod glass;
mod ipc;
mod login;
mod net;
mod preview;
mod rig;
mod rgb;
mod roster;
mod scene;
mod text;
mod theme;
mod update;
mod wake;
mod weather;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::event_loop::EventLoop;

/// 명부를 다시 묻는 간격.
const ROSTER_EVERY: Duration = Duration::from_secs(5);
/// 관문 계정 기기를 다시 묻는 간격 — 기기마다 `/version` 이 관문을 지나므로 본 앱 명부보다 드물게.
const GATEWAY_EVERY: Duration = Duration::from_secs(30);
/// 이 보기 앱 등록을 되풀이하는 간격 — 데스크톱의 등록 수명(15분)의 3분의 1.
const REGISTER_EVERY: Duration = Duration::from_secs(5 * 60);
/// 등록이 안 됐을 때(이전 버전·길 끊김) 다시 해 보는 간격.
const REGISTER_RETRY: Duration = Duration::from_secs(60);
/// 기록이 이보다 크면 띄울 때 비운다.
const LOG_MAX: u64 = 2 << 20;

/// 상태 폴더 — 하나만 띄우기 소켓·지난 명부·기록. 격리 리그는 `KASATERM_VIEW_STATE`.
fn state_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("KASATERM_VIEW_STATE").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    #[cfg(target_os = "macos")]
    return Some(PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support/kasaterm/desk"));
    #[cfg(windows)]
    return Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("kasaterm").join("desk"));
    #[cfg(not(any(target_os = "macos", windows)))]
    Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/state/kasaterm/desk"))
}

/// Finder·시작 메뉴로 띄우면 stderr 가 어디에도 안 남는다 — 상태 폴더 기록으로 돌린다.
fn log_to(path: &std::path::Path) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > LOG_MAX) {
        let _ = std::fs::remove_file(path);
    }
    let Ok(file) = std::fs::OpenOptions::new().create(true).append(true).open(path) else { return };
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: 열린 파일의 fd 를 stderr 자리로 복제한다 — 파일은 프로세스가 끝날 때까지 살려 둔다.
        unsafe { libc::dup2(file.as_raw_fd(), 2) };
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        // SAFETY: 열린 파일 핸들을 표준 오류로 건다 — 파일은 프로세스가 끝날 때까지 살려 둔다.
        unsafe { windows_sys::Win32::System::Console::SetStdHandle(windows_sys::Win32::System::Console::STD_ERROR_HANDLE, file.as_raw_handle()) };
    }
    std::mem::forget(file);
}

fn arg(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn main() -> anyhow::Result<()> {
    let state = state_dir().ok_or_else(|| anyhow::anyhow!("상태 폴더를 모른다"))?;
    std::fs::create_dir_all(&state)?;
    let open = arg("--machine");
    let app = arg("--app")
        .or_else(|| std::env::var("KASATERM_VIEW_APP").ok().filter(|v| !v.trim().is_empty()))
        .unwrap_or_else(|| "http://127.0.0.1:8765".into());
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("kasadesk-net").enable_all().build()?;
    if rt.block_on(ipc::hand_over(&state, open.as_deref())) {
        return Ok(());
    }
    if std::env::var_os("KASATERM_VIEW_STDERR").is_none() {
        log_to(&state.join("kasadesk.log"));
    }
    eprintln!("[kasadesk] {} 시작 — 본 앱 {app}", env!("CARGO_PKG_VERSION"));
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut event_loop = EventLoop::<desk::Ev>::with_user_event();
    #[cfg(target_os = "macos")]
    if rig::unattended() {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        event_loop.with_activation_policy(ActivationPolicy::Accessory).with_activate_ignoring_other_apps(false);
    }
    let event_loop = event_loop.build()?;
    let proxy = event_loop.create_proxy();
    {
        let _rt = rt.enter();
        let proxy = proxy.clone();
        if let Err(e) = ipc::listen(&state, move |label| drop(proxy.send_event(desk::Ev::Open(label)))) {
            eprintln!("[kasadesk] 하나만 띄우기 길을 못 연다: {e}");
        }
    }
    let net = net::Net::start(rt.handle().clone())?;
    #[cfg(windows)]
    {
        let proxy = proxy.clone();
        update::start(rt.handle().clone(), state.clone(), move |version| drop(proxy.send_event(desk::Ev::UpdateReady(version))));
    }
    let session = Arc::new(account::Session::default());
    session.set(account::load(&state));
    {
        let (net, proxy, cache, session, state) = (net.clone(), proxy.clone(), state.join("roster.json"), session.clone(), state.clone());
        let handle = rt.handle().clone();
        std::thread::Builder::new().name("kasadesk-roster".into()).spawn(move || {
            let client = account::client();
            let me = net.id().to_string();
            let mut known = roster::load(&cache);
            let mut account_rooms = Vec::new();
            let mut revision = None;
            let mut gateway_at: Option<Instant> = None;
            let mut registered: HashMap<String, (Instant, bool)> = HashMap::new();
            let mut reported: Option<(Instant, bool)> = None;
            loop {
                let (generation, account) = session.snapshot();
                if revision != Some(generation) {
                    revision = Some(generation);
                    account_rooms.clear();
                    gateway_at = None;
                    registered.clear();
                    reported = None;
                }
                let (machines, app_alive) = if let Some(cred) = account.as_ref() {
                    if gateway_at.is_none_or(|at| at.elapsed() >= GATEWAY_EVERY) {
                        let result = handle.block_on(account::machines(&client, cred, &account_rooms));
                        if session.revision() != generation { continue; }
                        gateway_at = Some(Instant::now());
                        match result {
                            Ok(list) => account_rooms = list,
                            Err(account::RosterError::Unavailable) => {
                                for machine in &mut account_rooms { machine.fresh = false; }
                            }
                            Err(account::RosterError::Revoked) => {
                                if let Some(rev) = session.clear_login(&state, Some(generation)) {
                                    net.follow(&[]);
                                    let _ = proxy.send_event(desk::Ev::Revoked(rev));
                                }
                                continue;
                            }
                        }
                    }
                    (account_rooms.clone(), false)
                } else {
                    let snap = roster::merge(roster::fetch(&app), &known);
                    if snap.app_alive && snap.machines != known { roster::save(&cache, &snap.machines); }
                    known = snap.machines.clone();
                    (snap.machines, snap.app_alive)
                };
                if session.revision() != generation { continue; }
                net.follow(&machines);
                if proxy.send_event(desk::Ev::Roster { generation, machines, app_alive }).is_err() {
                    return;
                }
                if let Some(cred) = account.as_ref().filter(|_| session.revision() == generation) {
                    if reported.is_none_or(|(at, ok)| at.elapsed() >= if ok { REGISTER_EVERY } else { REGISTER_RETRY }) {
                        reported = Some((Instant::now(), handle.block_on(account::report_ids(&client, cred, &me))));
                    }
                    registered.retain(|id, _| account_rooms.iter().any(|m| m.account.as_ref() == Some(id)));
                    // 이 기기 본 앱도 계정 등록을 받아야 화면 서비스가 이 보기 앱을 들인다 — 명부로 배우는 보기 앱 id 는 남의 기기 것뿐이다.
                    for id in account_rooms.iter().filter(|m| m.fresh).filter_map(|m| m.account.as_ref()) {
                        if session.revision() != generation { break; }
                        if registered.get(id).is_none_or(|(at, ok)| at.elapsed() >= if *ok { REGISTER_EVERY } else { REGISTER_RETRY }) {
                            let ok = handle.block_on(account::register(&client, cred, id, &me)).is_some();
                            registered.insert(id.clone(), (Instant::now(), ok));
                        }
                    }
                }
                session.wait_after(generation, ROSTER_EVERY);
            }
        })?;
    }
    let mut desk = desk::Desk::new(proxy, net, open, session, state);
    event_loop.run_app(&mut desk)?;
    // 받아 둔 새 버전이 있으면 끄는 길에 깐다(칩으로 이미 맡겼으면 아무것도 안 한다).
    #[cfg(windows)]
    update::install_now(false);
    Ok(())
}
