//! Finds the fewest apps to close to make room for a game.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::fmt::GB;
use crate::model::{Family, Kind, Snapshot};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Need {
    pub ram: u64,
    /// Memory the game asks Windows to promise it. Often more than it touches.
    pub commit: u64,
    pub vram: u64,
}

impl Need {
    /// What is still missing when the game already holds some of it.
    pub fn beyond(self, f: &Family) -> Self {
        Self {
            ram: self.ram.saturating_sub(f.ram),
            commit: self.commit.saturating_sub(f.commit),
            vram: self.vram.saturating_sub(f.vram),
        }
    }
    pub fn max(self, o: Self) -> Self {
        Self { ram: self.ram.max(o.ram), commit: self.commit.max(o.commit), vram: self.vram.max(o.vram) }
    }
}

/// Slack left for Windows while the game runs.
pub const RAM_RESERVE: u64 = (1.5 * GB) as u64;
pub const VRAM_RESERVE: u64 = (0.5 * GB) as u64;

/// Positive means left over, negative means missing.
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
    pub fn plus(self, o: Self) -> Self {
        Self { ram: self.ram + o.ram, commit: self.commit + o.commit, vram: self.vram + o.vram }
    }
    /// Total shortage. A gigabyte counts the same whatever kind it is.
    fn lack(&self) -> i64 {
        [self.ram, self.commit, self.vram].iter().map(|v| (-v).max(0)).sum()
    }
}

/// What closing an app gives back. Windows can count the same memory in several apps, and then the
/// apps add up to more than is in use. Each is scaled down, just as in the drawing.
pub struct Gives([f64; 3]);

impl Gives {
    pub fn of(s: &Snapshot) -> Self {
        let scale = |used: u64, get: fn(&Family) -> u64| {
            let sum: u64 = s.families.iter().filter(|f| f.kind == Kind::App).map(get).sum();
            if sum > used { used as f64 / sum as f64 } else { 1.0 }
        };
        let vram = if s.own_vram().is_some() { scale(s.vram.apps, |f| f.vram) } else { 0.0 };
        Self([scale(s.ram.apps, |f| f.ram), scale(s.commit.apps, |f| f.commit), vram])
    }
    pub fn back(&self, f: &Family) -> Margin {
        let x = |v: u64, k: f64| (v as f64 * k) as i64;
        Margin { ram: x(f.ram, self.0[0]), commit: x(f.commit, self.0[1]), vram: x(f.vram, self.0[2]) }
    }
}

pub fn margin(s: &Snapshot, need: Need) -> Margin {
    let card = s.own_vram();
    // Without its own memory the graphics part of the need comes out of RAM too.
    let ram = need.ram + if card.is_none() { need.vram } else { 0 };
    Margin {
        ram: s.mem.available as i64 - (ram + RAM_RESERVE) as i64,
        commit: (s.mem.commit_limit + s.mem.commit_room) as i64 - s.mem.commit as i64 - need.commit.max(ram) as i64,
        vram: card.map_or(0, |g| g.total.saturating_sub(g.used) as i64 - (need.vram + VRAM_RESERVE) as i64),
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suggestion {
    pub close: Vec<String>,
    pub after: Margin,
}

/// First without apps that may hold unsaved work, even if that means closing more of them.
pub fn suggest(s: &Snapshot, need: Need, keep: &HashSet<String>) -> Suggestion {
    let gentle = search(s, need, keep, false);
    if gentle.after.fits() {
        return gentle;
    }
    let all = search(s, need, keep, true);
    if all.after.fits() {
        return all;
    }
    // Nothing makes it fit. Closing everything would be a lot of bother for no result, so only
    // the few that give most are suggested, and never work.
    let gives = Gives::of(s);
    let few: Vec<&Family> = gentle.close.iter().take(3).filter_map(|k| s.family(k)).collect();
    Suggestion { close: few.iter().map(|f| f.key.clone()).collect(), after: few.iter().fold(margin(s, need), |m, f| m.plus(gives.back(f))) }
}

fn search(s: &Snapshot, need: Need, keep: &HashSet<String>, work: bool) -> Suggestion {
    let start = margin(s, need);
    if start.fits() {
        return Suggestion { close: vec![], after: start };
    }
    let gives = Gives::of(s);
    let mut pool: Vec<(&Family, Margin)> = s
        .families
        .iter()
        .filter(|f| f.closable() && !keep.contains(&f.key) && (work || !f.is_work()))
        .map(|f| (f, gives.back(f)))
        // Only apps that help with what is actually missing.
        .filter(|f| start.lack() - start.plus(f.1).lack() > (0.05 * GB) as i64)
        .collect();
    pool.sort_by_key(|f| std::cmp::Reverse(start.lack() - start.plus(f.1).lack()));
    pool.truncate(22);

    // Fewest first. Among equals: spare work, prefer apps with a window to close, then the smallest.
    for k in 1..=pool.len().min(4) {
        let mut best: Option<(u64, Vec<usize>)> = None;
        combos(pool.len(), k, &mut |ix| {
            let m = ix.iter().fold(start, |m, i| m.plus(pool[*i].1));
            if m.fits() {
                let cost = ix
                    .iter()
                    .map(|i| pool[*i].0.commit + if pool[*i].0.is_work() { 1 << 40 } else { 0 } + if pool[*i].0.windowed { 0 } else { 2 << 30 })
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
    // More than four: take whichever helps most until it fits or nothing helps.
    let mut chosen: Vec<usize> = vec![];
    let mut m = start;
    while !m.fits() {
        let next = (0..pool.len())
            .filter(|i| !chosen.contains(i))
            .max_by_key(|i| m.lack() - m.plus(pool[*i].1).lack());
        match next {
            Some(i) if m.plus(pool[i].1).lack() < m.lack() => {
                m = m.plus(pool[i].1);
                chosen.push(i);
            }
            _ => break,
        }
    }
    done(start, &pool, &chosen)
}

fn done(start: Margin, pool: &[(&Family, Margin)], ix: &[usize]) -> Suggestion {
    Suggestion {
        close: ix.iter().map(|i| pool[*i].0.key.clone()).collect(),
        after: ix.iter().fold(start, |m, i| m.plus(pool[*i].1)),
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
