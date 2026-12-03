use std::collections::HashMap;
use std::net::{Ipv4Addr, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;

use crate::roster::Machine;

#[derive(Clone)]
pub enum Route {
    Lan { mac: [u8; 6], broadcast: Ipv4Addr },
    Helper { program: PathBuf, args: Vec<String> },
}

#[derive(Default)]
pub struct Routes(HashMap<String, Route>);

impl Routes {
    pub fn load(state: &Path) -> Self {
        let path = state.join("wake.json");
        let Ok(file) = std::fs::read_to_string(&path) else { return Self::default() };
        let Ok(entries) = serde_json::from_str::<HashMap<String, Value>>(&file) else {
            eprintln!("[power] wake.json을 읽을 수 없다");
            return Self::default();
        };
        Self(entries.into_iter().filter_map(|(id, entry)| {
            let route = crate::account::valid_machine_id(&id).then(|| Route::parse(&entry)).flatten();
            if route.is_none() { eprintln!("[power] wake.json의 전원 연결 하나를 읽지 못했다"); }
            route.map(|route| (id, route))
        }).collect())
    }

    pub fn for_machine(&self, machine: &Machine) -> Option<&Route> {
        [machine.account.as_deref(), machine.kasanet["id"].as_str()]
            .into_iter().flatten().find_map(|id| self.0.get(id))
    }
}

fn parse_mac(raw: &str) -> Option<[u8; 6]> {
    let digits: Vec<u8> = raw.bytes().filter(|b| *b != b':' && *b != b'-').collect();
    if digits.len() != 12 { return None; }
    let mut mac = [0; 6];
    for (byte, pair) in mac.iter_mut().zip(digits.chunks_exact(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    (mac != [0; 6] && mac[0] & 1 == 0).then_some(mac)
}

fn magic_packet(mac: [u8; 6]) -> [u8; 102] {
    let mut packet = [0xff; 102];
    for chunk in packet[6..].chunks_exact_mut(6) {
        chunk.copy_from_slice(&mac);
    }
    packet
}

impl Route {
    fn parse(value: &Value) -> Option<Self> {
        if let Some(mac) = value["mac"].as_str() {
            let broadcast = value["broadcast"].as_str().unwrap_or("255.255.255.255").parse::<Ipv4Addr>().ok()?;
            if !broadcast.is_broadcast() && !broadcast.is_private() && !broadcast.is_link_local() { return None; }
            return Some(Self::Lan { mac: parse_mac(mac)?, broadcast });
        }
        let program = PathBuf::from(value["program"].as_str()?);
        if !program.is_absolute() { return None; }
        // Executable paths and arguments come only from the local configuration.
        let args = if let Some(args) = value.get("args") {
            args.as_array()?.iter().map(|arg| arg.as_str().map(str::to_owned)).collect::<Option<_>>()?
        } else {
            Vec::new()
        };
        Some(Self::Helper { program, args })
    }

    pub async fn send(&self) -> anyhow::Result<()> {
        match self {
            Self::Lan { mac, broadcast } => {
                let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
                socket.set_broadcast(true)?;
                socket.send_to(&magic_packet(*mac), (*broadcast, 9))?;
            }
            Self::Helper { program, args } => {
                let mut child = tokio::process::Command::new(program).args(args)
                    .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
                    .kill_on_drop(true).spawn()?;
                let status = tokio::time::timeout(Duration::from_secs(120), child.wait()).await??;
                anyhow::ensure!(status.success(), "켜기 도구가 실패했어요");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wake_packet_has_sync_bytes_and_sixteen_target_addresses() {
        let address = parse_mac("02:01:02:03:04:05").unwrap();
        let packet = magic_packet(address);
        assert_eq!(&packet[..6], &[0xff; 6]);
        assert!(packet[6..].chunks_exact(6).all(|chunk| chunk == address));
        assert!(parse_mac("ff:ff:ff:ff:ff:ff").is_none());
        assert!(parse_mac("44:00:22:11:33").is_none());
    }

    #[test]
    fn config_does_not_send_packets_to_public_addresses_or_use_path_lookup() {
        assert!(Route::parse(&json!({"mac":"02:01:02:03:04:05", "broadcast":"8.8.8.8"})).is_none());
        assert!(Route::parse(&json!({"program":"relative-helper"})).is_none());
        assert!(Route::parse(&json!({"mac":"02:01:02:03:04:05", "broadcast":"192.168.1.255"})).is_some());
    }
}
