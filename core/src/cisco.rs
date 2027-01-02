// This file is part of Stratagram: https://github.com/shinsterneck/stratagram
// Copyright 2026 Shin Sterneck. Licensed under the Apache License, Version 2.0 (see LICENSE).
// SPDX-License-Identifier: Apache-2.0

//! Diagrams from Cisco devices, out of what their CLI prints: the running
//! configuration, `show cdp neighbors [detail]`, `show lldp neighbors
//! [detail]`, `show mac address-table` and `show ip arp` (IOS, IOS XE,
//! NX-OS and ASA), as captured in text files.
//!
//! A file may hold one device's output or a whole session across several
//! devices: each prompt (`sw1#show ...`) says whose output follows, and a
//! file without prompts belongs to the device its `hostname` names, else
//! to the one its file name names. What each output is comes from its
//! contents, not from the command, so abbreviated commands and outputs
//! saved without their command read the same.
//!
//! Devices are the captured ones and the neighbors CDP and LLDP report;
//! links are the CDP and LLDP neighborships, one per pair of ports however
//! often they are reported, plus routed point-to-point links (/30 and /31, /126 and /127)
//! between the configurations where no neighborship shows them. Line types
//! come from the configuration: trunks, routed interfaces, routed
//! subinterfaces over a trunk and access ports. Port channels name their
//! member links. What the MAC address tables show on edge ports (not
//! trunks, not towards a neighbor) becomes a host per MAC address, named by
//! its IP address from any ARP or IPv6 neighbor table (IPv4 first), on a layer of its own; a port with
//! many MAC addresses gets one device for all of them. A MAC address of a
//! captured device (its own ARP entries) links that device instead.
//!
//! Tunnels go on a layer of their own, between the devices that own their
//! ends: GRE and IPsec tunnel interfaces by their `tunnel destination`,
//! crypto maps by their `set peer`, and VXLAN by the peers of an NVE
//! interface (`show nve peers`, or static `peer-ip`/`ingress-replication`).
//! A peer address no captured interface has becomes a device of its own.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::i18n::Language;
use crate::model::{Connector, Diagram, Endpoint, Id, LinkKind, LinkStyle, MAX_UPLINKS, PANEL_MAX_PORTS, PatchPanel, Rect, Side};

/// More MAC addresses than this on one edge port are drawn as one device.
pub const MAX_HOSTS_PER_PORT: usize = 4;

/// What one device's output says about it.
#[derive(Debug, Default, Clone)]
pub struct Capture {
    pub hostname: String,
    pub interfaces: Vec<Interface>,
    pub neighbors: Vec<Neighbor>,
    pub macs: Vec<MacEntry>,
    pub arp: Vec<ArpEntry>,
    pub tunnels: Vec<Tunnel>,
    /// The device type its configuration suggests ("" if it says nothing).
    pub kind: String,
}

/// An interface of the running configuration.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Interface {
    /// Its short name ("Gi1/0/1").
    pub name: String,
    pub description: String,
    pub mode: Mode,
    pub addresses: Vec<(IpAddr, u8)>,
    pub channel_group: Option<u32>,
    /// Has 802.1Q subinterfaces (router on a stick).
    pub subinterfaces: bool,
    /// The ASA interface name ("outside").
    pub nameif: String,
    pub crypto_map: String,
    pub tunnel_destination: Option<IpAddr>,
    /// GRE protected by IPsec, or an IPsec virtual tunnel interface.
    pub tunnel_ipsec: bool,
    /// VXLAN peers configured statically on an NVE interface.
    pub vxlan_peers: Vec<IpAddr>,
}

/// A tunnel from one of the device's interfaces to a peer address.
#[derive(Debug, Clone, PartialEq)]
pub struct Tunnel {
    /// VXLAN, IPsec, or L3 for plain GRE.
    pub kind: LinkKind,
    pub interface: String,
    pub peer: IpAddr,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Unknown,
    Access,
    Trunk,
    Routed,
}

/// A CDP or LLDP neighbor.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Neighbor {
    /// The local interface, short.
    pub local: String,
    /// The neighbor's name as it reports it.
    pub device: String,
    /// Its interface towards us, short.
    pub port: String,
    pub platform: String,
    pub capabilities: String,
    /// From a detailed listing (else from a table, where names may be cut).
    pub detailed: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MacEntry {
    pub vlan: String,
    /// Twelve lowercase hex digits.
    pub mac: String,
    pub port: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArpEntry {
    pub ip: IpAddr,
    pub mac: String,
    pub interface: String,
    /// One of the device's own addresses.
    pub own: bool,
}

/// The captures in a text file named `name`: one per device whose prompt
/// it shows, or one for the whole file.
pub fn parse(name: &str, text: &str) -> Vec<Capture> {
    let mut parts: Vec<(String, Vec<&str>)> = vec![(String::new(), vec![])];
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if let Some((host, _)) = prompt(line) {
            parts.push((host, vec![]));
        } else if let Some(p) = parts.last_mut() {
            p.1.push(line);
        }
    }
    let mut out: Vec<Capture> = vec![];
    for (host, lines) in parts {
        let mut c = parse_lines(&lines);
        if !host.is_empty() {
            c.hostname = host;
        }
        if c.hostname.is_empty() && c.interfaces.is_empty() && c.neighbors.is_empty() && c.macs.is_empty() && c.arp.is_empty() && c.tunnels.is_empty() {
            continue;
        }
        match out.iter_mut().find(|o| o.hostname.is_empty() || c.hostname.is_empty() || same_name(&o.hostname, &c.hostname)) {
            Some(o) => merge(o, c),
            None => out.push(c),
        }
    }
    for c in out.iter_mut().filter(|c| c.hostname.is_empty()) {
        c.hostname = file_stem(name);
    }
    out.retain(|c| !c.interfaces.is_empty() || !c.neighbors.is_empty() || !c.macs.is_empty() || !c.arp.is_empty() || !c.tunnels.is_empty());
    out
}

fn merge(into: &mut Capture, c: Capture) {
    if into.hostname.is_empty() {
        into.hostname = c.hostname;
    }
    for i in c.interfaces {
        match into.interfaces.iter_mut().find(|o| o.name == i.name) {
            Some(o) => *o = i,
            None => into.interfaces.push(i),
        }
    }
    into.neighbors.extend(c.neighbors);
    into.macs.extend(c.macs);
    into.arp.extend(c.arp);
    for t in c.tunnels {
        if !into.tunnels.contains(&t) {
            into.tunnels.push(t);
        }
    }
    if into.kind.is_empty() {
        into.kind = c.kind;
    }
}

fn file_stem(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = match base.rsplit_once('.') {
        Some((s, _)) if !s.is_empty() => s,
        _ => base,
    };
    stem.to_string()
}

/// A CLI prompt with what follows it: ("sw1", "show cdp neighbors").
fn prompt(line: &str) -> Option<(String, &str)> {
    let at = line.find(['#', '>'])?;
    let (host, rest) = (&line[..at], &line[at + 1..]);
    let host = host.split_once('(').map_or(host, |(h, _)| h);
    let ok = host.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !line[..at].contains(char::is_whitespace);
    if !ok || rest.starts_with(['#', '>']) {
        return None;
    }
    Some((host.to_string(), rest.trim()))
}

fn parse_lines(lines: &[&str]) -> Capture {
    let mut c = Capture::default();
    parse_config(lines, &mut c);
    c.neighbors.extend(parse_cdp_detail(lines));
    c.neighbors.extend(parse_lldp_detail(lines));
    c.neighbors.extend(parse_tables(lines));
    let mut address: Option<&str> = None;
    for line in lines {
        if let Some(t) = nve_peer(line) {
            if !c.tunnels.contains(&t) {
                c.tunnels.push(t);
            }
            address = None;
            continue;
        }
        if let Some(m) = mac_entry(line) {
            c.macs.push(m);
        } else if let Some(a) = arp_entry(line).or_else(|| address.and_then(|ip| arp_entry(&format!("{ip} {line}")))) {
            c.arp.push(a);
        }
        let t = line.trim();
        address = (!t.contains(char::is_whitespace) && t.parse::<Ipv6Addr>().is_ok()).then_some(t);
    }
    c
}

// Names

/// The short form of an interface name: "GigabitEthernet1/0/1",
/// "Gig 1/0/1" and "Gi1/0/1" are all "Gi1/0/1".
pub fn short_name(name: &str) -> String {
    let name = name.trim();
    let split = name.find(|c: char| c.is_ascii_digit()).unwrap_or(name.len());
    let (letters, rest) = name.split_at(split);
    let rest: String = rest.chars().filter(|c| !c.is_whitespace()).collect();
    let l: String = letters.trim().to_ascii_lowercase().chars().filter(|c| *c != '-').collect();
    const NAMES: &[(&str, &str)] = &[
        ("hundredgig", "Hu"), ("fortygig", "Fo"), ("twentyfivegig", "Twe"), ("twogig", "Tw"), ("tengig", "Te"), ("fivegig", "Fi"),
        ("gigabitethernet", "Gi"), ("fastethernet", "Fa"), ("ethernet", "Eth"), ("portchannel", "Po"), ("vlan", "Vl"),
        ("loopback", "Lo"), ("tunnel", "Tu"), ("serial", "Se"), ("management", "Ma"), ("mgmt", "mgmt"),
    ];
    if l.is_empty() || rest.is_empty() {
        return name.to_string();
    }
    let short = NAMES
        .iter()
        .find(|(_, s)| s.eq_ignore_ascii_case(&l))
        .or_else(|| NAMES.iter().find(|(full, _)| l.len() >= 2 && l != "port" && full.starts_with(&l) || l.starts_with(full)));
    match short {
        Some((_, s)) => format!("{s}{rest}"),
        None => format!("{}{rest}", letters.trim()),
    }
}

/// Whether `name` is an interface of the kind hosts and neighbors plug
/// into (not a VLAN, loopback or tunnel interface, not the CPU).
fn physical(name: &str) -> bool {
    let s = short_name(name);
    let letters: String = s.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    matches!(letters.as_str(), "Hu" | "Fo" | "Twe" | "Tw" | "Te" | "Fi" | "Gi" | "Fa" | "Eth" | "Po" | "Se" | "Ma" | "mgmt")
        && s.len() > letters.len()
}

/// A device name without its domain and serial number ("sw1.corp.local",
/// "sw1(FOC1234)" are "sw1"), in lowercase to compare.
fn name_key(name: &str) -> String {
    let n = name.trim();
    let n = n.split_once('(').map_or(n, |(h, _)| h).trim();
    let n = if n.parse::<Ipv4Addr>().is_ok() { n } else { n.split('.').next().unwrap_or(n) };
    n.to_ascii_lowercase()
}

fn same_name(a: &str, b: &str) -> bool {
    name_key(a) == name_key(b)
}

/// A device name to show: without domain and serial number.
fn display_name(name: &str) -> String {
    let n = name.trim();
    let n = n.split_once('(').map_or(n, |(h, _)| h).trim();
    if n.parse::<Ipv4Addr>().is_ok() { n.to_string() } else { n.split('.').next().unwrap_or(n).to_string() }
}

/// A MAC address in any of the usual spellings, as twelve lowercase hex
/// digits.
fn mac(token: &str) -> Option<String> {
    let t = token.trim();
    let groups: Vec<&str> = t.split(['.', ':', '-']).collect();
    let sizes: Vec<usize> = groups.iter().map(|g| g.len()).collect();
    if !(sizes == [4, 4, 4] || sizes == [2, 2, 2, 2, 2, 2]) {
        return None;
    }
    let hex: String = groups.concat();
    (hex.len() == 12 && hex.chars().all(|c| c.is_ascii_hexdigit())).then(|| hex.to_ascii_lowercase())
}

/// Capabilities as words, from CDP's words or letters or LLDP's letters.
fn capability_words(text: &str, lldp: bool) -> String {
    let mut out: Vec<&str> = vec![];
    for w in text.split([' ', ',']).filter(|w| !w.is_empty()) {
        let word = match (lldp, w) {
            (true, "B") => "switch",
            (true, "R") => "router",
            (true, "W") => "access-point",
            (true, "T") => "phone",
            (true, "S") => "station",
            (false, "R") => "router",
            (false, "S") => "switch",
            (false, "T") => "trans-bridge",
            (false, "H") => "host",
            (false, "P") => "phone",
            (_, w) if w.len() > 1 => w,
            _ => continue,
        };
        let word = match word.to_ascii_lowercase().as_str() {
            "router" => "router",
            "switch" => "switch",
            "trans-bridge" => "trans-bridge",
            "host" => "host",
            "phone" => "phone",
            "station" => "station",
            "access-point" => "access-point",
            _ => continue,
        };
        if !out.contains(&word) {
            out.push(word);
        }
    }
    out.join(" ")
}

/// Twelve hex digits as Cisco writes them: "0050.7966.6800".
pub fn cisco_mac(hex: &str) -> String {
    if hex.len() != 12 {
        return hex.to_string();
    }
    format!("{}.{}.{}", &hex[0..4], &hex[4..8], &hex[8..12])
}

// The running configuration

fn parse_config(lines: &[&str], c: &mut Capture) {
    let mut current: Option<Interface> = None;
    let mut subs: HashSet<String> = HashSet::new();
    let (mut switchports, mut routing, mut firewall, mut nexus) = (false, false, false, false);
    let mut crypto_block: Option<String> = None;
    let mut map_peers: Vec<(String, IpAddr)> = vec![];
    let mut map_on: Vec<(String, String)> = vec![];
    let done = |c: &mut Capture, i: Option<Interface>| {
        if let Some(i) = i {
            c.interfaces.push(i);
        }
    };
    for line in lines {
        let trimmed = line.trim();
        if !line.starts_with([' ', '\t']) {
            done(c, current.take());
            crypto_block = None;
            if let ["crypto", "map", name, rest @ ..] = trimmed.split_whitespace().collect::<Vec<_>>().as_slice() {
                match rest {
                    ["interface", nameif, ..] => map_on.push((name.to_string(), nameif.to_string())),
                    [_, "set", "peer", peers @ ..] => map_peers.extend(peers.iter().filter_map(|p| p.parse().ok()).map(|p| (name.to_string(), p))),
                    [_, "ipsec-isakmp" | "ipsec-manual" | "gdoi", ..] | [_] => crypto_block = Some(name.to_string()),
                    _ => {}
                }
                continue;
            }
            if let Some(h) = trimmed.strip_prefix("hostname ").or_else(|| trimmed.strip_prefix("switchname ")) {
                c.hostname = h.trim().trim_matches('"').to_string();
            } else if let Some(name) = trimmed.strip_prefix("interface ") {
                let name = name.split_whitespace().next().unwrap_or("");
                if let Some((parent, _)) = name.split_once('.') {
                    subs.insert(short_name(parent));
                }
                current = Some(Interface { name: short_name(name), ..Default::default() });
            } else if trimmed.starts_with("ASA Version") || trimmed.starts_with("FTD Version") || trimmed.starts_with("PIX Version") {
                firewall = true;
            } else if trimmed.starts_with("router ospf") || trimmed.starts_with("router bgp") || trimmed.starts_with("router eigrp")
                || trimmed.starts_with("router isis") || trimmed.starts_with("ip route ")
            {
                routing = true;
            } else if trimmed.starts_with("feature ") {
                nexus = true;
            }
            continue;
        }
        let words: Vec<&str> = trimmed.split_whitespace().collect();
        if let Some(name) = &crypto_block {
            if let ["set", "peer", peers @ ..] = words.as_slice() {
                map_peers.extend(peers.iter().filter_map(|p| p.parse().ok()).map(|p| (name.clone(), p)));
            }
            continue;
        }
        let Some(i) = current.as_mut() else { continue };
        match words.as_slice() {
            ["description", ..] => i.description = trimmed["description".len()..].trim().to_string(),
            ["switchport", "mode", "trunk", ..] => { i.mode = Mode::Trunk; switchports = true; }
            ["switchport", "mode", "access", ..] => { i.mode = Mode::Access; switchports = true; }
            ["switchport", "access", ..] if i.mode == Mode::Unknown => { i.mode = Mode::Access; switchports = true; }
            ["switchport", "trunk", ..] => switchports = true,
            ["switchport"] => switchports = true,
            ["no", "switchport"] => i.mode = Mode::Routed,
            ["channel-group", n, ..] => i.channel_group = n.parse().ok(),
            ["nameif", name, ..] => {
                firewall = true;
                i.nameif = name.to_string();
            }
            ["nameif"] => firewall = true,
            ["crypto", "map", name, ..] => i.crypto_map = name.to_string(),
            ["tunnel", "destination", addr, ..] => i.tunnel_destination = addr.parse().ok(),
            ["tunnel", "mode", "ipsec", ..] | ["tunnel", "protection", "ipsec", ..] => i.tunnel_ipsec = true,
            [.., "peer-ip" | "ingress-replication", addr] if i.name.to_ascii_lowercase().starts_with("nve") => {
                if let Ok(a) = addr.parse::<IpAddr>()
                    && !a.is_multicast()
                {
                    i.vxlan_peers.push(a);
                }
            }
            ["ipv6", "address", addr, rest @ ..] => {
                let parsed = addr.split_once('/').and_then(|(a, len)| a.parse::<Ipv6Addr>().ok().zip(len.parse::<u8>().ok()));
                if let Some((a, len)) = parsed
                    && !rest.iter().any(|w| w.eq_ignore_ascii_case("link-local"))
                    && !link_local(&a)
                {
                    i.addresses.push((IpAddr::V6(a), len));
                    if i.mode == Mode::Unknown {
                        i.mode = Mode::Routed;
                    }
                }
            }
            ["ip" | "ipv4", "address", addr, rest @ ..] => {
                let parsed = match addr.split_once('/') {
                    Some((a, len)) => a.parse().ok().zip(len.parse().ok()),
                    None => addr.parse().ok().zip(rest.first().and_then(|m| m.parse::<Ipv4Addr>().ok()).map(|m| u32::from(m).count_ones() as u8)),
                };
                if let Some((a, len)) = parsed
                    && !rest.contains(&"secondary")
                {
                    let a = (IpAddr::V4(a), len);
                    i.addresses.push(a);
                    if i.mode == Mode::Unknown {
                        i.mode = Mode::Routed;
                    }
                }
            }
            _ => {}
        }
    }
    done(c, current.take());
    for i in c.interfaces.iter_mut() {
        i.subinterfaces = subs.contains(&i.name);
    }
    for i in &c.interfaces {
        if let Some(peer) = i.tunnel_destination {
            let kind = if i.tunnel_ipsec { LinkKind::Ipsec } else { LinkKind::L3 };
            c.tunnels.push(Tunnel { kind, interface: i.name.clone(), peer });
        }
        for peer in &i.vxlan_peers {
            c.tunnels.push(Tunnel { kind: LinkKind::Vxlan, interface: i.name.clone(), peer: *peer });
        }
    }
    for (map, peer) in map_peers {
        let on = map_on.iter().find(|(m, _)| *m == map).map(|(_, n)| n.as_str());
        let interface = c
            .interfaces
            .iter()
            .find(|i| i.crypto_map == map || on.is_some_and(|n| i.nameif == n))
            .map(|i| i.name.clone())
            .unwrap_or_default();
        let t = Tunnel { kind: LinkKind::Ipsec, interface, peer };
        if !c.tunnels.contains(&t) {
            c.tunnels.push(t);
        }
    }
    c.interfaces.retain(|i| !i.name.contains('.'));
    c.kind = if firewall {
        "firewall"
    } else if switchports || nexus {
        "switch"
    } else if routing || c.interfaces.iter().any(|i| i.mode == Mode::Routed && physical(&i.name)) || c.tunnels.iter().any(|t| t.kind != LinkKind::Vxlan) {
        "router"
    } else {
        ""
    }
    .into();
}

// CDP and LLDP

fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let t = line.trim();
    let rest = t.strip_prefix(key)?;
    let rest = rest.strip_prefix(':')?;
    Some(rest.trim())
}

fn parse_cdp_detail(lines: &[&str]) -> Vec<Neighbor> {
    let mut out = vec![];
    let mut cur: Option<Neighbor> = None;
    let push = |out: &mut Vec<Neighbor>, n: Option<Neighbor>| {
        if let Some(n) = n.filter(|n| !n.local.is_empty() && !n.device.is_empty()) {
            out.push(n);
        }
    };
    for line in lines {
        if let Some(d) = field(line, "Device ID") {
            push(&mut out, cur.take());
            cur = Some(Neighbor { device: d.to_string(), detailed: true, ..Default::default() });
            continue;
        }
        let Some(n) = cur.as_mut() else { continue };
        if let Some(s) = field(line, "System Name").filter(|s| !s.is_empty()) {
            n.device = s.to_string();
        }
        let t = line.trim();
        if t.starts_with("Platform:") {
            for part in t.split(',') {
                if let Some(p) = field(part, "Platform") {
                    n.platform = p.to_string();
                } else if let Some(c) = field(part, "Capabilities") {
                    n.capabilities = capability_words(c, false);
                }
            }
        } else if t.starts_with("Interface:") {
            for part in t.split(',') {
                if let Some(i) = field(part, "Interface") {
                    n.local = short_name(i);
                } else if let Some(p) = field(part, "Port ID (outgoing port)") {
                    n.port = short_name(p);
                }
            }
        }
    }
    push(&mut out, cur);
    out
}

fn parse_lldp_detail(lines: &[&str]) -> Vec<Neighbor> {
    let mut out = vec![];
    let mut cur: HashMap<&'static str, String> = HashMap::new();
    let flush = |out: &mut Vec<Neighbor>, cur: &mut HashMap<&'static str, String>| {
        let get = |k: &str| cur.get(k).cloned().unwrap_or_default();
        let local = get("local");
        let mut device = get("name");
        if device.is_empty() {
            device = get("chassis");
        }
        let mut port = get("port");
        if mac(&port).is_some() && !get("description").is_empty() {
            port = get("description");
        }
        if !local.is_empty() && !device.is_empty() {
            let caps = capability_words(&if get("enabled").is_empty() { get("caps") } else { get("enabled") }, true);
            out.push(Neighbor {
                local: short_name(&local),
                device,
                port: short_name(&port),
                platform: get("system"),
                capabilities: caps,
                detailed: true,
            });
        }
        cur.clear();
    };
    let keys: &[(&str, &'static str)] = &[
        ("Local Intf", "local"), ("Local Port id", "local"), ("Chassis id", "chassis"), ("Port id", "port"),
        ("Port Description", "description"), ("System Name", "name"), ("System Capabilities", "caps"),
        ("Enabled Capabilities", "enabled"), ("System Description", "system"),
    ];
    let mut want_system = false;
    let mut seen = false;
    for line in lines {
        let t = line.trim();
        if t.starts_with("---") {
            flush(&mut out, &mut cur);
            want_system = false;
            continue;
        }
        if want_system && !t.is_empty() {
            cur.insert("system", t.to_string());
            want_system = false;
            continue;
        }
        for (key, slot) in keys {
            if let Some(v) = field(line, key) {
                if (*slot == "local" || *slot == "chassis") && cur.contains_key(slot) {
                    flush(&mut out, &mut cur);
                }
                if *slot == "system" && v.is_empty() {
                    want_system = true;
                } else if !cur.contains_key(slot) {
                    cur.insert(slot, v.to_string());
                }
                seen = true;
                break;
            }
        }
    }
    if seen {
        flush(&mut out, &mut cur);
    }
    out
}

/// The neighbor tables of `show cdp neighbors` and `show lldp neighbors`.
fn parse_tables(lines: &[&str]) -> Vec<Neighbor> {
    let mut out = vec![];
    let mut inside = false;
    let mut lldp = false;
    let mut pending = String::new();
    for line in lines {
        let t = line.trim();
        let lower = t.to_ascii_lowercase();
        if (lower.starts_with("device id") || lower.starts_with("device-id")) && lower.contains("local") {
            inside = true;
            lldp = !lower.contains("intrfce") && !lower.contains("platform");
            pending.clear();
            continue;
        }
        if !inside {
            continue;
        }
        if t.is_empty() || lower.starts_with("total") || lower.contains("entries displayed") || lower.starts_with("capability codes") {
            inside = !t.is_empty() && !lower.starts_with("total");
            continue;
        }
        let words: Vec<&str> = t.split_whitespace().collect();
        let starts_indented = line.starts_with([' ', '\t']);
        if !starts_indented && words.len() == 1 {
            pending = words[0].to_string();
            continue;
        }
        let (device, rest) = if starts_indented && !pending.is_empty() {
            (std::mem::take(&mut pending), &words[..])
        } else {
            pending.clear();
            match words.split_first() {
                Some((d, r)) => (d.to_string(), r),
                None => continue,
            }
        };
        let Some((local, rest)) = interface_words(rest) else { continue };
        let Some((port, middle)) = interface_words_rev(rest) else { continue };
        let middle: Vec<&str> = middle.iter().copied().skip_while(|w| w.parse::<u32>().is_ok()).collect();
        let caps: Vec<&str> = middle.iter().copied().take_while(|w| w.len() <= 2 || w.contains(',')).collect();
        let platform = middle[caps.len()..].join(" ");
        out.push(Neighbor { local, device, port, platform, capabilities: capability_words(&caps.join(" "), lldp), detailed: false });
    }
    out
}

/// An interface at the start of table words ("Gig 1/0/1" or "Gi1/0/1"),
/// and the words after it.
fn interface_words<'a>(words: &'a [&'a str]) -> Option<(String, &'a [&'a str])> {
    let first = *words.first()?;
    if first.chars().all(|c| c.is_ascii_alphabetic()) {
        let second = *words.get(1)?;
        second.starts_with(|c: char| c.is_ascii_digit()).then(|| (short_name(&format!("{first}{second}")), &words[2..]))
    } else {
        (first.chars().any(|c| c.is_ascii_digit()) && first.starts_with(|c: char| c.is_ascii_alphabetic())).then(|| (short_name(first), &words[1..]))
    }
}

/// An interface at the end of table words, and the words before it.
fn interface_words_rev<'a>(words: &'a [&'a str]) -> Option<(String, &'a [&'a str])> {
    let (last, before) = words.split_last()?;
    if last.starts_with(|c: char| c.is_ascii_digit()) && !last.contains(',') {
        let (prev, rest) = before.split_last()?;
        return prev.chars().all(|c| c.is_ascii_alphabetic()).then(|| (short_name(&format!("{prev}{last}")), rest));
    }
    Some((short_name(last), before))
}

// MAC address and ARP tables

/// A line of `show nve peers`: "nve1  10.0.0.12  Up  CP ...".
fn nve_peer(line: &str) -> Option<Tunnel> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let first = words.first()?.to_ascii_lowercase();
    let digits = first.strip_prefix("nve")?;
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let peer = words[1..].iter().find_map(|w| w.parse::<IpAddr>().ok())?;
    Some(Tunnel { kind: LinkKind::Vxlan, interface: short_name(words[0]), peer })
}

fn mac_entry(line: &str) -> Option<MacEntry> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let macs: Vec<String> = words.iter().filter_map(|w| mac(w)).collect();
    if macs.len() != 1 || words.iter().any(|w| w.parse::<IpAddr>().is_ok()) {
        return None;
    }
    let dynamic = words.iter().any(|w| {
        let w = w.to_ascii_lowercase();
        w == "dynamic" || w.starts_with("secure")
    });
    if !dynamic {
        return None;
    }
    let port = words.iter().rev().find(|w| physical(w))?;
    let vlan = words.iter().find(|w| w.parse::<u16>().is_ok()).map(|v| v.to_string()).unwrap_or_default();
    Some(MacEntry { vlan, mac: macs[0].clone(), port: short_name(port) })
}

fn arp_entry(line: &str) -> Option<ArpEntry> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let ip = words.iter().find_map(|w| w.parse::<IpAddr>().ok())?;
    let hw = words.iter().find_map(|w| mac(w))?;
    if words.iter().any(|w| w.eq_ignore_ascii_case("incomplete") || w.eq_ignore_ascii_case("incmp")) {
        return None;
    }
    let first = words.first()?.to_ascii_lowercase();
    let own = first == "internet" && words.get(2) == Some(&"-");
    let interface = words
        .iter()
        .rev()
        .find(|w| {
            w.starts_with(|c: char| c.is_ascii_alphabetic())
                && mac(w).is_none()
                && w.parse::<IpAddr>().is_err()
                && !matches!(
                    w.to_ascii_lowercase().as_str(),
                    "internet" | "arpa" | "dynamic" | "static" | "alias" | "interface" | "reach" | "stale" | "delay" | "probe" | "icmpv6" | "other" | "static-ip"
                )
        })
        .map(|w| if physical(w) || w.chars().any(|c| c.is_ascii_digit()) { short_name(w) } else { w.to_string() })
        .unwrap_or_default();
    Some(ArpEntry { ip, mac: hw, interface, own })
}

// Device types

/// The device type for what CDP or LLDP says about a neighbor: its
/// platform and its capabilities as words ([`capability_words`]).
pub fn kind_for(platform: &str, capabilities: &str) -> String {
    let p = platform.to_ascii_lowercase();
    let caps: Vec<&str> = capabilities.split(' ').collect();
    let has = |w: &str| caps.contains(&w);
    let any = |words: &[&str]| words.iter().any(|w| p.contains(w));
    let kind = if any(&["asa", "firepower", "fpr", "fortigate", "palo alto"]) {
        "firewall"
    } else if any(&["air-ct", "wlc", "c9800"]) {
        "wlan controller"
    } else if any(&["air-", "access point"]) || has("trans-bridge") || has("access-point") {
        "access point"
    } else if any(&["phone"]) || p.starts_with("cp-") || has("phone") {
        "client"
    } else if any(&["isr", "asr", "csr", "cisco29", "cisco39", "c1111", "c1121", "c8200", "c8300", "c8500"]) {
        "router"
    } else if has("switch") {
        "switch"
    } else if has("router") {
        "router"
    } else if any(&["vmware", "esx", "linux", "windows"]) || has("host") {
        "server"
    } else if has("station") {
        "client"
    } else {
        ""
    };
    kind.into()
}

// Front panels

/// An interface name's type and numbers: "Gi1/0/24" is ("Gi", [1, 0, 24]).
fn port_numbers(name: &str) -> Option<(String, Vec<u32>)> {
    let s = short_name(name);
    let letters: String = s.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    let numbers: Option<Vec<u32>> = s[letters.len()..].split('/').map(|n| n.parse().ok()).collect();
    numbers.filter(|n| !n.is_empty()).map(|n| (letters, n))
}

/// How fast an interface type is, to tell a switch's ports from its
/// uplinks (0 for types that are not front ports).
fn speed_rank(letters: &str) -> u8 {
    match letters {
        "Fa" => 1,
        "Gi" => 2,
        "Tw" | "Fi" => 3,
        "Te" | "Eth" => 4,
        "Twe" => 5,
        "Fo" => 6,
        "Hu" => 7,
        _ => 0,
    }
}

/// The smallest usual size that holds `n`, else `n`.
fn round_up(n: u32, sizes: &[u32]) -> u32 {
    sizes.iter().copied().find(|s| *s >= n).unwrap_or(n)
}

/// A switch's front from the names of its interfaces that are known, and
/// the socket of each: the slowest type on the main board (a middle
/// number 0, or none) are its ports, copper up to multigigabit, the
/// others (and those on a module) its uplinks. Each stack member or
/// module gets as many sockets as the highest port number of any of
/// them, rounded up to a usual size (8, 12, 16, 24, 48 ports; 2, 4, 8
/// uplinks). None without any port on the main board.
pub fn front_panel(names: &[String]) -> Option<(PatchPanel, HashMap<String, u32>)> {
    let ports: Vec<(String, String, Vec<u32>)> = names
        .iter()
        .filter_map(|n| port_numbers(n).map(|(l, num)| (short_name(n), l, num)))
        .filter(|(_, l, _)| speed_rank(l) > 0)
        .collect();
    let on_module = |num: &Vec<u32>| num.len() == 3 && num[1] != 0;
    let slowest = ports.iter().filter(|(_, _, num)| !on_module(num)).map(|(_, l, _)| speed_rank(l)).min()?;
    let (main, uplinks): (Vec<_>, Vec<_>) = ports.iter().partition(|(_, l, num)| !on_module(num) && speed_rank(l) == slowest);
    let mut sockets: HashMap<String, u32> = HashMap::new();
    let mut place = |list: &[&(String, String, Vec<u32>)], sizes: &[u32], start: u32| -> u32 {
        let mut groups: Vec<Vec<u32>> = list.iter().map(|(_, _, num)| num[..num.len() - 1].to_vec()).collect();
        groups.sort();
        groups.dedup();
        let size = round_up(list.iter().filter_map(|(_, _, num)| num.last().copied()).max().unwrap_or(0), sizes);
        let mut offset = start;
        for g in groups {
            for (name, _, num) in list.iter().filter(|(_, _, num)| num[..num.len() - 1] == g[..]) {
                if let Some(last) = num.last().filter(|l| **l > 0) {
                    sockets.entry(name.clone()).or_insert(offset + last);
                }
            }
            offset += size;
        }
        offset - start
    };
    let count = place(&main, &[8, 12, 16, 24, 48], 0).min(PANEL_MAX_PORTS);
    let up = place(&uplinks, &[2, 4, 8], count).min(MAX_UPLINKS);
    sockets.retain(|_, n| *n <= count + up);
    let connector = if slowest <= 3 { Connector::Rj45 } else { Connector::Sfp };
    (count > 0).then_some((PatchPanel { ports: count, connector, uplinks: up }, sockets))
}

// The diagram

struct Node {
    dev: Id,
    ports: HashMap<String, Endpoint>,
}

/// The diagram for all `captures`: nothing placed yet (in a grid), to be
/// laid out. Texts in `lang`.
pub fn diagram(captures: &[Capture], lang: Language) -> Diagram {
    let mut captures: Vec<Capture> = captures.to_vec();
    merge_same_hosts(&mut captures);
    let mut doc = Diagram::default();
    let mut nodes: Vec<Node> = vec![];
    let mut by_key: HashMap<String, usize> = HashMap::new();
    let mut slot = 0usize;
    let mut cap_of: HashMap<usize, usize> = HashMap::new();
    let mut add = |doc: &mut Diagram, nodes: &mut Vec<Node>, name: &str, kind: &str| -> usize {
        let r = Rect { x: (slot % 6) as f64 * 200.0, y: (slot / 6) as f64 * 140.0, w: 120.0, h: 60.0 };
        slot += 1;
        let color = crate::editor::kind_color(kind).unwrap_or("#dbeafe");
        let dev = doc.add_device(name, kind, r, color);
        nodes.push(Node { dev, ports: HashMap::new() });
        nodes.len() - 1
    };

    let seen_as: HashMap<String, String> = captures
        .iter()
        .flat_map(|c| &c.neighbors)
        .filter_map(|n| {
            let k = kind_for(&n.platform, &n.capabilities);
            (!k.is_empty()).then(|| (name_key(&n.device), k))
        })
        .collect();
    for c in &captures {
        let key = name_key(&c.hostname);
        let kind = if !c.kind.is_empty() {
            c.kind.clone()
        } else if let Some(k) = seen_as.get(&key) {
            k.clone()
        } else if !c.macs.is_empty() || c.neighbors.iter().any(|n| n.local.starts_with("Eth") || n.local.matches('/').count() == 2) {
            "switch".into()
        } else if !c.arp.is_empty() {
            "router".into()
        } else {
            String::new()
        };
        let i = add(&mut doc, &mut nodes, &display_name(&c.hostname), &kind);
        by_key.insert(key, i);
        cap_of.insert(i, captures.iter().position(|o| std::ptr::eq(o, c)).unwrap_or(0));
    }
    let find = |by_key: &HashMap<String, usize>, name: &str, cut: bool| -> Option<usize> {
        let key = name_key(name);
        if let Some(i) = by_key.get(&key) {
            return Some(*i);
        }
        if !cut || key.len() < 8 {
            return None;
        }
        let mut hits = by_key.iter().filter(|(k, _)| k.starts_with(&key));
        let first = hits.next().map(|(_, i)| *i);
        if hits.next().is_some() { None } else { first }
    };

    let mut links: Vec<(usize, String, usize, String, LinkKind, String)> = vec![];
    let mut linked: HashSet<(usize, String)> = HashSet::new();
    let mut paired: HashSet<(usize, usize)> = HashSet::new();
    let iface = |ci: usize, port: &str| -> Option<&Interface> {
        let c = captures.get(ci)?;
        c.interfaces.iter().find(|i| i.name == port)
    };
    for (ci, c) in captures.iter().enumerate() {
        let me = by_key[&name_key(&c.hostname)];
        let mut neighbors: Vec<&Neighbor> = c.neighbors.iter().collect();
        neighbors.sort_by_key(|n| !n.detailed);
        let mut done: HashSet<(String, String)> = HashSet::new();
        for n in neighbors {
            let other = match find(&by_key, &n.device, !n.detailed) {
                Some(i) => i,
                None => {
                    let i = add(&mut doc, &mut nodes, &display_name(&n.device), &kind_for(&n.platform, &n.capabilities));
                    by_key.insert(name_key(&n.device), i);
                    i
                }
            };
            if other == me || !done.insert((n.local.clone(), name_key(&n.device))) {
                continue;
            }
            let here = (me, n.local.clone());
            let there = (other, n.port.clone());
            let dup = links.iter().any(|(a, pa, b, pb, ..)| {
                (*a, pa) == (here.0, &here.1) && *b == other || (*b, pb) == (here.0, &here.1) && *a == other
                    || !n.port.is_empty() && ((*a, pa) == (there.0, &there.1) && *b == me || (*b, pb) == (there.0, &there.1) && *a == me)
            });
            if dup {
                continue;
            }
            let oc = captures.iter().position(|c| by_key.get(&name_key(&c.hostname)) == Some(&other));
            let (ka, kb) = (iface(ci, &n.local), oc.and_then(|o| iface(o, &n.port)));
            let label = [ka, kb].into_iter().flatten().find_map(|i| i.channel_group).map(|g| format!("Po{g}")).unwrap_or_default();
            let kind = link_kind(ka.map(|i| end_mode(c, i)), kb.zip(oc).map(|(i, o)| end_mode(&captures[o], i)));
            links.push((me, n.local.clone(), other, n.port.clone(), kind, label));
            linked.insert(here);
            linked.insert(there);
            paired.insert((me.min(other), me.max(other)));
        }
    }

    let addresses: Vec<(usize, &Interface, IpAddr, u8)> = captures
        .iter()
        .flat_map(|c| {
            let me = by_key[&name_key(&c.hostname)];
            c.interfaces.iter().flat_map(move |i| i.addresses.iter().map(move |(a, len)| (me, i, *a, *len)))
        })
        .filter(|(_, i, a, len)| !i.name.starts_with("Tu") && if a.is_ipv4() { (30..=31).contains(len) } else { (126..=127).contains(len) })
        .collect();
    for (x, (a, ia, addr_a, len)) in addresses.iter().enumerate() {
        for (b, ib, addr_b, len_b) in &addresses[x + 1..] {
            if a == b || len != len_b || addr_a.is_ipv4() != addr_b.is_ipv4() || network(*addr_a, *len) != network(*addr_b, *len) {
                continue;
            }
            if paired.contains(&((*a).min(*b), (*a).max(*b))) || linked.contains(&(*a, ia.name.clone())) || linked.contains(&(*b, ib.name.clone())) {
                continue;
            }
            links.push((*a, ia.name.clone(), *b, ib.name.clone(), LinkKind::L3, String::new()));
            linked.insert((*a, ia.name.clone()));
            linked.insert((*b, ib.name.clone()));
            paired.insert(((*a).min(*b), (*a).max(*b)));
        }
    }

    let mut ip_of: HashMap<String, IpAddr> = HashMap::new();
    for a in captures.iter().flat_map(|c| &c.arp).filter(|a| !a.own && !matches!(a.ip, IpAddr::V6(v6) if link_local(&v6))) {
        let better = ip_of.get(&a.mac).is_none_or(|old| old.is_ipv6() && a.ip.is_ipv4());
        if better {
            ip_of.insert(a.mac.clone(), a.ip);
        }
    }
    let own_mac: HashMap<String, (usize, String)> = captures
        .iter()
        .flat_map(|c| {
            let me = by_key[&name_key(&c.hostname)];
            c.arp.iter().filter(|a| a.own).map(move |a| (a.mac.clone(), (me, a.interface.clone())))
        })
        .collect();
    let mut hosts: Vec<(usize, String, Vec<String>)> = vec![];
    let mut placed: HashSet<String> = HashSet::new();
    for (ci, c) in captures.iter().enumerate() {
        let me = by_key[&name_key(&c.hostname)];
        let mut ports: Vec<String> = vec![];
        let mut on: HashMap<String, Vec<String>> = HashMap::new();
        for m in &c.macs {
            let trunk = iface(ci, &m.port).is_some_and(|i| {
                i.mode == Mode::Trunk || i.channel_group.and_then(|g| iface(ci, &format!("Po{g}"))).is_some_and(|p| p.mode == Mode::Trunk)
            });
            let towards = linked.contains(&(me, m.port.clone()))
                || iface(ci, &m.port).and_then(|i| i.channel_group).is_some_and(|g| linked.iter().any(|(d, p)| *d == me && iface(ci, p).and_then(|i| i.channel_group) == Some(g)));
            if trunk || towards {
                continue;
            }
            let list = on.entry(m.port.clone()).or_default();
            if !list.contains(&m.mac) {
                if list.is_empty() {
                    ports.push(m.port.clone());
                }
                list.push(m.mac.clone());
            }
        }
        for port in ports {
            let mut macs = on.remove(&port).unwrap_or_default();
            macs.retain(|m| {
                let Some((dev, their)) = own_mac.get(m) else { return true };
                if *dev != me && !paired.contains(&((*dev).min(me), (*dev).max(me))) && !linked.contains(&(*dev, their.clone())) {
                    let oc = captures.iter().position(|c| by_key.get(&name_key(&c.hostname)) == Some(dev));
                    let kind = link_kind(iface(ci, &port).map(|i| end_mode(c, i)), oc.and_then(|o| iface(o, their).map(|i| end_mode(&captures[o], i))));
                    links.push((me, port.clone(), *dev, their.clone(), kind, String::new()));
                    linked.insert((me, port.clone()));
                    linked.insert((*dev, their.clone()));
                    paired.insert(((*dev).min(me), (*dev).max(me)));
                }
                false
            });
            macs.retain(|m| placed.insert(m.clone()));
            if !macs.is_empty() && !linked.contains(&(me, port.clone())) {
                hosts.push((me, port, macs));
            }
        }
    }

    let hosts_layer = if hosts.is_empty() {
        None
    } else {
        let home = doc.active_layer;
        let l = doc.add_layer(lang.text("cisco.hostsLayer"));
        doc.active_layer = home;
        Some(l)
    };
    let port_of = |doc: &mut Diagram, nodes: &mut Vec<Node>, node: usize, name: &str, side: Side| -> Option<Endpoint> {
        if !name.is_empty()
            && let Some(ep) = nodes[node].ports.get(name)
        {
            return Some(*ep);
        }
        let ep = doc.add_port(nodes[node].dev, side, 0.5)?;
        if let Some(p) = doc.device_mut(nodes[node].dev).and_then(|d| d.ports.iter_mut().find(|p| p.id == ep.port)) {
            p.name = name.to_string();
        }
        if !name.is_empty() {
            nodes[node].ports.insert(name.to_string(), ep);
        }
        Some(ep)
    };
    for (a, pa, b, pb, kind, label) in &links {
        let (Some(ea), Some(eb)) = (port_of(&mut doc, &mut nodes, *a, pa, Side::Right), port_of(&mut doc, &mut nodes, *b, pb, Side::Left)) else { continue };
        let style = LinkStyle { kind: *kind, ..Default::default() };
        let id = doc.add_link(ea, eb, style);
        if let Some(l) = doc.link_mut(id) {
            l.label = label.clone();
        }
    }
    for (sw, port, macs) in hosts {
        let Some(layer) = hosts_layer else { break };
        let group: Vec<String> = if macs.len() > MAX_HOSTS_PER_PORT {
            vec![lang.format("cisco.manyHosts", &[("count", &macs.len().to_string())])]
        } else {
            macs.iter().map(|m| ip_of.get(m).map_or_else(|| cisco_mac(m), |ip| ip.to_string())).collect()
        };
        let Some(ep) = port_of(&mut doc, &mut nodes, sw, &port, Side::Bottom) else { continue };
        for name in group {
            let kind = if macs.len() > MAX_HOSTS_PER_PORT { "" } else { "client" };
            let h = add(&mut doc, &mut nodes, &name, kind);
            if let Some(d) = doc.device_mut(nodes[h].dev) {
                d.layer = layer;
            }
            let Some(eh) = port_of(&mut doc, &mut nodes, h, "", Side::Top) else { continue };
            let id = doc.add_link(ep, eh, LinkStyle::default());
            if let Some(l) = doc.link_mut(id) {
                l.layer = layer;
            }
        }
    }
    let mut owners: HashMap<IpAddr, Option<usize>> = HashMap::new();
    for c in &captures {
        let me = by_key[&name_key(&c.hostname)];
        for (a, _) in c.interfaces.iter().flat_map(|i| &i.addresses) {
            let e = owners.entry(*a).or_insert(Some(me));
            if *e != Some(me) {
                *e = None;
            }
        }
    }
    let mut tunnels: Vec<(usize, String, usize, String, LinkKind)> = vec![];
    for c in &captures {
        let me = by_key[&name_key(&c.hostname)];
        let mine: HashSet<IpAddr> = c.interfaces.iter().flat_map(|i| &i.addresses).map(|(a, _)| *a).collect();
        for t in &c.tunnels {
            let other = match owners.get(&t.peer) {
                Some(Some(o)) => *o,
                Some(None) => continue,
                None => {
                    let key = name_key(&t.peer.to_string());
                    match by_key.get(&key) {
                        Some(o) => *o,
                        None => {
                            let o = add(&mut doc, &mut nodes, &t.peer.to_string(), "");
                            by_key.insert(key, o);
                            o
                        }
                    }
                }
            };
            let drawn = tunnels.iter().any(|(a, pa, b, pb, k)| {
                *k == t.kind && ((*a, *b, pa) == (me, other, &t.interface) || (*a, *b) == (other, me) && (pb.is_empty() || *pb == t.interface))
            });
            if other == me || drawn {
                continue;
            }
            let back = captures
                .iter()
                .find(|o| by_key.get(&name_key(&o.hostname)) == Some(&other))
                .and_then(|o| o.tunnels.iter().find(|b| b.kind == t.kind && mine.contains(&b.peer)))
                .map(|b| b.interface.clone())
                .unwrap_or_default();
            tunnels.push((me, t.interface.clone(), other, back, t.kind));
        }
    }
    if !tunnels.is_empty() {
        let home = doc.active_layer;
        let layer = doc.add_layer(lang.text("cisco.tunnelsLayer"));
        doc.active_layer = home;
        for (a, pa, b, pb, kind) in &tunnels {
            let (Some(ea), Some(eb)) = (port_of(&mut doc, &mut nodes, *a, pa, Side::Right), port_of(&mut doc, &mut nodes, *b, pb, Side::Left)) else { continue };
            let id = doc.add_link(ea, eb, LinkStyle { kind: *kind, ..Default::default() });
            if let Some(l) = doc.link_mut(id) {
                l.layer = layer;
                if *kind == LinkKind::L3 {
                    l.label = "GRE".into();
                }
            }
        }
    }
    for (i, node) in nodes.iter().enumerate() {
        let Some(d) = doc.device(node.dev).filter(|d| d.kind == "switch") else { continue };
        let mut names: Vec<String> = d.ports.iter().map(|p| p.name.clone()).filter(|n| !n.is_empty()).collect();
        if let Some(c) = cap_of.get(&i).and_then(|c| captures.get(*c)) {
            names.extend(c.interfaces.iter().map(|i| i.name.clone()));
        }
        let Some((panel, sockets)) = front_panel(&names) else { continue };
        let Some(d) = doc.device_mut(node.dev) else { continue };
        d.panel = Some(panel);
        d.fit_panel();
        for p in d.ports.iter_mut() {
            if let Some(n) = sockets.get(&p.name) {
                p.socket = *n;
            }
        }
    }
    let (mut x, mut y, mut row) = (0.0, 0.0, 0.0_f64);
    for (i, d) in doc.devices.iter_mut().enumerate() {
        if i > 0 && i % 6 == 0 {
            (x, y, row) = (0.0, y + row + 80.0, 0.0);
        }
        (d.x, d.y) = (x, y);
        x += d.w + 80.0;
        row = row.max(d.h);
    }
    doc
}

fn merge_same_hosts(captures: &mut Vec<Capture>) {
    let mut out: Vec<Capture> = vec![];
    for c in captures.drain(..) {
        match out.iter_mut().find(|o| same_name(&o.hostname, &c.hostname)) {
            Some(o) => merge(o, c),
            None => out.push(c),
        }
    }
    *captures = out;
}

fn network(a: IpAddr, len: u8) -> u128 {
    let (bits, width) = match a {
        IpAddr::V4(v4) => (u32::from(v4) as u128, 32),
        IpAddr::V6(v6) => (u128::from(v6), 128),
    };
    let len = (len as u32).min(width);
    if len == 0 { 0 } else { bits >> (width - len) }
}

fn link_local(a: &Ipv6Addr) -> bool {
    a.segments()[0] & 0xffc0 == 0xfe80
}

/// How an interface of `c` carries traffic: its mode, else its port
/// channel's; and whether it has routed subinterfaces.
fn end_mode(c: &Capture, i: &Interface) -> (Mode, bool) {
    let channel = i.channel_group.and_then(|g| c.interfaces.iter().find(|p| p.name == format!("Po{g}")));
    let mode = if i.mode == Mode::Unknown { channel.map_or(Mode::Unknown, |p| p.mode) } else { i.mode };
    (mode, i.subinterfaces)
}

/// The line type between two ends ([`end_mode`]; either may be unknown).
fn link_kind(a: Option<(Mode, bool)>, b: Option<(Mode, bool)>) -> LinkKind {
    let ends: Vec<(Mode, bool)> = [a, b].into_iter().flatten().collect();
    if ends.iter().any(|e| e.1) {
        LinkKind::L3Sub
    } else if ends.iter().any(|e| e.0 == Mode::Trunk) {
        LinkKind::Trunk
    } else if !ends.is_empty() && ends.iter().all(|e| e.0 == Mode::Routed) {
        LinkKind::L3
    } else if ends.iter().any(|e| e.0 == Mode::Access) {
        LinkKind::L2
    } else {
        LinkKind::Plain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: &[(&str, &str)] = &[
        ("core1-running-config.txt", include_str!("../tests/cisco/core1-running-config.txt")),
        ("core1-show.txt", include_str!("../tests/cisco/core1-show.txt")),
        ("session-access1.log", include_str!("../tests/cisco/session-access1.log")),
        ("rtr1.txt", include_str!("../tests/cisco/rtr1.txt")),
        ("rtr2.cfg", include_str!("../tests/cisco/rtr2.cfg")),
        ("fw1.txt", include_str!("../tests/cisco/fw1.txt")),
    ];

    fn all() -> Vec<Capture> {
        FILES.iter().flat_map(|(name, text)| parse(name, text)).collect()
    }

    fn device<'a>(doc: &'a Diagram, name: &str) -> &'a crate::model::Device {
        doc.devices.iter().find(|d| d.name == name).unwrap_or_else(|| panic!("no device {name}"))
    }

    fn link_between(doc: &Diagram, a: &str, pa: &str, b: &str, pb: &str) -> Option<LinkKind> {
        let end = |ep: &Endpoint| {
            let d = doc.devices.iter().find(|d| d.id == ep.device)?;
            let p = d.ports.iter().find(|p| p.id == ep.port)?;
            Some((d.name.clone(), p.name.clone()))
        };
        let want = [(a.to_string(), pa.to_string()), (b.to_string(), pb.to_string())];
        doc.links.iter().find_map(|l| {
            let got = [end(&l.from)?, end(&l.to)?];
            (got == want || got == [want[1].clone(), want[0].clone()]).then_some(l.style.kind)
        })
    }

    #[test]
    fn names_and_addresses_read_in_every_spelling() {
        assert_eq!(short_name("GigabitEthernet1/0/1"), "Gi1/0/1");
        assert_eq!(short_name("Gig 1/0/1"), "Gi1/0/1");
        assert_eq!(short_name("TenGigabitEthernet1/1/1"), "Te1/1/1");
        assert_eq!(short_name("TwentyFiveGigE1/0/1"), "Twe1/0/1");
        assert_eq!(short_name("Ethernet1/49"), "Eth1/49");
        assert_eq!(short_name("Port-channel10"), "Po10");
        assert_eq!(short_name("Port 1"), "Port1");
        assert_eq!(name_key("core1.corp.example"), "core1");
        assert_eq!(name_key("leaf1(FDO1234X)"), "leaf1");
        assert_eq!(mac("00:50:56:00:00:51").as_deref(), Some("005056000051"));
        assert_eq!(cisco_mac("005056000051"), "0050.5600.0051");
        assert_eq!(prompt("access1#show cdp neighbors detail"), Some(("access1".into(), "show cdp neighbors detail")));
        assert_eq!(prompt("sw1(config-if)#"), Some(("sw1".into(), "")));
        assert_eq!(prompt(" description link#2"), None);
        assert_eq!(prompt("http://example.com#top"), None);
    }

    #[test]
    fn captures_are_read_by_their_contents() {
        let caps = all();
        let names: Vec<&str> = caps.iter().map(|c| c.hostname.as_str()).collect();
        assert_eq!(names, ["core1", "core1", "access1", "rtr1", "rtr2", "fw1"]);
        let access = &caps[2];
        assert_eq!(access.kind, "switch");
        assert_eq!(access.neighbors.iter().filter(|n| n.detailed).count(), 4);
        assert_eq!(access.neighbors.iter().filter(|n| !n.detailed).count(), 1);
        assert_eq!(access.macs.len(), 11);
        let rtr1 = &caps[3];
        assert_eq!(rtr1.neighbors[0], Neighbor {
            local: "Gi0/0/0".into(), device: "core1.corp.example".into(), port: "Gi1/0/24".into(), platform: "C9300-48P".into(),
            capabilities: "router switch".into(), detailed: false,
        });
        assert_eq!(rtr1.kind, "router");
        assert_eq!(caps[5].kind, "firewall");
        assert!(caps[4].arp.iter().any(|a| a.own && a.interface == "Gi0/0"));
        assert_eq!(caps[1].arp.len(), 7);
        assert!(parse("notes.txt", "just some notes\nnothing here").is_empty());
    }

    #[test]
    fn a_network_is_drawn_from_its_devices_outputs() {
        let doc = diagram(&all(), Language::English);
        let kinds: Vec<(&str, &str)> = doc.devices.iter().map(|d| (d.name.as_str(), d.kind.as_str())).collect();
        for want in [("core1", "switch"), ("access1", "switch"), ("rtr1", "router"), ("rtr2", "router"), ("fw1", "firewall"),
                     ("AP-floor1", "access point"), ("SEP001122334455", "client"), ("10.10.0.51", "client"), ("0050.5600.0052", "client"), ("6 hosts", "")] {
            assert!(kinds.contains(&want), "{want:?} in {kinds:?}");
        }
        assert_eq!(doc.devices.len(), 10);
        assert_eq!(link_between(&doc, "access1", "Gi1/0/49", "core1", "Gi1/0/1"), Some(LinkKind::Trunk));
        assert_eq!(link_between(&doc, "access1", "Gi1/0/50", "core1", "Gi1/0/2"), Some(LinkKind::Trunk));
        assert_eq!(link_between(&doc, "access1", "Gi1/0/10", "AP-floor1", "Gi0"), Some(LinkKind::Trunk));
        assert_eq!(link_between(&doc, "access1", "Gi1/0/5", "SEP001122334455", "Port1"), Some(LinkKind::L2));
        assert_eq!(link_between(&doc, "rtr1", "Gi0/0/0", "core1", "Gi1/0/24"), Some(LinkKind::L3));
        assert_eq!(link_between(&doc, "rtr1", "Gi0/0/1", "fw1", "Gi0/1"), Some(LinkKind::L3));
        assert_eq!(link_between(&doc, "core1", "Gi1/0/47", "rtr2", "Gi0/0"), Some(LinkKind::L2));
        assert_eq!(doc.links.len(), 7 + 3);
        let po: Vec<&str> = doc.links.iter().filter(|l| l.label == "Po1").map(|l| l.label.as_str()).collect();
        assert_eq!(po.len(), 2);
        let hosts = doc.layers.iter().find(|l| l.name == "Hosts").expect("hosts layer").id;
        assert_eq!(device(&doc, "10.10.0.51").layer, hosts);
        assert_eq!(doc.devices.iter().filter(|d| d.layer == hosts).count(), 3);
        assert_eq!(doc.links.iter().filter(|l| l.layer == hosts).count(), 3);
        let socket = |dev: &str, port: &str| device(&doc, dev).ports.iter().find(|p| p.name == port).map(|p| p.socket);
        assert_eq!(device(&doc, "access1").panel, Some(PatchPanel { ports: 50, connector: Connector::Rj45, uplinks: 0 }));
        assert_eq!((socket("access1", "Gi1/0/11"), socket("access1", "Gi1/0/49")), (Some(11), Some(49)));
        assert_eq!(device(&doc, "core1").panel.map(|p| p.ports), Some(48));
        assert_eq!(socket("core1", "Gi1/0/24"), Some(24));
        assert!(device(&doc, "rtr1").panel.is_none());
        assert!(device(&doc, "access1").ports.iter().all(|p| p.socket > 0));
    }

    #[test]
    fn switch_fronts_tell_ports_from_uplinks() {
        let names = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (panel, sockets) = front_panel(&names(&["Gi1/0/3", "Gi1/0/20", "Te1/1/2", "Gi2/0/5", "Vlan10", "Po1"])).unwrap();
        assert_eq!(panel, PatchPanel { ports: 48, connector: Connector::Rj45, uplinks: 2 });
        assert_eq!((sockets["Gi1/0/3"], sockets["Gi2/0/5"], sockets["Te1/1/2"]), (3, 29, 50));
        assert!(!sockets.contains_key("Po1"));
        let (panel, sockets) = front_panel(&names(&["Fa0/1", "Fa0/24", "Gi0/1", "Gi0/2"])).unwrap();
        assert_eq!(panel, PatchPanel { ports: 24, connector: Connector::Rj45, uplinks: 2 });
        assert_eq!((sockets["Fa0/24"], sockets["Gi0/2"]), (24, 26));
        let (panel, _) = front_panel(&names(&["Eth1/1", "Eth1/49"])).unwrap();
        assert_eq!((panel.ports, panel.connector, panel.uplinks), (49, Connector::Sfp, 0));
        assert!(front_panel(&names(&["Te1/1/1"])).is_none());
    }

    #[test]
    fn nx_os_and_lldp_details_read_too() {
        let text = "leaf1# show lldp neighbors detail\nChassis id: 0050.7966.6800\nPort id: Ethernet1/1\nLocal Port id: Eth1/49\n\
Port Description: Ethernet1/1\nSystem Name: spine1.dc.example\nSystem Description: Cisco Nexus Operating System (NX-OS) Software\n\
Time remaining: 97 seconds\nSystem Capabilities: B, R\nEnabled Capabilities: B, R\nManagement Address: 10.1.1.1\n\
Chassis id: 0050.7966.6900\nPort id: 0050.7966.6901\nLocal Port id: Eth1/10\nPort Description: vmnic0\nSystem Name: esx01\n\
System Description: VMware ESXi\nEnabled Capabilities: S\n\nleaf1# show cdp neighbors\n\
Device-ID          Local Intrfce  Hldtme Capability  Platform      Port ID\nspine2(FDO123)     Eth1/50        170    R S I s   N9K-C9336C-FX Eth1/1\n";
        let caps = parse("leaf1.txt", text);
        assert_eq!(caps.len(), 1);
        let n = &caps[0].neighbors;
        assert_eq!(n.len(), 3);
        assert_eq!((n[0].local.as_str(), n[0].device.as_str(), n[0].port.as_str(), n[0].capabilities.as_str()), ("Eth1/49", "spine1.dc.example", "Eth1/1", "switch router"));
        assert_eq!((n[1].port.as_str(), kind_for(&n[1].platform, &n[1].capabilities).as_str()), ("vmnic0", "server"));
        assert_eq!((n[2].device.as_str(), n[2].local.as_str(), n[2].port.as_str()), ("spine2(FDO123)", "Eth1/50", "Eth1/1"));
        let doc = diagram(&caps, Language::English);
        let names: Vec<&str> = doc.devices.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["leaf1", "spine1", "esx01", "spine2"]);
        assert_eq!(doc.devices[0].kind, "switch");
    }

    #[test]
    fn ipv6_links_and_neighbors() {
        let text = "r1# show running-config\nhostname r1\ninterface GigabitEthernet0/0/0\n ipv6 address FE80::1 link-local\n ipv6 address 2001:DB8:0:1::/127\n\
interface GigabitEthernet0/0/1\n ipv6 address 2001:DB8:AA::1/64\n\
r2# show running-config\nhostname r2\ninterface GigabitEthernet0/0\n ipv6 address 2001:db8:0:1::1/127\n\
interface GigabitEthernet0/1\n ipv6 address 2001:db8:aa::2/64\n\
sw1# show mac address-table\n  10    0050.5600.0061    DYNAMIC     Gi1/0/5\n  10    0050.5600.0062    DYNAMIC     Gi1/0/6\n  10    0050.5600.0063    DYNAMIC     Gi1/0/7\n\
sw1# show ipv6 neighbors\nIPv6 Address                              Age Link-layer Addr State Interface\n\
FE80::250:56FF:FE00:61                      0 0050.5600.0061  STALE Vl10\n2001:DB8:10::61                             0 0050.5600.0061  REACH Vl10\n\
2001:DB8:10::62                             0 0050.5600.0062  INCMP Vl10\n\
sw1# show ip arp\nInternet  10.10.0.62              3   0050.5600.0062  ARPA   Vlan10\n\
sw2# show ipv6 neighbor\nAddress         Age       MAC Address     Pref Source     Interface\n2001:db8:10::63\n    00:01:23  0050.5600.0063  50   icmpv6     Vlan10\n";
        let caps = parse("v6.txt", text);
        assert_eq!(caps.len(), 4);
        assert_eq!(caps[0].interfaces[0].addresses, [("2001:db8:0:1::".parse().unwrap(), 127)]);
        assert_eq!(caps[0].interfaces[0].mode, Mode::Routed);
        assert_eq!(caps[2].arp.len(), 3);
        assert_eq!((caps[3].arp[0].ip.to_string().as_str(), caps[3].arp[0].interface.as_str()), ("2001:db8:10::63", "Vl10"));
        assert!(caps[2].macs.len() == 3 && caps[3].macs.is_empty());
        let doc = diagram(&caps, Language::English);
        assert_eq!(doc.links.len(), 1 + 3);
        let names: Vec<&str> = doc.devices.iter().map(|d| d.name.as_str()).collect();
        for host in ["2001:db8:10::61", "10.10.0.62", "2001:db8:10::63"] {
            assert!(names.contains(&host), "{host} in {names:?}");
        }
    }

    #[test]
    fn tunnels_between_their_ends() {
        let text = "r1# show running-config\nhostname r1\ninterface Loopback0\n ip address 10.255.0.1 255.255.255.255\n\
interface Tunnel0\n ip address 172.16.0.1 255.255.255.252\n tunnel source Loopback0\n tunnel destination 10.255.0.2\n\
interface Tunnel1\n ip address 172.16.1.1 255.255.255.252\n tunnel destination 198.51.100.9\n tunnel protection ipsec profile P\n\
r2# show running-config\nhostname r2\ninterface Loopback0\n ip address 10.255.0.2 255.255.255.255\n\
interface Tunnel0\n ip address 172.16.0.2 255.255.255.252\n tunnel destination 10.255.0.1\n\
interface GigabitEthernet0/0\n ip address 192.0.2.50 255.255.255.0\n crypto map CM\n\
crypto map CM 10 ipsec-isakmp\n set peer 203.0.113.1\n match address VPN\n\
fw1# show running-config\n: Saved\nASA Version 9.16(4)\nhostname fw1\ninterface GigabitEthernet0/0\n nameif outside\n ip address 203.0.113.1 255.255.255.0\n\
crypto map OUT 10 set peer 192.0.2.50\ncrypto map OUT interface outside\n\
leaf1# show running-config\nhostname leaf1\nfeature nv overlay\ninterface loopback1\n ip address 10.0.0.11/32\n\
leaf1# show nve peers\nInterface Peer-IP          State LearnType Uptime   Router-Mac\n--------- ---------------  ----- --------- -------- -----------------\n\
nve1      10.0.0.12        Up    CP        01:02:03 5254.0012.3456\n\
leaf2# show running-config\nhostname leaf2\nfeature nv overlay\ninterface loopback1\n ip address 10.0.0.12/32\n\
interface nve1\n source-interface loopback1\n member vni 10010\n  ingress-replication protocol static\n   peer-ip 10.0.0.11\n   peer-ip 239.1.1.1\n";
        let caps = parse("tunnels.txt", text);
        assert_eq!(caps.len(), 5);
        let kinds = |c: &Capture| c.tunnels.iter().map(|t| (t.kind, t.interface.clone(), t.peer.to_string())).collect::<Vec<_>>();
        assert_eq!(kinds(&caps[0]), [(LinkKind::L3, "Tu0".into(), "10.255.0.2".into()), (LinkKind::Ipsec, "Tu1".into(), "198.51.100.9".into())]);
        assert_eq!(kinds(&caps[1]), [(LinkKind::L3, "Tu0".into(), "10.255.0.1".into()), (LinkKind::Ipsec, "Gi0/0".into(), "203.0.113.1".into())]);
        assert_eq!(kinds(&caps[2]), [(LinkKind::Ipsec, "Gi0/0".into(), "192.0.2.50".into())]);
        assert_eq!(kinds(&caps[3]), [(LinkKind::Vxlan, "nve1".into(), "10.0.0.12".into())]);
        assert_eq!(kinds(&caps[4]), [(LinkKind::Vxlan, "nve1".into(), "10.0.0.11".into())]);
        assert!(caps[3].arp.is_empty());
        assert_eq!(caps[0].kind, "router");
        let doc = diagram(&caps, Language::English);
        let tunnels = doc.layers.iter().find(|l| l.name == "Tunnels").map(|l| l.id).expect("a Tunnels layer");
        assert!(doc.links.iter().all(|l| l.layer == tunnels));
        let name = |e: &Endpoint| {
            let d = doc.device(e.device).unwrap();
            let p = d.ports.iter().find(|p| p.id == e.port).map_or("", |p| p.name.as_str());
            format!("{} {p}", d.name)
        };
        let mut got: Vec<(LinkKind, String, String, String)> = doc.links.iter().map(|l| {
            let (a, b) = (name(&l.from), name(&l.to));
            let (a, b) = if a < b { (a, b) } else { (b, a) };
            (l.style.kind, a, b, l.label.clone())
        }).collect();
        got.sort_by(|x, y| x.1.cmp(&y.1));
        assert_eq!(got, [
            (LinkKind::Ipsec, "198.51.100.9 ".into(), "r1 Tu1".into(), String::new()),
            (LinkKind::Ipsec, "fw1 Gi0/0".into(), "r2 Gi0/0".into(), String::new()),
            (LinkKind::Vxlan, "leaf1 nve1".into(), "leaf2 nve1".into(), String::new()),
            (LinkKind::L3, "r1 Tu0".into(), "r2 Tu0".into(), "GRE".into()),
        ]);
    }
}
