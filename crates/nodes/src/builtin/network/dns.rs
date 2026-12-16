use super::*;
use simple_dns::{
    CLASS, Name, Packet, PacketFlag, QCLASS, QTYPE, Question, RCODE, TYPE, rdata::RData,
};
use std::net::{Ipv4Addr, Ipv6Addr};
use tokio::net::UdpSocket;

pub(super) fn kind(record: &str) -> Result<TYPE, &'static str> {
    Ok(match record {
        "A" => TYPE::A,
        "AAAA" => TYPE::AAAA,
        "CNAME" => TYPE::CNAME,
        "NS" => TYPE::NS,
        "MX" => TYPE::MX,
        "TXT" => TYPE::TXT,
        _ => return Err("invalid DNS record type"),
    })
}

pub(super) async fn lookup(c: &Check<'_>, grant: &Grant, resolver: SocketAddr) -> Observation {
    let mut q = Packet::new_query(rand::random());
    q.set_flags(PacketFlag::RECURSION_DESIRED);
    q.questions.push(Question::new(
        Name::new(&grant.host).map_err(|_| "invalid DNS name")?,
        QTYPE::TYPE(kind(c.record)?),
        QCLASS::CLASS(CLASS::IN),
        false,
    ));
    let socket = UdpSocket::bind(if resolver.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    })
    .await
    .map_err(|_| PROVIDER)?;
    socket.connect(resolver).await.map_err(|_| PROVIDER)?;
    socket
        .send(&q.build_bytes_vec().map_err(|_| PROVIDER)?)
        .await
        .map_err(|_| PROVIDER)?;
    let mut buf = vec![0; MAX];
    let len = socket.recv(&mut buf).await.map_err(|_| PROVIDER)?;
    let answer = Packet::parse(&buf[..len]).map_err(|_| PROVIDER)?;
    if answer.id() != q.id()
        || answer.questions.len() != 1
        || answer.questions[0].qname != q.questions[0].qname
        || answer.questions[0].qtype != q.questions[0].qtype
        || answer.questions[0].qclass != q.questions[0].qclass
        || !answer.has_flags(PacketFlag::RESPONSE)
        || answer.has_flags(PacketFlag::TRUNCATION)
    {
        return Err(PROVIDER);
    }
    if answer.answers.len() > 50 {
        return Err("DNS reply exceeds 50 records");
    }
    match answer.rcode() {
        RCODE::NameError => return c.negative("nxdomain"),
        RCODE::NoError => {}
        _ => return Err(PROVIDER),
    }
    let mut records = vec![];
    for rr in answer.answers {
        let mut row = json!({"ttl":rr.ttl});
        let value = match (c.record, rr.rdata) {
            ("A", RData::A(a)) => Ipv4Addr::from(a.address).to_string(),
            ("AAAA", RData::AAAA(a)) => Ipv6Addr::from(a.address).to_string(),
            ("NS", RData::NS(n)) => n.0.to_string(),
            ("CNAME", RData::CNAME(n)) => n.0.to_string(),
            ("TXT", RData::TXT(t)) => String::try_from(t).map_err(|_| PROVIDER)?,
            ("MX", RData::MX(m)) => {
                row["preference"] = json!(m.preference);
                m.exchange.to_string()
            }
            _ => continue,
        };
        if grant.implicit
            && matches!(c.record, "A" | "AAAA")
            && !public_address(value.parse().map_err(|_| PROVIDER)?)
        {
            return Err(DENIED);
        }
        row["value"] = json!(value);
        records.push(row);
    }
    if records.is_empty() {
        return c.negative("no_data");
    }
    Ok(("success", json!({"recordType":c.record,"records":records})))
}
