//! Tests for `opd1_core::party::detect_parties` — CLAUDE.md's "Party
//! detection": likely (most recent match shared, same team) vs confirmed
//! (last two shared, or the same `partyId` in any shared match, R218), linked
//! transitively, the user's own party never marked.

use std::collections::{HashMap, HashSet};

use opd1_core::model::{PartyMark, Team};
use opd1_core::party::{detect_parties, SharedRef};

fn r(match_id: &str, team: Option<&str>, party: Option<&str>) -> Option<SharedRef> {
    Some(SharedRef {
        match_id: match_id.to_string(),
        team_id: team.map(str::to_string),
        party_id: party.map(str::to_string),
    })
}

/// A shorthand for a player's last two matches (newest first).
fn recent(entries: &[(&str, [Option<SharedRef>; 2])]) -> HashMap<String, [Option<SharedRef>; 2]> {
    entries
        .iter()
        .map(|(p, refs)| (p.to_string(), refs.clone()))
        .collect()
}

fn players(ids: &[&str], team: Team) -> Vec<(String, Team)> {
    ids.iter().map(|p| (p.to_string(), team)).collect()
}

fn no_party() -> HashSet<String> {
    HashSet::new()
}

fn likely(group: u8) -> PartyMark {
    PartyMark {
        group,
        confirmed: false,
    }
}

fn confirmed(group: u8) -> PartyMark {
    PartyMark {
        group,
        confirmed: true,
    }
}

#[test]
fn party_one_shared_is_likely() {
    let recent = recent(&[
        (
            "a",
            [r("m1", Some("Blue"), None), r("x1", Some("Red"), None)],
        ),
        (
            "b",
            [r("m1", Some("Blue"), None), r("y1", Some("Blue"), None)],
        ),
        (
            "c",
            [r("m9", Some("Blue"), None), r("x1", Some("Red"), None)],
        ),
    ]);
    let marks = detect_parties(
        &players(&["a", "b", "c"], Team::Enemy),
        &recent,
        &no_party(),
    );
    assert_eq!(marks.get("a"), Some(&likely(0)));
    assert_eq!(marks.get("b"), Some(&likely(0)));
    assert_eq!(
        marks.get("c"),
        None,
        "sharing only an older match is no link"
    );
    assert_eq!(marks.len(), 2);
}

#[test]
fn party_two_shared_is_confirmed() {
    let recent = recent(&[
        (
            "a",
            [r("m2", Some("Red"), None), r("m1", Some("Blue"), None)],
        ),
        (
            "b",
            [r("m2", Some("Red"), None), r("m1", Some("Blue"), None)],
        ),
    ]);
    let marks = detect_parties(&players(&["a", "b"], Team::Ally), &recent, &no_party());
    assert_eq!(marks.get("a"), Some(&confirmed(0)));
    assert_eq!(marks.get("b"), Some(&confirmed(0)));
}

#[test]
fn party_two_shared_needs_the_same_team_in_both() {
    // Both matches shared, but the older one on opposite teams: only the
    // most recent one counts as together, so it stays likely.
    let recent = recent(&[
        (
            "a",
            [r("m2", Some("Red"), None), r("m1", Some("Blue"), None)],
        ),
        (
            "b",
            [r("m2", Some("Red"), None), r("m1", Some("Red"), None)],
        ),
    ]);
    let marks = detect_parties(&players(&["a", "b"], Team::Ally), &recent, &no_party());
    assert_eq!(marks.get("a"), Some(&likely(0)));
    assert_eq!(marks.get("b"), Some(&likely(0)));
}

#[test]
fn party_same_party_id_one_game_is_confirmed() {
    let recent = recent(&[
        ("a", [r("m1", Some("Blue"), Some("party-7")), None]),
        (
            "b",
            [
                r("m1", Some("Blue"), Some("party-7")),
                r("zz", Some("Red"), None),
            ],
        ),
    ]);
    let marks = detect_parties(&players(&["a", "b"], Team::Enemy), &recent, &no_party());
    assert_eq!(marks.get("a"), Some(&confirmed(0)));
    assert_eq!(marks.get("b"), Some(&confirmed(0)));
}

#[test]
fn party_different_party_id_one_game_stays_likely() {
    let recent = recent(&[
        ("a", [r("m1", Some("Blue"), Some("party-7")), None]),
        ("b", [r("m1", Some("Blue"), Some("party-8")), None]),
        // An empty party id is no evidence either.
        ("c", [r("m5", Some("Red"), Some("")), None]),
        ("d", [r("m5", Some("Red"), Some("")), None]),
    ]);
    let marks = detect_parties(
        &players(&["a", "b", "c", "d"], Team::Enemy),
        &recent,
        &no_party(),
    );
    assert_eq!(marks.get("a"), Some(&likely(0)));
    assert_eq!(marks.get("b"), Some(&likely(0)));
    assert_eq!(marks.get("c"), Some(&likely(1)));
    assert_eq!(marks.get("d"), Some(&likely(1)));
}

#[test]
fn party_transitive_group() {
    // a–b confirmed (two shared), b–c likely (b's newest also shared with
    // c): one group a–b–c, likely because one of its links is. d–e are a
    // second group, colored after the first in roster order.
    let recent = recent(&[
        ("d", [r("m7", Some("Red"), Some("p")), None]),
        (
            "a",
            [r("m2", Some("Blue"), None), r("m1", Some("Blue"), None)],
        ),
        (
            "b",
            [r("m2", Some("Blue"), None), r("m1", Some("Blue"), None)],
        ),
        (
            "c",
            [r("m2", Some("Blue"), None), r("m0", Some("Red"), None)],
        ),
        ("e", [r("m7", Some("Red"), Some("p")), None]),
    ]);
    let marks = detect_parties(
        &players(&["a", "b", "c", "d", "e"], Team::Enemy),
        &recent,
        &no_party(),
    );
    for p in ["a", "b", "c"] {
        assert_eq!(marks.get(p), Some(&likely(0)), "{p}");
    }
    for p in ["d", "e"] {
        assert_eq!(marks.get(p), Some(&confirmed(1)), "{p}");
    }
}

#[test]
fn party_deathmatch_no_team() {
    // Deathmatch has no teams (team_id None): the same match is enough.
    let recent = recent(&[
        ("a", [r("dm1", None, None), r("m1", Some("Blue"), None)]),
        ("b", [r("dm1", None, None), r("m1", Some("Blue"), None)]),
        ("c", [r("dm1", None, None), r("m3", Some("Red"), None)]),
    ]);
    let marks = detect_parties(&players(&["a", "b", "c"], Team::Ally), &recent, &no_party());
    // a–b share both games -> confirmed; c only the deathmatch -> likely,
    // which makes the whole group likely.
    for p in ["a", "b", "c"] {
        assert_eq!(marks.get(p), Some(&likely(0)), "{p}");
    }

    let only_ab = recent_of(&["a", "b"], &recent);
    let marks = detect_parties(&players(&["a", "b"], Team::Ally), &only_ab, &no_party());
    assert_eq!(marks.get("a"), Some(&confirmed(0)));

    // A team match and a deathmatch are never "the same team".
    let mixed = self::recent(&[
        ("a", [r("m1", None, None), None]),
        ("b", [r("m1", Some("Blue"), None), None]),
    ]);
    let marks = detect_parties(&players(&["a", "b"], Team::Ally), &mixed, &no_party());
    assert!(marks.is_empty());
}

fn recent_of(
    ids: &[&str],
    all: &HashMap<String, [Option<SharedRef>; 2]>,
) -> HashMap<String, [Option<SharedRef>; 2]> {
    ids.iter()
        .map(|p| (p.to_string(), all[*p].clone()))
        .collect()
}

#[test]
fn party_different_team_not_linked() {
    // Opponents in the shared match, with no party id in common: no link.
    let recent = recent(&[
        (
            "a",
            [
                r("m1", Some("Blue"), Some("p1")),
                r("m0", Some("Blue"), None),
            ],
        ),
        (
            "b",
            [
                r("m1", Some("Red"), Some("p2")),
                r("m0", Some("Blue"), None),
            ],
        ),
    ]);
    let marks = detect_parties(&players(&["a", "b"], Team::Enemy), &recent, &no_party());
    assert!(marks.is_empty(), "opponents in the shared match: {marks:?}");
}

#[test]
fn party_same_party_id_on_opposite_sides_is_confirmed() {
    // R218, from a real capture: a duo's newest match was a custom game
    // they played as a 1v1 — opposite sides, one party id. The party id
    // says they queued together.
    let recent = recent(&[
        (
            "a",
            [
                r("custom", Some("Blue"), Some("p")),
                r("m0", Some("Blue"), Some("q")),
            ],
        ),
        (
            "b",
            [
                r("custom", Some("Red"), Some("p")),
                r("m9", Some("Red"), None),
            ],
        ),
    ]);
    let marks = detect_parties(&players(&["a", "b"], Team::Enemy), &recent, &no_party());
    assert_eq!(marks.get("a"), Some(&confirmed(0)));
    assert_eq!(marks.get("b"), Some(&confirmed(0)));
}

#[test]
fn party_warm_up_deathmatch_in_between_is_confirmed() {
    // R218: a played a solo warm-up Deathmatch after the comp game the two
    // played as a party, so their newest matches differ; the party id in
    // the match they share still links them.
    let recent = recent(&[
        (
            "a",
            [
                r("dm", None, Some("solo")),
                r("comp", Some("Blue"), Some("p")),
            ],
        ),
        (
            "b",
            [
                r("comp", Some("Blue"), Some("p")),
                r("older", Some("Red"), None),
            ],
        ),
        // Same shape without the party id: no evidence, no link.
        ("c", [r("dm2", None, None), r("comp2", Some("Red"), None)]),
        (
            "d",
            [
                r("comp2", Some("Red"), None),
                r("older2", Some("Red"), None),
            ],
        ),
    ]);
    let marks = detect_parties(
        &players(&["a", "b", "c", "d"], Team::Ally),
        &recent,
        &no_party(),
    );
    assert_eq!(marks.get("a"), Some(&confirmed(0)));
    assert_eq!(marks.get("b"), Some(&confirmed(0)));
    assert_eq!(marks.get("c"), None);
    assert_eq!(marks.get("d"), None);
}

#[test]
fn party_trio_and_two_duos_on_one_screen() {
    // A trio and a duo on the enemy team, two duos on the ally team: each
    // group is found on its own, with its own color, in roster order.
    let pid = |m: &str, t: &str, p: &str| r(m, Some(t), Some(p));
    let recent = recent(&[
        ("e1", [pid("t", "Red", "trio"), None]),
        ("e2", [pid("d", "Blue", "duo"), None]),
        ("e3", [pid("t", "Red", "trio"), None]),
        ("e4", [pid("d", "Blue", "duo"), None]),
        ("e5", [pid("t", "Red", "trio"), None]),
        ("a1", [pid("x", "Red", "x1"), None]),
        ("a2", [pid("y", "Blue", "y1"), None]),
        ("a3", [pid("x", "Red", "x1"), None]),
        ("a4", [pid("y", "Blue", "y1"), None]),
        ("a5", [pid("z", "Blue", "solo"), None]),
    ]);
    let mut roster = players(&["e1", "e2", "e3", "e4", "e5"], Team::Enemy);
    roster.extend(players(&["a1", "a2", "a3", "a4", "a5"], Team::Ally));
    let marks = detect_parties(&roster, &recent, &no_party());
    for p in ["e1", "e3", "e5"] {
        assert_eq!(marks.get(p), Some(&confirmed(0)), "{p}");
    }
    for p in ["e2", "e4"] {
        assert_eq!(marks.get(p), Some(&confirmed(1)), "{p}");
    }
    for p in ["a1", "a3"] {
        assert_eq!(marks.get(p), Some(&confirmed(2)), "{p}");
    }
    for p in ["a2", "a4"] {
        assert_eq!(marks.get(p), Some(&confirmed(3)), "{p}");
    }
    assert_eq!(marks.get("a5"), None);
}

#[test]
fn party_opposite_live_teams_not_linked() {
    // Together last game, on opposite sides now: not a party right now.
    let recent = recent(&[
        ("a", [r("m1", Some("Blue"), Some("p")), None]),
        ("b", [r("m1", Some("Blue"), Some("p")), None]),
    ]);
    let roster = vec![
        ("a".to_string(), Team::Ally),
        ("b".to_string(), Team::Enemy),
    ];
    assert!(detect_parties(&roster, &recent, &no_party()).is_empty());

    // Not even through a party id in an older shared match (R218).
    let older = self::recent(&[
        (
            "a",
            [r("m2", Some("Red"), None), r("m1", Some("Blue"), Some("p"))],
        ),
        (
            "b",
            [
                r("m3", Some("Blue"), None),
                r("m1", Some("Blue"), Some("p")),
            ],
        ),
    ]);
    assert!(detect_parties(&roster, &older, &no_party()).is_empty());
}

#[test]
fn party_unknown_history_is_no_link() {
    // A player whose recent matches aren't known (not synced, or details
    // missing) links with nobody.
    let recent = recent(&[
        ("a", [r("m1", Some("Blue"), None), None]),
        ("b", [None, r("m1", Some("Blue"), None)]),
    ]);
    let marks = detect_parties(&players(&["a", "b", "c"], Team::Ally), &recent, &no_party());
    assert!(marks.is_empty());
}

#[test]
fn self_party_never_marked() {
    // The user ("me") and their party member ("duo") share their last two
    // games with "x": x must not be linked through them, and neither of
    // them gets a stripe.
    let recent = recent(&[
        (
            "me",
            [
                r("m2", Some("Blue"), Some("p")),
                r("m1", Some("Red"), Some("p")),
            ],
        ),
        (
            "duo",
            [
                r("m2", Some("Blue"), Some("p")),
                r("m1", Some("Red"), Some("p")),
            ],
        ),
        (
            "x",
            [
                r("m2", Some("Blue"), Some("p")),
                r("m1", Some("Red"), Some("p")),
            ],
        ),
        ("y", [r("m4", Some("Red"), None), None]),
        ("z", [r("m4", Some("Red"), None), None]),
    ]);
    let self_party: HashSet<String> = ["me".to_string(), "duo".to_string()].into();
    let marks = detect_parties(
        &players(&["me", "duo", "x", "y", "z"], Team::Ally),
        &recent,
        &self_party,
    );
    assert_eq!(marks.get("me"), None);
    assert_eq!(marks.get("duo"), None);
    assert_eq!(marks.get("x"), None, "no link through the user's party");
    // Colors restart at 0 for the first group actually marked.
    assert_eq!(marks.get("y"), Some(&likely(0)));
    assert_eq!(marks.get("z"), Some(&likely(0)));
}

#[test]
fn a_group_keeps_its_colour_when_another_forms_above_it() {
    // Review L2: rows [X, A, B, Y]; {A, B} first (colour 0), then {X, Y}.
    use opd1_core::party::keep_party_colors;
    let mut previous = HashMap::new();
    let first: HashMap<String, PartyMark> = [("a", likely(0)), ("b", likely(0))]
        .map(|(p, m)| (p.to_string(), m))
        .into();
    let kept = keep_party_colors(first, &mut previous);
    assert_eq!(kept["a"].group, 0);

    let later: HashMap<String, PartyMark> = [
        ("x", likely(0)),
        ("a", likely(1)),
        ("b", likely(1)),
        ("y", likely(0)),
    ]
    .map(|(p, m)| (p.to_string(), m))
    .into();
    let kept = keep_party_colors(later.clone(), &mut previous);
    assert_eq!((kept["a"].group, kept["b"].group), (0, 0), "kept");
    assert_eq!((kept["x"].group, kept["y"].group), (1, 1), "the next free");
    // Stable from then on.
    assert_eq!(keep_party_colors(later, &mut previous), kept);

    // Nothing remembered: detection's own numbering.
    let mut fresh = HashMap::new();
    let plain: HashMap<String, PartyMark> = [("x", likely(0)), ("y", likely(0)), ("a", likely(1))]
        .map(|(p, m)| (p.to_string(), m))
        .into();
    assert_eq!(keep_party_colors(plain.clone(), &mut fresh), plain);
}
