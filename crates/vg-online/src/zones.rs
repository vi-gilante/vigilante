//! Zones: players who are close share one. Two players closer than `MERGE` are in one zone, and
//! stay in it (a chain of such pairs counts) until they are further apart than `SPLIT`: the gap
//! between the two stops a zone from flapping when two players walk about at the edge.

/// Metres: closer than this, two players share a zone.
pub const MERGE: f32 = 100.0;
/// Metres: a pair that shared a zone is split only past this.
pub const SPLIT: f32 = 160.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Zone {
    /// The lowest player id in it: the same while that player stays.
    pub id: u32,
    pub members: Vec<u32>,
    /// The centre of its players, where the zone's stand-in player is put.
    pub anchor: [f32; 3],
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

#[derive(Default)]
pub struct Zones {
    /// Pairs (low id, high id) that shared a zone at the last look.
    together: Vec<(u32, u32)>,
}

impl Zones {
    /// The zones of `players` (id, position), biggest first, then the lowest id.
    pub fn update(&mut self, players: &[(u32, [f32; 3])]) -> Vec<Zone> {
        let n = players.len();
        let mut parent: Vec<usize> = (0..n).collect();
        fn find(p: &mut [usize], mut i: usize) -> usize {
            while p[i] != i {
                p[i] = p[p[i]];
                i = p[i];
            }
            i
        }
        let mut now = Vec::new();
        for i in 0..n {
            for j in i + 1..n {
                let (a, b) = (players[i].0.min(players[j].0), players[i].0.max(players[j].0));
                let d = distance(players[i].1, players[j].1);
                let was = self.together.contains(&(a, b));
                if d < MERGE || (was && d < SPLIT) {
                    now.push((a, b));
                    let (ra, rb) = (find(&mut parent, i), find(&mut parent, j));
                    if ra != rb {
                        parent[ra.max(rb)] = ra.min(rb);
                    }
                }
            }
        }
        self.together = now;
        let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
        for i in 0..n {
            let r = find(&mut parent, i);
            match groups.iter_mut().find(|g| g.0 == r) {
                Some(g) => g.1.push(i),
                None => groups.push((r, vec![i])),
            }
        }
        let mut zones: Vec<Zone> = groups
            .into_iter()
            .map(|(_, idx)| {
                let mut members: Vec<u32> = idx.iter().map(|&i| players[i].0).collect();
                members.sort_unstable();
                let mut anchor = [0f32; 3];
                for &i in &idx {
                    for (k, a) in anchor.iter_mut().enumerate() {
                        *a += players[i].1[k] / idx.len() as f32;
                    }
                }
                Zone { id: members[0], members, anchor }
            })
            .collect();
        zones.sort_by(|a, b| b.members.len().cmp(&a.members.len()).then(a.id.cmp(&b.id)));
        zones
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32) -> [f32; 3] {
        [x, 0.0, 0.0]
    }

    #[test]
    fn far_players_have_a_zone_each_and_near_ones_share() {
        let mut z = Zones::default();
        let zones = z.update(&[(0, at(0.0)), (1, at(50.0)), (2, at(1000.0))]);
        assert_eq!(zones.len(), 2);
        assert_eq!(zones[0].members, vec![0, 1]);
        assert_eq!(zones[0].id, 0);
        assert_eq!(zones[0].anchor, at(25.0));
        assert_eq!(zones[1].members, vec![2]);
    }

    #[test]
    fn a_chain_of_near_pairs_is_one_zone() {
        let mut z = Zones::default();
        let zones = z.update(&[(0, at(0.0)), (1, at(90.0)), (2, at(180.0))]);
        assert_eq!(zones.len(), 1);
        assert_eq!(zones[0].members, vec![0, 1, 2]);
    }

    #[test]
    fn a_zone_does_not_flap_between_merge_and_split() {
        let mut z = Zones::default();
        assert_eq!(z.update(&[(0, at(0.0)), (1, at(120.0))]).len(), 2, "never close: apart");
        assert_eq!(z.update(&[(0, at(0.0)), (1, at(80.0))]).len(), 1, "close: together");
        assert_eq!(z.update(&[(0, at(0.0)), (1, at(120.0))]).len(), 1, "between: stay together");
        assert_eq!(z.update(&[(0, at(0.0)), (1, at(170.0))]).len(), 2, "past the split: apart");
        assert_eq!(z.update(&[(0, at(0.0)), (1, at(120.0))]).len(), 2, "between again: stay apart");
    }

    #[test]
    fn nobody_is_no_zone_and_the_biggest_comes_first() {
        let mut z = Zones::default();
        assert!(z.update(&[]).is_empty());
        let zones = z.update(&[(0, at(0.0)), (5, at(5000.0)), (6, at(5010.0))]);
        assert_eq!(zones[0].members, vec![5, 6]);
        assert_eq!(zones[1].members, vec![0]);
    }
}
