//! Finner færrest mulig apper å lukke for å få plass til et behov.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::model::{Family, GB, Snapshot};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Need {
    pub ram: u64,
    pub vram: u64,
}

/// Slingringsmonn som skal være igjen til Windows når spillet kjører.
pub const RAM_RESERVE: u64 = (1.5 * GB) as u64;
pub const VRAM_RESERVE: u64 = (0.5 * GB) as u64;

/// Positivt tall betyr til overs, negativt betyr at det mangler.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Margin {
    pub ram: i64,
    pub commit: i64,
    pub vram: i64,
}

impl Margin {
    pub fn fits(&self) -> bool {
        self.ram >= 0 && self.commit >= 0 && self.vram >= 0
    }
    fn plus(self, f: &Family) -> Self {
        Self {
            ram: self.ram + f.ram as i64,
            commit: self.commit + f.commit as i64,
            vram: self.vram + f.vram as i64,
        }
    }
    /// Samlet mangel, vektet så ett GB teller likt uansett minnetype.
    fn lack(&self) -> i64 {
        [self.ram, self.commit, self.vram].iter().map(|v| (-v).max(0)).sum()
    }
}

pub fn margin(s: &Snapshot, need: Need) -> Margin {
    let vram_free = s.gpu.as_ref().map(|g| g.total.saturating_sub(g.used));
    Margin {
        ram: s.mem.available as i64 - (need.ram + RAM_RESERVE) as i64,
        // Spillets RAM må også få plass under commit-taket.
        commit: s.mem.commit_limit as i64 - s.mem.commit as i64 - need.ram as i64,
        vram: vram_free.map_or(0, |f| f as i64 - (need.vram + VRAM_RESERVE) as i64),
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suggestion {
    pub close: Vec<String>,
    pub after: Margin,
}

/// Prøver først uten apper som kan ha ulagret arbeid, selv om det betyr å lukke flere.
pub fn suggest(s: &Snapshot, need: Need, keep: &HashSet<String>) -> Suggestion {
    let gentle = search(s, need, keep, false);
    if gentle.after.fits() { gentle } else { search(s, need, keep, true) }
}

fn search(s: &Snapshot, need: Need, keep: &HashSet<String>, work: bool) -> Suggestion {
    let start = margin(s, need);
    if start.fits() {
        return Suggestion { close: vec![], after: start };
    }
    let mut pool: Vec<&Family> = s
        .families
        .iter()
        .filter(|f| f.closable() && !keep.contains(&f.key) && (work || !f.is_work()))
        // Bare apper som faktisk hjelper på det som mangler.
        .filter(|f| start.lack() - start.plus(f).lack() > (0.05 * GB) as i64)
        .collect();
    pool.sort_by_key(|f| std::cmp::Reverse(start.lack() - start.plus(f).lack()));
    pool.truncate(22);

    // Minste antall først. Ved likt antall velges utvalget som lukker minst arbeid og minst minne.
    for k in 1..=pool.len().min(4) {
        let mut best: Option<(u64, Vec<usize>)> = None;
        combos(pool.len(), k, &mut |ix| {
            let m = ix.iter().fold(start, |m, i| m.plus(pool[*i]));
            if m.fits() {
                let cost = ix
                    .iter()
                    .map(|i| pool[*i].commit + if pool[*i].is_work() { 1 << 40 } else { 0 })
                    .sum();
                if best.as_ref().is_none_or(|b| cost < b.0) {
                    best = Some((cost, ix.to_vec()));
                }
            }
        });
        if let Some((_, ix)) = best {
            return done(start, &pool, &ix);
        }
    }
    // Mer enn fire apper: ta den som hjelper mest, helt til det er plass eller ingen hjelper.
    let mut chosen: Vec<usize> = vec![];
    let mut m = start;
    while !m.fits() {
        let next = (0..pool.len())
            .filter(|i| !chosen.contains(i))
            .max_by_key(|i| m.lack() - m.plus(pool[*i]).lack());
        match next {
            Some(i) if m.plus(pool[i]).lack() < m.lack() => {
                m = m.plus(pool[i]);
                chosen.push(i);
            }
            _ => break,
        }
    }
    done(start, &pool, &chosen)
}

fn done(start: Margin, pool: &[&Family], ix: &[usize]) -> Suggestion {
    Suggestion {
        close: ix.iter().map(|i| pool[*i].key.clone()).collect(),
        after: ix.iter().fold(start, |m, i| m.plus(pool[*i])),
    }
}

fn combos(n: usize, k: usize, f: &mut impl FnMut(&[usize])) {
    let mut ix: Vec<usize> = (0..k).collect();
    loop {
        f(&ix);
        let Some(i) = (0..k).rev().find(|i| ix[*i] < n - k + i) else { return };
        ix[i] += 1;
        for j in i + 1..k {
            ix[j] = ix[j - 1] + 1;
        }
    }
}
