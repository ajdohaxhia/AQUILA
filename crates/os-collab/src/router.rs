// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! A way in through the router of this house, so that somebody elsewhere can reach this computer without anybody having to set up the router.
//! Most routers give one to a program that asks, in one of two languages: UPnP (Internet Gateway Device) and NAT-PMP. The way is for one port,
//! lasts a while, and goes when it is closed. Nothing else of the router is changed, and no server of anybody's is in between.
//!
//! It cannot work where the router itself has no address of its own on the internet, as with most mobile hotspots: then it says so.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How long the router keeps the way open if this computer forgets about it. It is asked for anew at half of it.
const LEASE: u32 = 7200;
const NAME: &str = "AQUILA";

/// Why there is no way in.
#[derive(Debug, Clone, PartialEq)]
pub enum Closed {
    /// No router answers, or none that opens ports by itself.
    Nobody,
    /// The router said no, with these words.
    Refused(String),
    /// The router has no address of its own on the internet: it is behind another one.
    Behind(Ipv4Addr),
    Cancelled,
}

/// The way in, for as long as this lives.
pub struct Way {
    /// Where this computer is reached from elsewhere.
    pub address: SocketAddrV4,
    stop: Arc<AtomicBool>,
}

impl Drop for Way {
    fn drop(&mut self) { self.stop.store(true, Ordering::Release); }
}

/// Asks the router for a way to `port` of this computer. It takes a few seconds, so call it on a thread of its own.
pub fn open(port: u16, stop: &AtomicBool) -> Result<Way, Closed> {
    let (mut why, mut hosts) = (Closed::Nobody, Vec::new());
    for at in routers(stop) {
        if !hosts.contains(at.at.ip()) { hosts.push(*at.at.ip()); }
        match Upnp::new(&at).ok_or(Closed::Nobody).and_then(|router| give(Asked::Upnp(router), port, stop)) { Ok(way) => return Ok(way), Err(e) => why = e }
        if stop.load(Ordering::Acquire) { return Err(Closed::Cancelled); }
    }
    // The router is nearly always the first address of the house.
    if let Some(IpAddr::V4(own)) = own_address() {
        let [a, b, c, _] = own.octets();
        for last in [1, 254] { let at = Ipv4Addr::new(a, b, c, last); if !hosts.contains(&at) { hosts.push(at); } }
    }
    for host in hosts {
        match give(Asked::Pmp(SocketAddrV4::new(host, 5351)), port, stop) { Ok(way) => return Ok(way), Err(Closed::Nobody) => {} Err(e) => why = e }
        if stop.load(Ordering::Acquire) { return Err(Closed::Cancelled); }
    }
    Err(why)
}

/// The address of this computer in its own house.
pub fn own_address() -> Option<IpAddr> {
    // Connecting a UDP socket only chooses the way out; nothing is sent.
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    socket.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_unspecified() && !ip.is_loopback())
}

/// Whether an address is one that the whole internet can reach.
fn public(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    !(ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() || ip.is_broadcast() || ip.is_multicast() || a == 0 || a == 100 && (64..128).contains(&b))
}

/// A router, in the language that it speaks.
enum Asked { Upnp(Upnp), Pmp(SocketAddrV4) }

impl Asked {
    fn outside(&self) -> Result<Ipv4Addr, Closed> {
        match self { Asked::Upnp(r) => r.outside(), Asked::Pmp(at) => pmp(*at, &[0, 0], 12).map(|r| Ipv4Addr::new(r[8], r[9], r[10], r[11])) }
    }

    /// The port that leads to `port`, for `LEASE` seconds.
    fn map(&self, port: u16, wanted: u16) -> Result<u16, Closed> {
        match self { Asked::Upnp(r) => r.map(port, wanted), Asked::Pmp(at) => pmp(*at, &pmp_map(port, wanted, LEASE), 16).map(|r| u16::from_be_bytes([r[10], r[11]])) }
    }

    fn close(&self, port: u16, given: u16) {
        match self { Asked::Upnp(r) => { let _ = r.ask("DeletePortMapping", &[("NewRemoteHost", ""), ("NewExternalPort", &given.to_string()), ("NewProtocol", "TCP")]); } Asked::Pmp(at) => { let _ = pmp(*at, &pmp_map(port, 0, 0), 16); } }
    }
}

/// Has the way opened, and keeps it open until nobody needs it any more.
fn give(router: Asked, port: u16, stop: &AtomicBool) -> Result<Way, Closed> {
    let outside = router.outside()?;
    if !public(outside) { return Err(Closed::Behind(outside)); }
    let given = router.map(port, port)?;
    if stop.load(Ordering::Acquire) { router.close(port, given); return Err(Closed::Cancelled); }
    let over = Arc::new(AtomicBool::new(false));
    let halted = over.clone();
    let _ = std::thread::Builder::new().name("session-way-in".into()).spawn(move || {
        let mut last = Instant::now();
        while !halted.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(200));
            if last.elapsed() > Duration::from_secs(u64::from(LEASE) / 2) { let _ = router.map(port, given); last = Instant::now(); }
        }
        router.close(port, given);
    });
    Ok(Way { address: SocketAddrV4::new(outside, given), stop: over })
}

// ---- NAT-PMP (RFC 6886): a few bytes there and back.

fn pmp_map(port: u16, wanted: u16, seconds: u32) -> Vec<u8> {
    [&[0u8, 2, 0, 0][..], &port.to_be_bytes(), &wanted.to_be_bytes(), &seconds.to_be_bytes()].concat()
}

fn pmp(at: SocketAddrV4, question: &[u8], long: usize) -> Result<Vec<u8>, Closed> {
    let nobody = |_| Closed::Nobody;
    let socket = UdpSocket::bind("0.0.0.0:0").map_err(nobody)?;
    socket.connect(at).map_err(nobody)?;
    for wait in [250, 500, 1000] {
        socket.set_read_timeout(Some(Duration::from_millis(wait))).map_err(nobody)?;
        socket.send(question).map_err(nobody)?;
        let mut answer = [0u8; 64];
        let Ok(n) = socket.recv(&mut answer) else { continue };
        if n < 4 || answer[0] != 0 || answer[1] != 128 + question[1] { continue; }
        let code = u16::from_be_bytes([answer[2], answer[3]]);
        if code != 0 { return Err(Closed::Refused(format!("NAT-PMP {code}"))); }
        if n >= long { return Ok(answer[..n].to_vec()); }
    }
    Err(Closed::Nobody)
}

// ---- UPnP: a question to everybody in the house, a description, and then questions in XML.

/// Where a router's description is.
#[derive(Clone, Debug, PartialEq)]
struct Page { at: SocketAddrV4, path: String }

impl Page {
    /// Only an address in this house will do, written as a number: a description has no business elsewhere.
    fn parse(url: &str) -> Option<Self> {
        let rest = url.trim().strip_prefix("http://")?;
        let (host, path) = rest.find('/').map_or((rest, "/"), |k| (&rest[..k], &rest[k..]));
        let (host, port) = host.rsplit_once(':').map_or(Some((host, 80)), |(h, p)| Some((h, p.parse().ok()?)))?;
        let ip: Ipv4Addr = host.parse().ok()?;
        let fine = (ip.is_private() || ip.is_link_local() || cfg!(test) && ip.is_loopback()) && path.len() < 512 && !path.contains(char::is_whitespace);
        fine.then(|| Page { at: SocketAddrV4::new(ip, port), path: path.into() })
    }

    /// A path of the same router.
    fn beside(&self, path: &str) -> Option<Self> {
        if path.starts_with("http://") { return Page::parse(path).filter(|p| p.at.ip() == self.at.ip()); }
        let path = if path.starts_with('/') { path.to_owned() } else { format!("/{path}") };
        (path.len() < 512 && !path.contains(char::is_whitespace)).then(|| Page { at: self.at, path })
    }

    /// Asks for it, and answers with the code, the words and the address that this computer has for the router.
    fn ask(&self, head: &str, body: &str) -> std::io::Result<(u16, String, Ipv4Addr)> {
        const MOST: u64 = 256 * 1024;
        let mut stream = TcpStream::connect_timeout(&self.at.into(), Duration::from_secs(2))?;
        stream.set_read_timeout(Some(Duration::from_secs(4)))?;
        stream.set_write_timeout(Some(Duration::from_secs(2)))?;
        let own = match stream.local_addr()? { SocketAddr::V4(a) => *a.ip(), SocketAddr::V6(_) => Ipv4Addr::UNSPECIFIED };
        let verb = if body.is_empty() { "GET" } else { "POST" };
        // The first version of HTTP answers in one piece and hangs up.
        write!(stream, "{verb} {} HTTP/1.0\r\nHost: {}\r\n{head}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", self.path, self.at, body.len())?;
        let mut answer = Vec::new();
        // Some routers never hang up; what came until then is the answer.
        if let Err(e) = stream.take(MOST).read_to_end(&mut answer) && answer.is_empty() { return Err(e); }
        let answer = String::from_utf8_lossy(&answer).into_owned();
        let code = answer.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
        let body = answer.split_once("\r\n\r\n").map_or("", |(_, b)| b).to_owned();
        Ok((code, body, own))
    }
}

/// The routers that answer in this house.
fn routers(stop: &AtomicBool) -> Vec<Page> {
    let mut found = Vec::new();
    let Ok(socket) = UdpSocket::bind("0.0.0.0:0") else { return found };
    let _ = socket.set_read_timeout(Some(Duration::from_millis(200)));
    let begun = Instant::now();
    let mut asked = 0;
    while begun.elapsed() < Duration::from_millis(2600) && !stop.load(Ordering::Acquire) {
        // Twice, because such a question is easily lost.
        if asked < 2 && begun.elapsed() >= Duration::from_millis(700 * asked) {
            asked += 1;
            for kind in ["device:InternetGatewayDevice:1", "device:InternetGatewayDevice:2", "service:WANIPConnection:1", "service:WANPPPConnection:1"] {
                let question = format!("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: urn:schemas-upnp-org:{kind}\r\n\r\n");
                let _ = socket.send_to(question.as_bytes(), "239.255.255.250:1900");
            }
        }
        let mut answer = [0u8; 2048];
        let Ok((n, SocketAddr::V4(from))) = socket.recv_from(&mut answer) else { continue };
        let answer = String::from_utf8_lossy(&answer[..n]).into_owned();
        let place = answer.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("location")).map(|(_, v)| v.trim().to_owned()));
        // Who answers speaks for himself only.
        if let Some(page) = place.and_then(|p| Page::parse(&p)).filter(|p| p.at.ip() == from.ip() && !found.contains(p)) { found.push(page); }
        if !found.is_empty() && begun.elapsed() > Duration::from_millis(900) { break; }
    }
    found
}

/// What stands between `<name>` and `</name>`, from `from` on.
fn inside<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = xml.find(&format!("<{name}>"))? + name.len() + 2;
    Some(xml[open..open + xml[open..].find(&format!("</{name}>"))?].trim())
}

/// The part of a router that opens ports.
struct Upnp { control: Page, kind: String }

impl Upnp {
    fn new(at: &Page) -> Option<Self> {
        let (code, page, _) = at.ask("", "").ok()?;
        if code != 200 { return None; }
        page.split("<service>").skip(1).find_map(|service| {
            let kind = inside(service, "serviceType")?;
            let ours = ["urn:schemas-upnp-org:service:WANIPConnection:", "urn:schemas-upnp-org:service:WANPPPConnection:"];
            if !ours.iter().any(|o| kind.starts_with(o)) || kind.len() > 80 { return None; }
            Some(Upnp { control: at.beside(inside(service, "controlURL")?)?, kind: kind.into() })
        })
    }

    /// The router's answer, or its words against it with their number.
    fn ask(&self, what: &str, with: &[(&str, &str)]) -> Result<String, (u16, String)> {
        let with: String = with.iter().map(|(k, v)| format!("<{k}>{v}</{k}>")).collect();
        let body = format!("<?xml version=\"1.0\"?>\r\n<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{what} xmlns:u=\"{}\">{with}</u:{what}></s:Body></s:Envelope>", self.kind);
        let head = format!("Content-Type: text/xml; charset=\"utf-8\"\r\nSOAPAction: \"{}#{what}\"\r\n", self.kind);
        let (code, answer, _) = self.control.ask(&head, &body).map_err(|e| (0, e.to_string()))?;
        if code == 200 { return Ok(answer); }
        let number = inside(&answer, "errorCode").and_then(|n| n.parse().ok()).unwrap_or(code);
        Err((number, inside(&answer, "errorDescription").unwrap_or("").chars().take(80).collect()))
    }

    fn outside(&self) -> Result<Ipv4Addr, Closed> {
        let refused = |(n, words): (u16, String)| Closed::Refused(format!("UPnP {n} {words}").trim_end().into());
        let answer = self.ask("GetExternalIPAddress", &[]).map_err(refused)?;
        inside(&answer, "NewExternalIPAddress").and_then(|ip| ip.parse().ok()).ok_or(Closed::Nobody)
    }

    fn map(&self, port: u16, wanted: u16) -> Result<u16, Closed> {
        let own = self.control.ask("", "").map(|(_, _, own)| own).map_err(|_| Closed::Nobody)?.to_string();
        let (mut given, mut lease, mut last) = (wanted, LEASE, (0, String::new()));
        for _ in 0..8 {
            let (outside, inner, seconds) = (given.to_string(), port.to_string(), lease.to_string());
            let asked = self.ask("AddPortMapping", &[
                ("NewRemoteHost", ""), ("NewExternalPort", &outside), ("NewProtocol", "TCP"), ("NewInternalPort", &inner), ("NewInternalClient", &own),
                ("NewEnabled", "1"), ("NewPortMappingDescription", NAME), ("NewLeaseDuration", &seconds),
            ]);
            match asked {
                Ok(_) => return Ok(given),
                // It only knows ways without an end: then it is ours to close them.
                Err((725, _)) if lease > 0 => lease = 0,
                // Somebody else has that one.
                Err((718, _)) => given = given.checked_add(1).unwrap_or(20_000),
                Err(e) => { last = e; break; }
            }
        }
        Err(Closed::Refused(format!("UPnP {} {}", last.0, last.1).trim_end().into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::Mutex;

    /// A router on this computer: it tells what it was asked, and knows only ways without an end. Port 32190 is somebody else's.
    fn router(outside: &'static str, asked: Arc<Mutex<Vec<String>>>) -> Page {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap();
        std::thread::spawn(move || for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
            let (mut question, mut piece) = (String::new(), [0u8; 4096]);
            while let Ok(n) = stream.read(&mut piece) {
                if n == 0 { break; }
                question += &String::from_utf8_lossy(&piece[..n]);
                let long = question.lines().find_map(|l| l.strip_prefix("Content-Length: ")).and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
                if question.split_once("\r\n\r\n").is_some_and(|(_, b)| b.len() >= long) { break; }
            }
            let fault = |n: u16| (500, format!("<s:Fault><detail><UPnPError><errorCode>{n}</errorCode><errorDescription>No</errorDescription></UPnPError></detail></s:Fault>"));
            let (code, body) = if question.starts_with("GET /root.xml") {
                (200, "<root><device><serviceList><service><serviceType>urn:schemas-upnp-org:service:Layer3Forwarding:1</serviceType><controlURL>/no</controlURL></service></serviceList><device><service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>ctl/IPConn</controlURL></service></device></device></root>".into())
            } else if question.starts_with("GET") { (404, String::new()) } else {
                let what = question.split_once('#').map_or("", |(_, r)| r.split('"').next().unwrap_or("")).to_owned();
                let of = |name: &str| inside(&question, name).unwrap_or("").to_owned();
                asked.lock().unwrap().push(format!("{what} {} {} {}", of("NewExternalPort"), of("NewInternalPort"), of("NewLeaseDuration")).trim_end().into());
                match what.as_str() {
                    "GetExternalIPAddress" => (200, format!("<NewExternalIPAddress>{outside}</NewExternalIPAddress>")),
                    "AddPortMapping" if of("NewExternalPort") == "32190" => fault(718),
                    "AddPortMapping" if of("NewLeaseDuration") != "0" => fault(725),
                    _ => (200, String::new()),
                }
            };
            let _ = write!(stream, "HTTP/1.1 {code} X\r\nContent-Type: text/xml\r\n\r\n{body}");
        });
        Page::parse(&format!("http://{at}/root.xml")).unwrap()
    }

    fn wait(mut so: impl FnMut() -> bool) -> bool { (0..60).any(|_| { std::thread::sleep(Duration::from_millis(50)); so() }) }

    #[test]
    fn a_router_opens_a_way_and_closes_it_again() {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let page = router("93.184.216.34", asked.clone());
        let way = give(Asked::Upnp(Upnp::new(&page).expect("it opens ports")), 32190, &AtomicBool::new(false)).unwrap();
        assert_eq!(way.address.to_string(), "93.184.216.34:32191", "the next one that is free");
        drop(way);
        assert!(wait(|| asked.lock().unwrap().last().is_some_and(|a| a.starts_with("DeletePortMapping"))));
        assert_eq!(*asked.lock().unwrap(), ["GetExternalIPAddress", "AddPortMapping 32190 32190 7200", "AddPortMapping 32191 32190 7200", "AddPortMapping 32191 32190 0", "DeletePortMapping 32191"]);
    }

    #[test]
    fn a_router_behind_another_opens_nothing() {
        for inner in ["100.72.3.9", "192.168.1.4", "0.0.0.0"] {
            let asked = Arc::new(Mutex::new(Vec::new()));
            let page = router(inner, asked.clone());
            let Err(why) = give(Asked::Upnp(Upnp::new(&page).unwrap()), 32190, &AtomicBool::new(false)) else { panic!("{inner}") };
            assert_eq!(why, Closed::Behind(inner.parse().unwrap()));
            assert_eq!(asked.lock().unwrap().len(), 1, "it is not asked for a way that would lead nowhere");
        }
    }

    #[test]
    fn the_short_language_works_too() {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let SocketAddr::V4(at) = socket.local_addr().unwrap() else { panic!() };
        let asked = Arc::new(Mutex::new(Vec::new()));
        let heard = asked.clone();
        std::thread::spawn(move || {
            let mut question = [0u8; 64];
            while let Ok((n, from)) = socket.recv_from(&mut question) {
                heard.lock().unwrap().push(question[..n].to_vec());
                let answer: Vec<u8> = if question[1] == 0 { vec![0, 128, 0, 0, 0, 0, 0, 9, 93, 184, 216, 34] } else { [&[0u8, 130, 0, 0, 0, 0, 0, 9][..], &question[4..6], &40_000u16.to_be_bytes(), &question[8..12]].concat() };
                let _ = socket.send_to(&answer, from);
            }
        });
        let way = give(Asked::Pmp(at), 32190, &AtomicBool::new(false)).unwrap();
        assert_eq!(way.address.to_string(), "93.184.216.34:40000", "the port that the router chose");
        drop(way);
        assert!(wait(|| asked.lock().unwrap().len() == 3));
        assert_eq!(asked.lock().unwrap()[2], pmp_map(32190, 0, 0), "a way of no seconds is closed");
        // Where nobody answers it does not wait long.
        let nobody = UdpSocket::bind("127.0.0.1:0").unwrap();
        let SocketAddr::V4(at) = nobody.local_addr().unwrap() else { panic!() };
        let begun = Instant::now();
        assert!(matches!(give(Asked::Pmp(at), 1, &AtomicBool::new(false)), Err(Closed::Nobody)) && begun.elapsed() < Duration::from_secs(4));
    }

    /// Asks the routers of this house for nothing but the address that they have: no way is opened. It says only of what kind that is.
    #[test]
    #[ignore = "asks the real router of this network"]
    fn the_router_of_this_house() {
        let go = AtomicBool::new(false);
        let begun = Instant::now();
        let found = routers(&go);
        println!("{} descriptions after {:.1} s", found.len(), begun.elapsed().as_secs_f32());
        for page in &found { println!("UPnP: {:?}", Upnp::new(page).map(|r| r.outside().map(public))); }
        if let Some(IpAddr::V4(own)) = own_address() {
            let [a, b, c, _] = own.octets();
            println!("NAT-PMP: {:?}", Asked::Pmp(SocketAddrV4::new(Ipv4Addr::new(a, b, c, 1), 5351)).outside().map(public));
        }
    }

    #[test]
    fn a_description_elsewhere_is_not_read() {
        for url in ["http://example.com/root.xml", "http://8.8.8.8/root.xml", "https://192.168.1.1/x", "http://192.168.1.1:99999/", "http://192.168.1.1/a b"] { assert_eq!(Page::parse(url), None, "{url}"); }
        let page = Page::parse("http://192.168.1.1:5000/root.xml").unwrap();
        assert_eq!(page.beside("ctl").unwrap().path, "/ctl");
        assert_eq!(page.beside("http://192.168.1.1:5001/ctl").unwrap().at.port(), 5001);
        assert_eq!(page.beside("http://10.0.0.9/ctl"), None, "nor is another one asked");
        assert!(public("93.184.216.34".parse().unwrap()) && !public("100.64.0.1".parse().unwrap()) && public("100.128.0.1".parse().unwrap()));
    }
}
