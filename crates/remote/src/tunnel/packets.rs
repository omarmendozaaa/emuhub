//! UDP packets over QUIC datagrams. Each datagram is a packet, or a piece of
//! one, for one of Sunshine's ports: port, packet id, piece index and piece
//! count, then the data.

use std::{collections::VecDeque, sync::atomic::{AtomicU16, Ordering}};

/// Keeps every datagram below the smallest packet QUIC sends before it has
/// discovered the path's MTU. Moonlight's video packets are larger on what it
/// thinks is a local network, so they travel in two.
const DATA: usize = 1150;
const HEADER: usize = 6;
const MAX_PARTIAL: usize = 64;

#[derive(Default)]
pub(super) struct Splitter(AtomicU16);

impl Splitter {
    pub fn split<'a>(&self, port: u16, packet: &'a [u8]) -> impl Iterator<Item = Vec<u8>> + use<'a> {
        let count = packet.len().div_ceil(DATA).max(1);
        let id = self.0.fetch_add(1, Ordering::Relaxed);
        (0..if count > 255 { 0 } else { count }).map(move |i| {
            let piece = &packet[i * DATA..((i + 1) * DATA).min(packet.len())];
            let mut d = Vec::with_capacity(HEADER + piece.len());
            d.extend(port.to_be_bytes());
            d.extend(id.to_be_bytes());
            d.extend([i as u8, count as u8]);
            d.extend(piece);
            d
        })
    }

    pub fn send(&self, c: &quinn::Connection, port: u16, packet: &[u8]) {
        for d in self.split(port, packet) {
            // Lost or refused datagrams are like lost UDP packets: Moonlight
            // copes with those.
            let _ = c.send_datagram(d.into());
        }
    }
}

/// Puts packets back together. It keeps only the latest few incomplete ones;
/// a piece that never comes means the packet was lost.
#[derive(Default)]
pub(super) struct Joiner(VecDeque<Partial>);

struct Partial {
    key: (u16, u16),
    missing: usize,
    pieces: Vec<Option<Vec<u8>>>,
}

impl Joiner {
    pub fn add(&mut self, d: &[u8]) -> Option<(u16, Vec<u8>)> {
        let (h, data) = d.split_first_chunk::<HEADER>()?;
        let port = u16::from_be_bytes([h[0], h[1]]);
        let (key, i, count) = ((port, u16::from_be_bytes([h[2], h[3]])), h[4] as usize, h[5] as usize);
        if i >= count {
            return None;
        }
        if count == 1 {
            return Some((port, data.to_vec()));
        }
        let at = match self.0.iter().position(|p| p.key == key && p.pieces.len() == count) {
            Some(at) => at,
            None => {
                if self.0.len() >= MAX_PARTIAL {
                    self.0.pop_front();
                }
                self.0.push_back(Partial { key, missing: count, pieces: vec![None; count] });
                self.0.len() - 1
            }
        };
        let p = &mut self.0[at];
        if p.pieces[i].is_some() {
            return None;
        }
        p.pieces[i] = Some(data.to_vec());
        p.missing -= 1;
        if p.missing > 0 {
            return None;
        }
        let p = self.0.remove(at)?;
        Some((port, p.pieces.into_iter().flatten().flatten().collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_come_back_whole() {
        let s = Splitter::default();
        let (big, small) = (b"emuhub".repeat(500), b"hola".to_vec());
        let a: Vec<_> = s.split(0xbb9a, &big).collect();
        let b: Vec<_> = s.split(0xbb9a, &small).collect();
        let empty: Vec<_> = s.split(1, &[]).collect();
        assert_eq!((a.len(), b.len(), empty.len()), (3, 1, 1));
        let mut j = Joiner::default();
        // Out of order, interleaved and with a duplicate.
        let got: Vec<_> = [&a[2], &b[0], &a[0], &a[0], &a[1], &empty[0]].iter().filter_map(|d| j.add(d)).collect();
        assert_eq!(got, [(0xbb9a, small), (0xbb9a, big.clone()), (1, vec![])]);
        // Lost pieces do not pile up.
        for _ in 0..3 * MAX_PARTIAL {
            j.add(&s.split(1, &big).next().unwrap());
        }
        assert_eq!(j.0.len(), MAX_PARTIAL);
        assert_eq!(j.add(&[1, 2, 3]), None);
    }
}
