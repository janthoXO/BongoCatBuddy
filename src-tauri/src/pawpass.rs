//! What the game counts besides taps: progress in its seasonal PawPass, with the rewards that are
//! ready to claim, and the item total.
//! Passes and item flags are read from the installed game at startup, so a new season needs no
//! update of ours. When that fails we just don't count them.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::{fs, io};

use steamworks::Client;

use crate::inventory::{self, Def, Stack};
use crate::unity::{Reader, bad, objects};
use crate::{art, economy, gameprefs};

/// The game moves old progress into this season's stat once, but only while that is 0.
const MIGRATED: i32 = 2609;

#[derive(Debug)]
struct Pass {
    /// Year and month, like 2612; also names its stat.
    season: i32,
    /// First and last day, `2026-12-01`, in local time.
    start: String,
    end: String,
    /// Owning one of these means we joined: free, premium.
    keys: [Def; 2],
    /// Taps per milestone, and for all of them.
    step: i32,
    total: i32,
    /// Per key, in order: the token we hold until a milestone is claimed, and the exchange for it.
    milestones: [Vec<(Def, Def)>; 2],
}

/// A reward to claim: its exchange, and the key (comes back) and token that go in.
pub type Claim = (Def, [Def; 2]);

pub struct Game {
    /// By season, the order the game has them in.
    passes: Vec<Pass>,
    /// The game's active season when we started, 0 = none.
    pub active: i32,
    /// Items that go into the total.
    counted: HashSet<Def>,
}

pub fn load(install: &str) -> Result<Game, String> {
    let data = art::data_dir(Path::new(install)).ok_or("game not installed")?;
    let mut game = read(&data).map_err(|e| e.to_string())?;
    match gameprefs::int("PP_ACTIVE") {
        Ok(active) => game.active = active.unwrap_or(0),
        Err(e) => {
            log::warn!("no PawPass progress, its active season can't be read: {e}");
            game.passes.clear();
        }
    }
    Ok(game)
}

impl Game {
    /// Adds taps to the active pass if we joined it. `active` = its season, kept between calls.
    pub fn add_taps(&self, client: &Client, stacks: &[Stack], active: &mut i32, n: i32) {
        // ponytail: UTC where the local time zone can't be read (Linux); off by hours at a season's edge
        let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
        let joined = |p: &Pass| p.keys.iter().any(|&k| inventory::count(stacks, k) > 0);
        let stat = |p: &Pass| client.user_stats().get_stat_i32(&format!("PP_PR_{}", p.season)).unwrap_or(0);
        let Some(p) = choose(&self.passes, *active, &now.date().to_string(), joined, stat) else { return };
        *active = p.season;
        let have = stat(p);
        if joined(p) && !(p.season == MIGRATED && have == 0) {
            economy::raise_stat(client, &format!("PP_PR_{}", p.season), have.saturating_add(n).min(p.total));
        }
    }

    /// Rewards we reached and didn't claim, in every pass: a finished or past one can have some left.
    pub fn claims(&self, client: &Client, stacks: &[Stack]) -> Vec<Claim> {
        let taps = |p: &Pass| client.user_stats().get_stat_i32(&format!("PP_PR_{}", p.season)).unwrap_or(0);
        self.passes.iter().flat_map(|p| p.claims(taps(p), stacks)).collect()
    }

    /// `TotalItems` as the game sets it, with its extra 1. None without items, like there.
    pub fn total_items(&self, stacks: &[Stack]) -> Option<i32> {
        let n: u32 = stacks.iter().filter(|s| self.counted.contains(&s.def)).map(|s| s.qty).sum();
        (!stacks.is_empty()).then_some(n as i32 + 1)
    }
}

impl Pass {
    /// Steam doesn't check the taps, only that we own key and token. So this has to.
    fn claims(&self, taps: i32, stacks: &[Stack]) -> Vec<Claim> {
        let reached = (taps.clamp(0, self.total) / self.step) as usize;
        let own = |def| inventory::count(stacks, def) > 0;
        let mut out = Vec::new();
        for (&key, milestones) in self.keys.iter().zip(&self.milestones).filter(|(k, _)| own(**k)) {
            let open = milestones.iter().take(reached).filter(|m| own(m.0));
            out.extend(open.map(|&(token, exchange)| (exchange, [key, token])));
        }
        out
    }
}

/// The pass that taps go to: the active one while it can be, else the last that can. That can be
/// one we didn't join, and then nothing counts.
fn choose<'a>(
    passes: &'a [Pass],
    active: i32,
    today: &str,
    joined: impl Fn(&Pass) -> bool,
    taps: impl Fn(&Pass) -> i32,
) -> Option<&'a Pass> {
    let can = |p: &&Pass| {
        let joined = joined(p);
        today >= p.start.as_str() && (joined || today <= p.end.as_str()) && !(joined && taps(p) >= p.total)
    };
    passes.iter().find(|p| p.season == active && can(p)).or_else(|| passes.iter().rev().find(can))
}

fn read(data: &Path) -> io::Result<Game> {
    let (scripts, assets) = (fs::read(data.join("globalgamemanagers.assets"))?, fs::read(data.join(art::ASSETS))?);
    let mut names = HashMap::new();
    for o in objects(&scripts)?.iter().filter(|o| o.class == 115) {
        names.insert(o.id, Reader { f: o.data, pos: 0 }.string()?);
    }
    let (mut items, mut exchanges, mut found) = (HashMap::new(), HashMap::new(), Vec::new());
    for o in objects(&assets)?.iter().filter(|o| o.class == 114) {
        let mut r = Reader { f: o.data, pos: 16 }; // game object, enabled
        let (file, script) = r.link()?;
        match names.get(&script).filter(|_| file == 1).map(String::as_str) {
            Some("SteamItemBasic") => {
                items.insert(o.id, item(&mut r)?);
            }
            Some("SteamExchange") => {
                r.string()?; // asset name
                exchanges.insert(o.id, r.i32()?);
            }
            Some("PawPassEntity") => found.extend(pass(&mut r)?),
            _ => {}
        }
    }
    let mut passes = Vec::new();
    for (mut p, keys, milestones) in found {
        for (key, id) in p.keys.iter_mut().zip(keys) {
            *key = items.get(&id).ok_or_else(|| bad("PawPass key is not an item"))?.0;
        }
        // a broken link gets id 0, which nobody owns: never claimed, and the rest still works
        p.milestones = milestones.map(|side| {
            let ids = |(token, exchange)| Some((items.get(&token)?.0, *exchanges.get(&exchange)?));
            side.into_iter().map(|m| ids(m).unwrap_or_default()).collect()
        });
        passes.push(p);
    }
    passes.sort_by_key(|p| p.season);
    let counted = items.into_values().filter(|i| i.1).map(|i| i.0).collect();
    Ok(Game { passes, active: 0, counted })
}

/// A `SteamItemBasic`: its id, and whether it goes into the total.
fn item(r: &mut Reader) -> io::Result<(Def, bool)> {
    r.string()?; // asset name
    let id = r.i32()?;
    for _ in 0..3 {
        r.string()?; // name, description, color
    }
    let mut slot = false;
    for _ in 0..r.i32()? {
        slot |= r.string()?.strip_prefix("itemslot:").is_some_and(|s| !s.is_empty());
    }
    r.skip(8)?; // tradable, marketable
    let hidden = r.i32()?;
    r.skip(8)?; // dropable, bundle frequency
    let game_only = r.i32()?;
    if ![hidden, game_only].iter().all(|f| (0..=1).contains(f)) {
        return Err(bad("unexpected item layout"));
    }
    Ok((id, slot && hidden == 0 && game_only == 0))
}

/// Object ids of each milestone's claim token and exchange.
type Links = Vec<(i64, i64)>;

fn milestones(r: &mut Reader) -> io::Result<Links> {
    let mut out = Vec::new();
    for _ in 0..r.i32()? {
        for _ in 0..r.i32()? {
            r.skip(4 + 3 * 12 + 8)?; // reward: type, item, two images, quality, amount
        }
        r.skip(4)?; // full cosmetic
        out.push((r.link()?.1, r.link()?.1));
    }
    Ok(out)
}

/// A `PawPassEntity`, the object ids of its two keys and its milestones for each. None = the game
/// doesn't offer it yet.
fn pass(r: &mut Reader) -> io::Result<Option<(Pass, [i64; 2], [Links; 2])>> {
    r.string()?; // asset name
    let season = r.string()?.parse().map_err(|_| bad("unexpected season code"))?;
    let (start, end) = (r.string()?, r.string()?);
    let step = r.i32()?;
    r.string()?; // folder
    for _ in 0..2 {
        // title, subtitle: table, entry id, entry name, fallback, wait, variables
        r.string()?;
        r.skip(8)?;
        r.string()?;
        r.skip(8)?;
        if r.i32()? != 0 {
            return Err(bad("unexpected PawPass layout"));
        }
    }
    r.skip(2 * 12)?; // icons
    let (token, free, premium) = (r.link()?, r.link()?, r.link()?);
    r.skip(12)?; // milestone bundle
    let unlock = r.link()?;
    r.skip(12)?; // late unlock
    if [token, free, premium, unlock].iter().any(|l| l.1 == 0) {
        return Ok(None);
    }
    let milestones = [milestones(r)?, milestones(r)?];
    let date = |d: &str| d.len() == 10 && d.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
    let total = (milestones[0].len() as i32).checked_mul(step).filter(|t| *t > 0);
    match total {
        Some(total) if date(&start) && date(&end) => {
            let pass = Pass { season, start, end, keys: [0; 2], step, total, milestones: Default::default() };
            Ok(Some((pass, [free.1, premium.1], milestones)))
        }
        _ => Err(bad("unexpected PawPass layout")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_pass_like_the_game() {
        let pass = |season, start: &str, end: &str| Pass {
            season,
            start: start.into(),
            end: end.into(),
            keys: [0; 2],
            step: 10,
            total: 100,
            milestones: Default::default(),
        };
        let all = [
            pass(2610, "2026-10-01", "2026-10-31"),
            pass(2611, "2026-11-01", "2026-11-30"),
            pass(2612, "2026-12-01", "2026-12-31"),
        ];
        let season = |active, today, joined: &[i32], done: &[i32]| {
            let taps = |p: &Pass| if done.contains(&p.season) { 100 } else { 99 };
            choose(&all, active, today, |p| joined.contains(&p.season), taps).map(|p| p.season)
        };
        assert_eq!(season(2610, "2026-12-05", &[2610, 2612], &[]), Some(2610)); // joined stays, also when over
        assert_eq!(season(2610, "2026-12-05", &[2610, 2611], &[2610]), Some(2612)); // finished: last, joined or not
        assert_eq!(season(2610, "2026-12-05", &[], &[]), Some(2612)); // over and never joined
        assert_eq!(season(0, "2026-11-30", &[2610], &[]), Some(2611)); // its last day still counts
        assert_eq!(season(2612, "2026-11-30", &[2612], &[2611]), Some(2611)); // not started; not ours, so not finished
        assert_eq!(season(0, "2027-01-01", &[2612], &[2612]), None);
    }

    #[test]
    fn claims_only_what_we_reached_and_own() {
        let p = Pass {
            season: 2612,
            start: String::new(),
            end: String::new(),
            keys: [1, 2],
            step: 10,
            total: 30,
            milestones: [vec![(11, 101), (12, 102), (13, 103)], vec![(21, 201), (22, 202), (23, 203)]],
        };
        let own = |defs: &[Def]| defs.iter().map(|&def| Stack { instance: 1, def, qty: 1 }).collect::<Vec<_>>();
        let free = own(&[1, 11, 12, 13, 21, 22, 23]); // premium tokens, but no premium key
        assert_eq!(p.claims(9, &free), []);
        assert_eq!(p.claims(29, &free), [(101, [1, 11]), (102, [1, 12])]);
        assert_eq!(p.claims(i32::MAX, &free).len(), 3);
        // the first free one is claimed; premium bought late gets all reached so far
        assert_eq!(p.claims(20, &own(&[1, 2, 12, 13, 21, 22, 23])), [(102, [1, 12]), (201, [2, 21]), (202, [2, 22])]);
    }

    /// Runs against the real game when it is installed in the default Steam library.
    #[test]
    fn reads_installed_game() {
        let home = std::env::var("HOME").unwrap_or_default();
        let install = format!("{home}/Library/Application Support/Steam/steamapps/common/BongoCat");
        let Some(data) = art::data_dir(install.as_ref()) else {
            eprintln!("game not installed, skipping");
            return;
        };
        let g = read(&data).unwrap();
        let p = g.passes.iter().find(|p| p.season == 2612).unwrap();
        assert_eq!((p.start.as_str(), p.end.as_str(), p.keys, p.total), ("2026-12-01", "2026-12-31", [1619, 1620], 150_000));
        assert_eq!(p.step, 5000);
        assert_eq!(p.milestones.each_ref().map(|m| (m.len(), m[0], m[29])), [
            (30, (1621, 1681), (1650, 1710)),
            (30, (1651, 1711), (1680, 1740)),
        ]);
        // hats count, pass keys don't
        assert!(g.counted.contains(&785) && !g.counted.contains(&1619));
        let s = |def, qty| Stack { instance: 1, def, qty };
        assert_eq!(g.total_items(&[s(785, 2), s(1619, 1)]), Some(3));
        assert_eq!(g.total_items(&[]), None);
    }
}
