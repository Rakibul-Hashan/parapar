//! Finding devices on the local network that do not run Parapar.
//!
//! Three questions that most devices answer without any setup are sent out:
//! mDNS (Apple, Linux, printers, Chromecast), NetBIOS (Windows) and SSDP
//! (routers, televisions). Sending to every address also makes the operating
//! system look up which ones exist, so silent devices are found too. No
//! connection to any device is opened. Replies come from strangers, so parsing
//! never trusts a length.
use crate::net::{local_networks, Network};
use crate::pairing::printable;
use crate::platform::Platform;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

const MDNS: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(224, 0, 0, 251), 5353);
const SSDP: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), 1900);
const NETBIOS_PORT: u16 = 137;
const FIRST_ROUND: Duration = Duration::from_millis(2500);
const SECOND_ROUND: Duration = Duration::from_millis(1200);
/// Larger networks are only searched around this computer's own address.
const MAX_HOSTS: u32 = 1022;
const MAX_DEVICES: usize = 1024;

const SERVICES: [&str; 11] = [
    "_airplay._tcp",
    "_companion-link._tcp",
    "_apple-mobdev2._tcp",
    "_smb._tcp",
    "_rfb._tcp",
    "_ssh._tcp",
    "_workstation._tcp",
    "_googlecast._tcp",
    "_androidtvremote2._tcp",
    "_ipp._tcp",
    "_printer._tcp",
];

/// Sent to other computers, so new kinds go at the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
pub enum DeviceKind {
    WindowsLaptop,
    WindowsPc,
    MacBook,
    Mac,
    Linux,
    Phone,
    Tablet,
    Tv,
    Printer,
    Router,
    Apple,
    #[default]
    Other,
}

impl DeviceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::WindowsLaptop => "Windows laptop",
            Self::WindowsPc => "Windows PC",
            Self::MacBook => "MacBook",
            Self::Mac => "Mac",
            Self::Linux => "Linux",
            Self::Phone => "Phone",
            Self::Tablet => "Tablet",
            Self::Tv => "TV or speaker",
            Self::Printer => "Printer",
            Self::Router => "Router",
            Self::Apple => "Apple device",
            Self::Other => "Unknown device",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub address: Ipv4Addr,
    /// None if the device did not tell.
    pub name: Option<String>,
    pub kind: DeviceKind,
}

/// Everything one device revealed about itself.
#[derive(Debug, Default)]
struct Evidence {
    is_router: bool,
    /// Computer name, and whether the reply came from Samba instead of Windows.
    netbios: Option<(String, bool)>,
    host: Option<String>,
    /// Names given to services, usually chosen by the owner.
    title: Option<String>,
    model: Option<String>,
    services: BTreeSet<&'static str>,
    ssdp: String,
}

/// Searches every local network once. Takes about four seconds.
pub fn scan(platform: &dyn Platform) -> Vec<Found> {
    let networks = local_networks();
    let own: Vec<Ipv4Addr> = networks.iter().map(|network| network.address).collect();
    let mut found: BTreeMap<Ipv4Addr, Evidence> = BTreeMap::new();
    let gateway = platform.gateway();
    std::thread::scope(|scope| {
        let searches: Vec<_> = networks
            .iter()
            .filter(|network| is_local(network.address))
            .map(|network| scope.spawn(|| search(network, platform)))
            .collect();
        for search in searches {
            found.extend(search.join().unwrap_or_default());
        }
    });
    if let Some(evidence) = gateway.and_then(|gateway| found.get_mut(&gateway)) {
        evidence.is_router = true;
    }
    found
        .into_iter()
        .filter(|(address, _)| !own.contains(address))
        .map(|(address, evidence)| evidence.describe(address))
        .collect()
}

fn is_local(address: Ipv4Addr) -> bool {
    address.is_private() || address.is_link_local()
}

fn search(network: &Network, platform: &dyn Platform) -> BTreeMap<Ipv4Addr, Evidence> {
    let mut found = BTreeMap::new();
    let Ok(socket) = UdpSocket::bind((network.address, 0)) else { return found };
    // Without this, multicast leaves through the default network only.
    let _ = socket2::SockRef::from(&socket).set_multicast_if_v4(&network.address);
    let _ = socket.set_read_timeout(Some(Duration::from_millis(50)));

    let services: Vec<String> = SERVICES.iter().map(|service| format!("{service}.local")).collect();
    let service_question = mdns_question(&services);
    let _ = socket.send_to(&service_question, MDNS);
    let _ = socket.send_to(&ssdp_question(), SSDP);
    for (i, host) in hosts(network).enumerate() {
        let _ = socket.send_to(&NETBIOS_QUESTION, (host, NETBIOS_PORT));
        if i % 16 == 15 {
            // Spread out, because routers drop bursts of address lookups.
            collect(&socket, network, Duration::from_millis(5), &mut found);
        }
    }
    // Multicast is often lost on Wi-Fi, so ask twice.
    let _ = socket.send_to(&service_question, MDNS);
    collect(&socket, network, FIRST_ROUND, &mut found);

    for address in platform.neighbours() {
        if network.contains(address) && found.len() < MAX_DEVICES {
            found.entry(address).or_default();
        }
    }
    let nameless: Vec<String> = found
        .iter()
        .filter(|(_, evidence)| evidence.name().is_none())
        .map(|(address, _)| reverse_name(*address))
        .collect();
    if !nameless.is_empty() {
        for names in nameless.chunks(20) {
            let _ = socket.send_to(&mdns_question(names), MDNS);
        }
        collect(&socket, network, SECOND_ROUND, &mut found);
    }
    found
}

fn hosts(network: &Network) -> impl Iterator<Item = Ipv4Addr> {
    let address = u32::from(network.address);
    let mut mask = u32::from(network.mask);
    if !mask > MAX_HOSTS + 1 {
        mask = 0xFFFF_FF00;
    }
    let first = address & mask;
    // Leaves out the network and broadcast addresses.
    (first.saturating_add(1)..(first | !mask)).filter(move |host| *host != address).map(Ipv4Addr::from)
}

/// Reads replies for `time`.
fn collect(socket: &UdpSocket, network: &Network, time: Duration, found: &mut BTreeMap<Ipv4Addr, Evidence>) {
    let end = Instant::now() + time;
    let mut buffer = [0u8; 9000];
    loop {
        // An error is a timeout, or Windows reporting that a port was closed.
        if let Ok((length, from)) = socket.recv_from(&mut buffer) {
            let IpAddr::V4(address) = from.ip() else { continue };
            let is_known = found.contains_key(&address);
            if network.contains(address) && (is_known || found.len() < MAX_DEVICES) {
                found.entry(address).or_default().add(from.port(), &buffer[..length]);
            }
        }
        if Instant::now() >= end {
            return;
        }
    }
}

impl Evidence {
    fn add(&mut self, port: u16, packet: &[u8]) {
        if packet.starts_with(b"HTTP/1.1 200") {
            if self.ssdp.len() < 4096 {
                self.ssdp.push_str(&String::from_utf8_lossy(&packet[..packet.len().min(1024)]).to_ascii_lowercase());
            }
        } else if port == NETBIOS_PORT {
            self.netbios = parse_netbios(packet).or(self.netbios.take());
        } else {
            for record in parse_dns(packet).unwrap_or_default() {
                self.add_record(record);
            }
        }
    }

    fn add_record(&mut self, record: Record) {
        let owner = record.name.to_ascii_lowercase();
        match record.data {
            Data::Pointer(target) => {
                if owner.ends_with(".in-addr.arpa") {
                    self.host = local_host(&target).or(self.host.take());
                } else if let Some(service) = SERVICES.iter().find(|service| owner.starts_with(**service)) {
                    self.services.insert(service);
                    // Phones and Macs use a random code as the name of some services.
                    let is_named = ["_airplay._tcp", "_smb._tcp", "_rfb._tcp", "_ipp._tcp", "_printer._tcp"];
                    if is_named.contains(service) {
                        self.title = self.title.take().or_else(|| instance(&target, service));
                    }
                }
            }
            Data::Text(texts) => {
                for text in texts {
                    let Some((key, value)) = text.split_once('=') else { continue };
                    match key.to_ascii_lowercase().as_str() {
                        "model" | "rpmd" => self.model = clean(value),
                        "fn" if owner.contains("_googlecast._tcp") => self.title = clean(value),
                        _ => {}
                    }
                }
            }
            Data::Address => self.host = local_host(&record.name).or(self.host.take()),
        }
    }

    fn name(&self) -> Option<&str> {
        let netbios = self.netbios.as_ref().map(|(name, _)| name);
        self.title.as_ref().or(self.host.as_ref()).or(netbios).map(String::as_str)
    }

    fn describe(&self, address: Ipv4Addr) -> Found {
        Found { address, name: self.name().map(str::to_owned), kind: self.kind() }
    }

    fn kind(&self) -> DeviceKind {
        let name = self.name().unwrap_or_default().to_ascii_lowercase();
        let model = self.model.as_deref().unwrap_or_default().to_ascii_lowercase();
        let has = |service: &str| self.services.contains(service);
        let named = |words: &[&str]| words.iter().any(|word| name.contains(word));

        // Newer Macs report a model such as "Mac14,2", which does not say
        // whether it is a MacBook. Its name usually does.
        if model.starts_with("macbook") || named(&["macbook"]) {
            DeviceKind::MacBook
        } else if model.starts_with("iphone") || named(&["iphone"]) {
            DeviceKind::Phone
        } else if model.starts_with("ipad") || named(&["ipad"]) {
            DeviceKind::Tablet
        } else if model.starts_with("appletv") || model.starts_with("audioaccessory") {
            DeviceKind::Tv
        } else if model.starts_with("mac") || model.starts_with("imac") || named(&["imac", "mac-mini", "mac mini"]) {
            DeviceKind::Mac
        } else if self.is_router || self.ssdp.contains("internetgatewaydevice") {
            DeviceKind::Router
        } else if has("_ipp._tcp") || has("_printer._tcp") {
            DeviceKind::Printer
        } else if has("_googlecast._tcp") || has("_androidtvremote2._tcp") || self.ssdp.contains("mediarenderer") {
            DeviceKind::Tv
        } else if name.starts_with("laptop-") {
            DeviceKind::WindowsLaptop
        } else if name.starts_with("desktop-")
            || self.ssdp.contains("microsoft-windows")
            || matches!(self.netbios, Some((_, false)))
        {
            DeviceKind::WindowsPc
        } else if has("_workstation._tcp") || self.netbios.is_some() {
            DeviceKind::Linux
        } else if has("_apple-mobdev2._tcp") || named(&["android", "galaxy", "pixel", "redmi", "oneplus"]) {
            DeviceKind::Phone
        } else if has("_companion-link._tcp") || has("_airplay._tcp") {
            DeviceKind::Apple
        } else {
            DeviceKind::Other
        }
    }
}

fn clean(text: &str) -> Option<String> {
    let text = printable(text.trim());
    (!text.is_empty()).then_some(text)
}

/// "Zeros-MacBook-Air.local" without the ending.
fn local_host(name: &str) -> Option<String> {
    let host = name.trim_end_matches('.').strip_suffix(".local")?;
    // Service names belong to services, not to the device.
    if host.contains("._") { None } else { clean(host) }
}

/// The part that the owner chose in "Living room._airplay._tcp.local".
fn instance(target: &str, service: &str) -> Option<String> {
    let end = target.to_ascii_lowercase().find(&format!(".{service}"))?;
    clean(target.get(..end)?)
}

fn ssdp_question() -> Vec<u8> {
    b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: ssdp:all\r\n\r\n".to_vec()
}

// ----- NetBIOS -----

/// "Node status" for the name "*", which asks for all names (RFC 1002, 4.2.17).
const NETBIOS_QUESTION: [u8; 50] = {
    let mut packet = [0u8; 50];
    packet[0] = b'P';
    packet[5] = 1;
    packet[12] = 32;
    // "*" and fifteen zeros, each half byte written as a letter from A.
    let mut i = 13;
    while i < 45 {
        packet[i] = b'A';
        i += 1;
    }
    packet[13] = b'C';
    packet[14] = b'K';
    packet[47] = 0x21;
    packet[49] = 1;
    packet
};

/// The computer name, and whether Samba sent it.
fn parse_netbios(packet: &[u8]) -> Option<(String, bool)> {
    const NAMES: usize = 57;
    const ENTRY: usize = 18;
    let count = usize::from(*packet.get(NAMES - 1)?);
    let names = packet.get(NAMES..NAMES + count * ENTRY)?;
    let name = names.as_chunks::<ENTRY>().0.iter().find(|entry| {
        let is_group = entry[16] & 0x80 != 0;
        entry[15] == 0 && !is_group
    })?;
    // Samba leaves the hardware address empty.
    let hardware = packet.get(NAMES + names.len()..NAMES + names.len() + 6)?;
    Some((clean(&String::from_utf8_lossy(&name[..15]))?, hardware == [0; 6]))
}

// ----- mDNS -----

const TYPE_A: u16 = 1;
const TYPE_PTR: u16 = 12;
const TYPE_TXT: u16 = 16;

#[derive(Debug, PartialEq)]
struct Record {
    name: String,
    data: Data,
}

#[derive(Debug, PartialEq)]
enum Data {
    Address,
    Pointer(String),
    Text(Vec<String>),
}

fn reverse_name(address: Ipv4Addr) -> String {
    let [a, b, c, d] = address.octets();
    format!("{d}.{c}.{b}.{a}.in-addr.arpa")
}

fn mdns_question(names: &[String]) -> Vec<u8> {
    let mut packet = vec![0u8; 12];
    packet[4..6].copy_from_slice(&(names.len() as u16).to_be_bytes());
    for name in names {
        for label in name.split('.') {
            packet.push(label.len() as u8);
            packet.extend(label.as_bytes());
        }
        packet.push(0);
        packet.extend(TYPE_PTR.to_be_bytes());
        // The top bit asks for a reply to this socket only.
        packet.extend(0x8001u16.to_be_bytes());
    }
    packet
}

/// None if the packet is damaged.
fn parse_dns(packet: &[u8]) -> Option<Vec<Record>> {
    let number = |at: usize| Some(u16::from_be_bytes(packet.get(at..at + 2)?.try_into().ok()?));
    let is_reply = number(2)? & 0x8000 != 0;
    if !is_reply {
        return None;
    }
    let mut at = 12;
    for _ in 0..number(4)? {
        at = read_name(packet, at)?.1 + 4;
    }
    let count = usize::from(number(6)?) + usize::from(number(8)?) + usize::from(number(10)?);
    let mut records = Vec::new();
    for _ in 0..count {
        let (name, start) = read_name(packet, at)?;
        let kind = number(start)?;
        let length = usize::from(number(start + 8)?);
        let content = start + 10;
        at = content + length;
        let bytes = packet.get(content..at)?;
        let data = match kind {
            TYPE_A => Data::Address,
            TYPE_PTR => Data::Pointer(read_name(packet, content)?.0),
            TYPE_TXT => Data::Text(read_texts(bytes)),
            _ => continue,
        };
        records.push(Record { name, data });
    }
    Some(records)
}

/// Returns the name and where it ends.
fn read_name(packet: &[u8], start: usize) -> Option<(String, usize)> {
    let mut labels: Vec<String> = Vec::new();
    let (mut at, mut end) = (start, None);
    // A name has at most 127 labels, which also ends reference loops.
    for _ in 0..128 {
        let length = usize::from(*packet.get(at)?);
        match length {
            0 => return Some((labels.join("."), end.unwrap_or(at + 1))),
            1..=63 => {
                labels.push(String::from_utf8_lossy(packet.get(at + 1..at + 1 + length)?).into_owned());
                at += 1 + length;
            }
            // The rest of the name is a reference to an earlier one.
            192..=255 => {
                end.get_or_insert(at + 2);
                at = (length & 0x3F) << 8 | usize::from(*packet.get(at + 1)?);
            }
            _ => return None,
        }
    }
    None
}

fn read_texts(mut bytes: &[u8]) -> Vec<String> {
    let mut texts = Vec::new();
    while let Some((length, rest)) = bytes.split_first() {
        let Some(text) = rest.get(..usize::from(*length)) else { break };
        texts.push(String::from_utf8_lossy(text).into_owned());
        bytes = &rest[text.len()..];
    }
    texts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(records: &[(&str, u16, Vec<u8>)]) -> Vec<u8> {
        let mut packet = vec![0u8; 12];
        packet[2] = 0x84;
        packet[7] = records.len() as u8;
        for (name, kind, data) in records {
            packet.extend(labels(name));
            packet.extend(kind.to_be_bytes());
            packet.extend([0, 1, 0, 0, 0, 120]);
            packet.extend((data.len() as u16).to_be_bytes());
            packet.extend(data);
        }
        packet
    }

    fn labels(name: &str) -> Vec<u8> {
        let mut bytes: Vec<u8> = name.split('.').flat_map(|l| [&[l.len() as u8], l.as_bytes()].concat()).collect();
        bytes.push(0);
        bytes
    }

    fn text(value: &str) -> Vec<u8> {
        [&[value.len() as u8], value.as_bytes()].concat()
    }

    fn evidence(port: u16, packets: &[Vec<u8>]) -> Evidence {
        let mut evidence = Evidence::default();
        for packet in packets {
            evidence.add(port, packet);
        }
        evidence
    }

    fn netbios(name: &str, hardware: [u8; 6]) -> Vec<u8> {
        let mut packet = vec![0u8; 56];
        packet.push(2);
        for (name, suffix, flags) in [("WORKGROUP", 0, 0x84), (name, 0, 0x04)] {
            packet.extend(format!("{name:<15}").as_bytes());
            packet.extend([suffix, flags, 0]);
        }
        packet.extend(hardware);
        packet
    }

    #[test]
    fn apple_computers_are_told_apart() {
        let airplay = |name: &str, model: &str| {
            let full = format!("{name}._airplay._tcp.local");
            let packet = reply(&[
                ("_airplay._tcp.local", TYPE_PTR, labels(&full)),
                (&full, TYPE_TXT, text(&format!("model={model}"))),
            ]);
            evidence(5353, &[packet])
        };
        let air = airplay("Zero’s MacBook Air", "Mac14,2");
        assert_eq!((air.name(), air.kind()), (Some("Zero’s MacBook Air"), DeviceKind::MacBook));
        assert_eq!(airplay("Work", "MacBookPro18,1").kind(), DeviceKind::MacBook);
        assert_eq!(airplay("Studio", "Mac13,1").kind(), DeviceKind::Mac);
        assert_eq!(airplay("Lounge", "AppleTV11,1").kind(), DeviceKind::Tv);
    }

    #[test]
    fn windows_and_samba_are_told_apart() {
        let windows = evidence(NETBIOS_PORT, &[netbios("OFFICE", [2, 0, 0, 0, 0, 1])]);
        assert_eq!((windows.name(), windows.kind()), (Some("OFFICE"), DeviceKind::WindowsPc));
        let laptop = evidence(NETBIOS_PORT, &[netbios("LAPTOP-7F3K", [2, 0, 0, 0, 0, 1])]);
        assert_eq!(laptop.kind(), DeviceKind::WindowsLaptop);
        assert_eq!(evidence(NETBIOS_PORT, &[netbios("NAS", [0; 6])]).kind(), DeviceKind::Linux);
    }

    #[test]
    fn other_devices_are_recognised() {
        let router = b"HTTP/1.1 200 OK\r\nST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\n\r\n".to_vec();
        assert_eq!(evidence(1900, &[router]).kind(), DeviceKind::Router);
        let printer = reply(&[("_ipp._tcp.local", TYPE_PTR, labels("Canon G3010._ipp._tcp.local"))]);
        let printer = evidence(5353, &[printer]);
        assert_eq!((printer.name(), printer.kind()), (Some("Canon G3010"), DeviceKind::Printer));
        let reverse = reply(&[(&reverse_name([192, 168, 1, 9].into()), TYPE_PTR, labels("Rahims-iPhone.local"))]);
        let phone = evidence(5353, &[reverse]);
        assert_eq!((phone.name(), phone.kind()), (Some("Rahims-iPhone"), DeviceKind::Phone));
        assert_eq!(Evidence::default().kind(), DeviceKind::Other);
    }

    #[test]
    fn damaged_replies_are_harmless() {
        let mut looping = reply(&[]);
        looping[7] = 1;
        looping.extend([0xC0, 12, 0, 12, 0, 1]);
        assert_eq!(parse_dns(&looping), None);
        let good = reply(&[("a.local", TYPE_TXT, text("model=Mac14,2")), ("b.local", TYPE_PTR, labels("c.local"))]);
        assert_eq!(parse_dns(&good).unwrap().len(), 2);
        let names = netbios("OFFICE", [1; 6]);
        for end in 0..good.len() {
            parse_dns(&good[..end]);
        }
        for end in 0..names.len() {
            assert_eq!(parse_netbios(&names[..end]), None);
        }
    }

    #[test]
    fn only_a_reasonable_part_of_the_network_is_searched() {
        let network = |mask: [u8; 4]| Network { address: [10, 0, 5, 7].into(), mask: mask.into() };
        assert_eq!(hosts(&network([255, 255, 255, 0])).count(), 253);
        assert_eq!(hosts(&network([255, 0, 0, 0])).count(), 253);
        assert_eq!(hosts(&network([255, 255, 252, 0])).count(), 1021);
        assert_eq!(hosts(&network([255, 255, 255, 255])).count(), 0);
        assert!(hosts(&network([255, 0, 0, 0])).all(|host| host.octets()[..3] == [10, 0, 5]));
    }
}
