//! 보기 앱의 카사넷 노드 — 이 기기 보기 앱 키(`identity::view_key_path`, 본 앱이 `/version` 의 `view_id` 로 알린다)로 뜨고
//! 아무 연결도 받지 않는다. 기기마다 그 기기 화면 서비스 노드(있으면)와 앱 노드로 길을 쥐고, 가까운 길(직통·우리 중계)이 서면
//! 거기에 화면을 붙인다. 본 앱은 공용 중계에 데이터를 싣지 않는다 — ssh 라는 다른 길이 있어서다. 보기 앱은 다른 길이 없으니
//! 가까운 길이 `NEAR_GRACE` 안에 안 서면 화질을 낮춰 공용 중계로 붙고, 가까운 길이 서면 제 화질로 다시 붙는다.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kasa_cast::{Config, Watch, SCREEN_ALPN, SCREEN_LINK_ALPN};
use kasa_castview::{OnEvent, Start, OLD_SENDER};
use kasa_net::iroh::endpoint::{presets, Connection, PortmapperConfig};
use kasa_net::iroh::{Endpoint, EndpointAddr, EndpointId};
use kasa_net::{identity, peer, AllowList, Link, LinkState, RelayTrust};
use serde_json::Value;

use crate::roster::Machine;

/// 검증 리그용 — UDP 를 이 주소(예: `127.0.0.2:0`)에만 연다. 본 앱과 같은 이름이다.
const BIND_ENV: &str = "KASATERM_KASANET_BIND";

/// 공용 중계로만 닿은 채 이만큼 지나면 그 길로 붙는다 — 직통은 될 자리면 1초 안에 선다(`kasaterm/docs/kasanet.md` P0).
const NEAR_GRACE: Duration = Duration::from_secs(3);
/// 어느 길로도 못 닿은 채 이만큼 지나면 못 닿는다고 알린다 — 카사넷이 한 번 거는 상한(10초)과 같다.
const REACH_GRACE: Duration = Duration::from_secs(10);
/// 가까운 길이 이만큼 이어지면 느린 길로 열어 둔 화면을 옮긴다 — 길이 오락가락할 때마다 화면이 깜빡이지 않게.
const SETTLE: Duration = Duration::from_secs(3);
/// 가까운 길로 열어 둔 화면은 이만큼 기다렸다 느린 길로 옮긴다 — 망을 옮기면 iroh 는 5초마다 직통을 다시 뚫는다. 그동안 흐르던
/// 연결은 끊기지 않고 공용 중계로 간다.
const LEAVE_NEAR: Duration = Duration::from_secs(10);
/// 붙은 화면에 이만큼 아무것도 안 오면 길이 죽은 것이다 — 보는 쪽이 1초마다 시계를 물으니 산 길이면 늘 답이 온다. QUIC 은 30초를
/// 기다리고, 그동안 화면은 멈춘 그림이다. 와이파이가 다시 붙는 몇 초는 연결을 그대로 두고 넘긴다.
const SILENT: Duration = Duration::from_secs(8);
/// 화면 연결 한 번에 기다리는 상한 — 카사넷 길이 거는 상한과 같다.
const CONNECT_LIMIT: Duration = Duration::from_secs(10);

const SEARCHING: &str = "그 기기로 가는 길을 찾고 있어요";
const UNREACHABLE: &str = "그 기기에 닿지 않아요. 켜져 있고 인터넷에 연결돼 있는지 확인해 주세요";
const UNKNOWN: &str = "그 기기의 주소를 아직 몰라요. 이 컴퓨터에서 카사텀을 켜거나 카사계정으로 로그인해 주세요";
const REFUSED: &str = "그 기기의 카사텀이 이 컴퓨터를 아직 몰라요. 두 기기의 카사텀을 업데이트해 주세요";

/// 공용 중계는 왕복 200ms 대에 초당 46KB(0.37Mbps)로 묶여 있다(2026-12-30 실측). 글자를 읽고 누를 만큼만 남긴다 — 압축률은 보내는
/// 쪽이 받는 최솟값이고, 압축하지 않는 소리(1.6Mbps)는 싣지 않는다.
fn slow_config(config: Config) -> Config {
    let cap = |v: u32, max: u32| if v == 0 { max } else { v.min(max) };
    Config {
        bitrate: config.bitrate.min(1_000_000),
        fps: config.fps.min(8),
        refine: config.refine.min(2),
        max_w: cap(config.max_w, 1280),
        max_h: cap(config.max_h, 800),
        audio: false,
        ..config
    }
}

/// 한 기기에 지금 어떻게 닿나.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Reach {
    Down,
    /// 공용 중계로만.
    Far,
    /// 직통이나 우리 중계.
    Near,
}

/// 화면을 어느 길로 붙일까.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Route {
    Near,
    /// 공용 중계 — 느리다.
    Far,
    Searching,
    Unreachable,
}

impl Route {
    pub fn connects(self) -> bool {
        matches!(self, Route::Near | Route::Far)
    }
}

fn route(reach: Reach, held: Duration) -> Route {
    match reach {
        Reach::Near => Route::Near,
        Reach::Far if held >= NEAR_GRACE => Route::Far,
        Reach::Down if held >= REACH_GRACE => Route::Unreachable,
        Reach::Far | Reach::Down => Route::Searching,
    }
}

/// 열린 화면을 다른 길로 옮길 때인가. `far` 는 그 화면을 공용 중계로 열었다는 뜻이다.
fn should_move(far: bool, reach: Reach, held: Duration) -> bool {
    match reach {
        Reach::Near => far && held >= SETTLE,
        Reach::Far => !far && held >= LEAVE_NEAR,
        Reach::Down => false,
    }
}

/// 기기 하나와의 길 — 화면 서비스 노드와 앱 노드.
#[derive(Default)]
struct Paths {
    service: Option<Link>,
    app: Option<Link>,
    /// 그 기기 앱이 화면 스트림을 받는 버전이다(`kasanet.screen`).
    screen: bool,
    /// 지금 닿는 꼴과 그 꼴이 된 때.
    held: Option<(Reach, Instant)>,
}

impl Paths {
    /// 화면을 실을 길 — 서비스 노드가 먼저다(본 앱이 다시 떠도 이어진다). 닿는 꼴이 같으면 서비스, 다르면 더 가까운 쪽.
    fn best(&self) -> Option<(&Link, LinkState, Reach)> {
        let look = |l: &'_ Link| {
            let state = l.state();
            let reach = match state {
                LinkState::Direct { .. } | LinkState::TrustedRelay { .. } => Reach::Near,
                LinkState::Relay => Reach::Far,
                LinkState::Down => Reach::Down,
            };
            (state, reach)
        };
        let app = self.app.as_ref().filter(|_| self.screen);
        let found: Vec<_> = [self.service.as_ref(), app].into_iter().flatten().map(|l| (l, look(l))).collect();
        [Reach::Near, Reach::Far, Reach::Down]
            .into_iter()
            .find_map(|want| found.iter().find(|(_, (_, reach))| *reach == want))
            .map(|&(l, (state, reach))| (l, state, reach))
    }

    fn observe(&mut self) -> (Reach, Duration) {
        let reach = self.best().map_or(Reach::Down, |(_, _, reach)| reach);
        let now = Instant::now();
        let since = match self.held {
            Some((was, at)) if was == reach => at,
            _ => now,
        };
        self.held = Some((reach, since));
        (reach, now.duration_since(since))
    }

    /// 화면을 보낼 줄 아는 노드가 하나라도 있나.
    fn sends(&self) -> bool {
        self.service.is_some() || self.screen
    }

    /// 그 기기가 이 보기 앱 id 를 모른다 — 허용 목록 훅의 거절(`kasanet: unknown endpoint`)이 길의 마지막 오류에 남는다.
    fn refused(&self) -> bool {
        [&self.service, &self.app].into_iter().flatten().any(|l| l.last_error().is_some_and(|e| e.contains("unknown endpoint") || e.contains("403")))
    }
}

pub struct Net {
    pub handle: tokio::runtime::Handle,
    endpoint: Endpoint,
    trust: RelayTrust,
    paths: Mutex<HashMap<String, Paths>>,
}

impl Net {
    /// 보기 앱 키로 엔드포인트를 띄운다. 허용 목록이 비어 들어오는 연결은 핸드셰이크에서 다 끊긴다.
    pub fn start(handle: tokio::runtime::Handle) -> anyhow::Result<Arc<Self>> {
        let path = identity::view_key_path().ok_or_else(|| anyhow::anyhow!("홈 폴더를 모른다"))?;
        let key = identity::load_or_create(&path)?;
        let own = kasa_net::relay::own_relays();
        let endpoint = handle.block_on(async {
            let mut builder = kasa_net::builder(presets::Minimal, key, &AllowList::default()).relay_mode(kasa_net::relay::relay_mode(&own));
            let rig = std::env::var(BIND_ENV).ok().and_then(|v| v.trim().parse::<std::net::SocketAddr>().ok());
            if let Some(at) = rig {
                builder = builder.clear_ip_transports().bind_addr(at)?;
                if at.ip().is_loopback() {
                    // 루프백 리그는 공유기에 묻지 않는다 — UPnP 가 0.0.0.0 을 열어 방화벽 묻기 창이 사람 화면에 뜬다.
                    builder = builder.portmapper_config(PortmapperConfig::Disabled);
                }
            }
            anyhow::Ok(builder.bind().await?)
        })?;
        eprintln!("[kasadesk] 보기 앱 {} 준비", endpoint.id().fmt_short());
        let _rt = handle.enter();
        tokio::spawn(kasa_net::relay::fall_back_when_denied(endpoint.clone(), own.clone(), |line| eprintln!("[kasadesk] {line}")));
        tokio::spawn(kasa_net::portmap::keep_swept(endpoint.clone(), |s| {
            eprintln!("[kasadesk] 공유기 UPnP 매핑 정리 — 이 노드 것 {}칸 중 {}칸 지움", s.mine, s.removed);
        }));
        Ok(Arc::new(Self { handle: handle.clone(), endpoint, trust: kasa_net::relay::relay_trust(&own), paths: Mutex::new(HashMap::new()) }))
    }

    pub fn id(&self) -> EndpointId {
        self.endpoint.id()
    }

    /// 이 보기 앱이 도는 기기 — 그 기기 본 앱이 이 보기 앱 키를 `view_id` 로 알린다.
    pub fn is_here(&self, m: &Machine) -> bool {
        m.kasanet["view_id"].as_str().is_some_and(|id| id == self.id().to_string())
    }

    /// 명부를 따라 길을 세우고 고친다. 명부에서 빠진 기기의 길은 놓는다.
    pub fn follow(&self, machines: &[Machine]) {
        let _rt = self.handle.enter();
        let mut paths = self.paths.lock().unwrap_or_else(|e| e.into_inner());
        paths.retain(|label, _| machines.iter().any(|m| &m.label == label));
        for m in machines {
            let p = paths.entry(m.label.clone()).or_default();
            p.screen = m.kasanet.get("screen").and_then(Value::as_bool).unwrap_or(false);
            let service = m.kasanet.get("screen_node").and_then(peer::addr_from_json).filter(|a| a.id != self.id());
            self.keep(&mut p.service, service, SCREEN_LINK_ALPN, &format!("{} 화면 서비스", m.label));
            let app = peer::addr_from_json(&m.kasanet).filter(|a| a.id != self.id());
            self.keep(&mut p.app, app, kasa_net::fwd::ALPN, &m.label);
        }
    }

    fn keep(&self, slot: &mut Option<Link>, addr: Option<EndpointAddr>, alpn: &'static [u8], name: &str) {
        match (slot.as_ref(), addr) {
            // 못 닿던 기기의 새 주소를 배우면 다시 걸 차례를 기다리지 않고 바로 건다 — 중계를 옮긴 기기를 곧바로 따라간다.
            (Some(link), Some(addr)) if link.id() == addr.id && (link.state() != LinkState::Down || link.addr() == addr) => link.set_addr(addr),
            (_, Some(addr)) => {
                eprintln!("[kasadesk] {name} {} 길 시작", addr.id.fmt_short());
                *slot = Some(Link::start_alpn(self.endpoint.clone(), addr, self.trust.clone(), alpn));
            }
            (_, None) => *slot = None,
        }
    }

    /// 그 기기 화면에 붙는 길과, 못 붙으면 창에 띄울 까닭.
    pub fn route(&self, label: &str) -> (Route, &'static str) {
        let mut paths = self.paths.lock().unwrap_or_else(|e| e.into_inner());
        let Some(p) = paths.get_mut(label) else { return (Route::Searching, UNKNOWN) };
        let (reach, held) = p.observe();
        let route = route(reach, held);
        let why = if !p.sends() {
            OLD_SENDER
        } else if reach == Reach::Down && p.refused() {
            REFUSED
        } else if route == Route::Unreachable {
            UNREACHABLE
        } else {
            SEARCHING
        };
        (route, why)
    }

    /// 열린 화면을 다른 길로 다시 열 때인가 — 느린 길로 열었는데 가까운 길이 섰거나, 그 반대다.
    pub fn should_move(&self, label: &str, far: bool) -> bool {
        let mut paths = self.paths.lock().unwrap_or_else(|e| e.into_inner());
        paths.get_mut(label).is_some_and(|p| {
            let (reach, held) = p.observe();
            should_move(far, reach, held)
        })
    }

    /// `route` 가 고른 길로 붙는다. 그사이 길이 바뀌었으면 까닭만 들고 기다린다.
    pub fn start_view(self: &Arc<Self>, label: &str, route: Route) -> Start {
        let paths = self.paths.lock().unwrap_or_else(|e| e.into_inner());
        let (far, target) = match route {
            Route::Near => (false, Reach::Near),
            Route::Far => (true, Reach::Far),
            Route::Searching | Route::Unreachable => return Start::Wait(SEARCHING.into()),
        };
        let Some((link, state, _)) = paths.get(label).and_then(Paths::best).filter(|(_, _, reach)| *reach == target) else {
            return Start::Wait(SEARCHING.into());
        };
        let (addr, path) = (link.addr(), path_name(state));
        let (me, label) = (self.clone(), label.to_string());
        Start::Connect(Box::new(move |config: Config, on: OnEvent| -> Option<Watch> {
            let config = if far { slow_config(config) } else { config };
            let net = me.clone();
            let connect = async move {
                let Ok(tried) = tokio::time::timeout(CONNECT_LIMIT, net.endpoint.connect(addr, SCREEN_ALPN)).await else {
                    net.redial(&label);
                    return Err("그 기기가 답하지 않아요".into());
                };
                let conn: Connection = tried.map_err(|e| format!("연결 실패: {e}"))?;
                tokio::spawn(close_when_silent(conn.clone(), move || net.redial(&label)));
                Ok((conn, path))
            };
            Some(kasa_cast::spawn_watch(&me.handle, connect, config, on))
        }))
    }

    /// 그 기기로 가는 길을 놓고 새로 건다. iroh 는 그 기기와의 연결이 하나라도 남아 있으면 골라 둔 길을 버리지 않아, 길을 쥔
    /// 연결을 그대로 두면 새 연결도 죽은 길로 건다.
    fn redial(&self, label: &str) {
        let mut paths = self.paths.lock().unwrap_or_else(|e| e.into_inner());
        let Some(p) = paths.get_mut(label) else { return };
        eprintln!("[kasadesk] {label} 답이 없어 길을 새로 건다");
        for (slot, alpn) in [(&mut p.service, SCREEN_LINK_ALPN), (&mut p.app, kasa_net::fwd::ALPN)] {
            if let Some(addr) = slot.take().map(|old| old.addr()) {
                *slot = Some(Link::start_alpn(self.endpoint.clone(), addr, self.trust.clone(), alpn));
            }
        }
        p.held = None;
    }

    /// 고르기 장면에 표시할 길 — (표시할 글, 닿나).
    pub fn path_status(&self, label: &str) -> (String, bool) {
        let mut paths = self.paths.lock().unwrap_or_else(|e| e.into_inner());
        let Some(p) = paths.get_mut(label) else { return ("주소 모름".into(), false) };
        let (reach, held) = p.observe();
        let route = route(reach, held);
        let who = |l: &Link| if p.service.as_ref().is_some_and(|s| s.id() == l.id()) { "서비스" } else { "앱" };
        match p.best() {
            Some((l, LinkState::Direct { rtt }, _)) => (format!("{} 직통 {}ms", who(l), rtt.as_millis()), true),
            Some((l, LinkState::TrustedRelay { rtt }, _)) => (format!("{} 국내 중계 {}ms", who(l), rtt.as_millis()), true),
            _ if !p.sends() => ("화면을 못 보내는 버전".into(), false),
            _ if route == Route::Far => ("먼 중계 · 느려요".into(), true),
            _ if reach == Reach::Down && p.refused() => ("이 컴퓨터를 모름".into(), false),
            _ if route == Route::Unreachable => ("닿지 않음".into(), false),
            _ => ("길 찾는 중".into(), false),
        }
    }
}

/// 연결에 `SILENT` 동안 아무것도 안 오면 닫고 `stalled` 를 부른다. 연결이 먼저 닫히면 조용히 끝난다.
async fn close_when_silent(conn: Connection, stalled: impl FnOnce()) {
    let (mut seen, mut at) = (conn.stats().udp_rx.bytes, Instant::now());
    loop {
        tokio::select! {
            _ = conn.closed() => return,
            () = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
        let bytes = conn.stats().udp_rx.bytes;
        if bytes != seen {
            (seen, at) = (bytes, Instant::now());
        } else if at.elapsed() >= SILENT {
            conn.close(0u32.into(), b"silent");
            stalled();
            return;
        }
    }
}

fn path_name(state: LinkState) -> &'static str {
    match state {
        LinkState::Direct { .. } => "kasanet",
        _ => "kasanet-relay",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: fn(u64) -> Duration = Duration::from_secs;

    #[test]
    fn a_far_relay_is_used_only_after_the_near_path_had_its_chance() {
        assert_eq!(route(Reach::Near, S(0)), Route::Near);
        assert_eq!(route(Reach::Far, S(1)), Route::Searching);
        assert_eq!(route(Reach::Far, NEAR_GRACE), Route::Far);
        assert_eq!(route(Reach::Down, S(6)), Route::Searching);
        assert_eq!(route(Reach::Down, REACH_GRACE), Route::Unreachable);
    }

    #[test]
    fn an_open_view_moves_once_the_other_path_has_settled() {
        assert!(!should_move(true, Reach::Near, S(1)), "막 선 직통은 조금 지켜본다");
        assert!(should_move(true, Reach::Near, SETTLE));
        assert!(!should_move(false, Reach::Near, S(60)));
        assert!(!should_move(false, Reach::Far, S(6)), "망을 옮겨 직통을 다시 뚫는 사이");
        assert!(should_move(false, Reach::Far, LEAVE_NEAR));
        assert!(!should_move(true, Reach::Far, S(60)));
        assert!(!should_move(true, Reach::Down, S(60)) && !should_move(false, Reach::Down, S(60)));
    }

    #[test]
    fn the_far_path_lowers_quality_and_keeps_the_chosen_display() {
        let asked = Config { max_w: 3024, max_h: 1964, display: Some(2), audio: true, ..Config::default() };
        let slow = slow_config(asked);
        assert_eq!((slow.max_w, slow.max_h, slow.fps, slow.bitrate), (1280, 800, 8, 1_000_000));
        assert_eq!((slow.display, slow.audio), (Some(2), false));
        let small = slow_config(Config { max_w: 800, max_h: 0, bitrate: 500_000, ..Config::default() });
        assert_eq!((small.max_w, small.max_h, small.bitrate), (800, 800, 500_000));
    }
}
