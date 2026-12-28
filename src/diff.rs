//! Compares the old and the new state of an event, and says what happened.

use crate::{
    clock::MINUTE,
    model::{Event, Moment, Side, Status},
};

/// Puts the new state on top of the old one. A source does not send everything each time.
pub fn merge(old: &Event, mut new: Event) -> Event {
    if new.field.is_empty() {
        new.field = old.field.clone();
    }
    if new.incidents.is_empty() && new.status != Status::Scheduled {
        new.incidents = old.incidents.clone();
    }
    for (a, b) in [
        (&mut new.tv, &old.tv),
        (&mut new.venue, &old.venue),
        (&mut new.round, &old.round),
        (&mut new.live_key, &old.live_key),
    ] {
        if a.is_empty() {
            a.clone_from(b);
        }
    }
    if new.session_start.is_none() {
        new.session_start = old.session_start;
    }
    // One source knows only the day, and an earlier answer had the time.
    if let (Some(day), None) = (&new.tbd, &old.tbd)
        && !new.has_live
        && (day_start(day) - old.start).abs() < 36 * 60 * MINUTE
    {
        new.tbd = None;
        new.start = old.start;
    }
    new.leader = match sole_leader(&new) {
        Some(l) if new.status == Status::Live => l.to_owned(),
        _ => old.leader.clone(),
    };
    new.seq = old.seq;
    new
}

fn day_start(day: &str) -> i64 {
    crate::sources::time(&format!("{day}T12:00:00")).unwrap_or(0)
}

/// The first of the leaderboard, if nobody shares the place.
fn sole_leader(e: &Event) -> Option<&str> {
    let races = matches!(e.kind.as_str(), "race" | "sprint");
    if !(e.is_golf() || races) {
        return None;
    }
    let first = e.field.first()?;
    (first.pos == "1").then_some(first.name.as_str())
}

/// `new` is already merged with `old`.
pub fn moments(old: &Event, new: &Event, now: i64) -> Vec<Moment> {
    let mut out = Vec::new();
    let mut add = |kind: &str, title: String, text: String| {
        out.push(Moment {
            seq: 0,
            event: new.id.clone(),
            kind: kind.into(),
            title,
            text,
            at: now,
        });
    };
    let name = title(new);
    let place = place(new);
    let was_live = old.status == Status::Live;
    let is_live = new.status == Status::Live;
    // Without a live source, the score comes some hours after the end. The end is news then.
    let scored = |e: &Event| e.home.as_ref().is_none_or(|h| !h.score.is_empty());
    let done = |e: &Event| e.status == Status::Finished && scored(e);
    let ended = done(new) && !done(old);

    // An old event that comes late (the server was off) is not news.
    let last = new.end.map_or(new.start, |e| e + 24 * 60 * MINUTE);
    if now - last > 24 * 60 * MINUTE {
        return out;
    }

    // Changes of the plan
    if new.status != old.status {
        match new.status {
            Status::Postponed => add("change", format!("Postponed: {name}"), place.clone()),
            Status::Cancelled => add("change", format!("Cancelled: {name}"), place.clone()),
            _ => {}
        }
    }
    if new.status == Status::Scheduled
        && old.status == Status::Scheduled
        && old.tbd.is_none()
        && new.tbd.is_none()
        && (new.start - old.start).abs() >= 5 * MINUTE
        && new.start > now
    {
        // The client writes the new time in the time zone of the phone.
        add("change", format!("New start time: {name}"), place.clone());
    }

    // Start, and the start of each golf round
    if is_live && matches!(old.status, Status::Scheduled | Status::Postponed) {
        if new.is_golf() {
            add(
                "start",
                format!("Round {} started", new.period.max(1)),
                name.clone(),
            );
        } else {
            let what = if new.home.is_some() {
                "Game started"
            } else {
                "Started"
            };
            add("start", format!("{what}: {name}"), place.clone());
        }
    } else if new.is_golf() && was_live && is_live && !new.paused {
        if new.period > old.period {
            add(
                "start",
                format!("Round {} started", new.period),
                name.clone(),
            );
        } else if old.paused {
            add(
                "start",
                format!("Play started again, round {}", new.period),
                name.clone(),
            );
        }
    }

    // Goals and points. In basketball there are too many.
    if new.sport != "basketball"
        && new.sport != "tennis"
        && new.has_live
        // Not the full score of a game that ended while the server was off
        && (is_live || ended && was_live)
        && let (Some(h), Some(a), Some(oh), Some(oa)) = (&new.home, &new.away, &old.home, &old.away)
    {
        for (side, before, home) in [(h, oh, true), (a, oa, false)] {
            let (n, o) = (points(side), points(before));
            if n > o {
                let title = match new.sport.as_str() {
                    "soccer" | "hockey" => format!("Goal! {}", side.name),
                    _ => format!("{} +{}", side.name, n - o),
                };
                add("score", title, score_line(new, h, a, scorer(new, home)));
            } else if n < o && new.sport == "soccer" {
                let line = score_line(new, h, a, None);
                add("score", format!("Goal cancelled: {}", side.name), line);
            }
        }
        for (side, home) in [(h, true), (a, false)] {
            let reds = |e: &Event| {
                e.incidents
                    .iter()
                    .filter(|i| i.kind == "red" && i.home == home)
                    .count()
            };
            if reds(new) > reds(old) {
                let card = new.incidents.iter().rev();
                let mut card = card.filter(|i| i.kind == "red" && i.home == home);
                let who = card.next().map(|i| format!("{} {}", i.player, i.clock));
                add(
                    "red_card",
                    format!("Red card: {}", side.name),
                    score_line(new, h, a, who),
                );
            }
        }
    }

    // The end of a half, quarter, set or golf round
    if was_live && is_live && !ended {
        let line = match (&new.home, &new.away) {
            (Some(h), Some(a)) => score_line(new, h, a, None),
            _ => leaders(new),
        };
        if new.paused && !old.paused {
            let what = if new.is_golf() {
                format!("End of round {}: {name}", new.period)
            } else if new.sport == "soccer" && new.period <= 1 {
                "Half-time".into()
            } else {
                new.clock.clone()
            };
            add("period", what, line);
        } else if new.sport == "tennis" && new.period > old.period {
            add("period", format!("Set {} finished", old.period), line);
        }
    }

    if is_live
        && !new.leader.is_empty()
        && !old.leader.is_empty()
        && new.leader != old.leader
        && let Some(first) = new.field.first()
    {
        let score = if new.is_golf() {
            format!(" at {}", first.score)
        } else {
            String::new()
        };
        add(
            "leader",
            format!("{} leads{score}", new.leader),
            name.clone(),
        );
    }

    if ended {
        match (&new.home, &new.away) {
            (Some(h), Some(a)) => {
                add(
                    "end",
                    format!("Finished: {name}"),
                    score_line(new, h, a, None),
                );
            }
            _ => add("end", format!("Finished: {name}"), leaders(new)),
        }
    }
    out
}

pub fn title(e: &Event) -> String {
    match (&e.home, &e.away) {
        (Some(h), Some(a)) => format!("{} - {}", h.name, a.name),
        _ if e.group.is_empty() || e.group == e.name => e.name.clone(),
        _ => format!("{} - {}", e.group, e.name),
    }
}

fn place(e: &Event) -> String {
    let league = crate::catalog::league(&e.league).map_or("", |l| l.name);
    [league, &e.venue]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn points(s: &Side) -> i64 {
    s.score.parse().unwrap_or(0)
}

fn score_line(e: &Event, h: &Side, a: &Side, extra: Option<String>) -> String {
    let mut s = format!("{} {} - {} {}", h.name, h.score, a.score, a.name);
    if let Some(x) = extra {
        s += &format!(" · {}", x.trim());
    } else if e.status == Status::Live && !e.clock.is_empty() {
        s += &format!(" · {}", e.clock);
    }
    s
}

/// Who scored last for this side, as in `Cole Palmer 23'`.
fn scorer(e: &Event, home: bool) -> Option<String> {
    let goal =
        e.incidents.iter().rev().find(|i| {
            i.home == home && matches!(i.kind.as_str(), "goal" | "own_goal" | "penalty")
        })?;
    let kind = match goal.kind.as_str() {
        "own_goal" => " (own goal)",
        "penalty" => " (penalty)",
        _ => "",
    };
    Some(format!("{} {}{kind}", goal.player, goal.clock))
}

fn leaders(e: &Event) -> String {
    let top: Vec<String> = e
        .field
        .iter()
        .take(3)
        .map(|x| {
            format!("{} {} {}", x.pos, x.name, x.score)
                .trim()
                .to_owned()
        })
        .collect();
    top.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Entry, Incident};

    fn game(status: Status, home: &str, away: &str) -> Event {
        let side = |name: &str, score: &str| {
            Some(Side {
                name: name.into(),
                score: score.into(),
                ..Default::default()
            })
        };
        Event {
            id: "espn:1".into(),
            league: "soccer/eng.1".into(),
            sport: "soccer".into(),
            start: 1_000_000,
            status,
            home: side("Chelsea", home),
            away: side("Arsenal", away),
            has_live: true,
            period: 1,
            ..Default::default()
        }
    }

    fn kinds(old: &Event, new: Event) -> Vec<(String, String, String)> {
        let new = merge(old, new);
        let list = moments(old, &new, 1_500_000).into_iter();
        list.map(|m| (m.kind, m.title, m.text)).collect()
    }

    #[test]
    fn a_match_from_start_to_end() {
        let pre = game(Status::Scheduled, "0", "0");
        let live = game(Status::Live, "0", "0");
        assert_eq!(
            kinds(&pre, live.clone())[0].1,
            "Game started: Chelsea - Arsenal"
        );
        assert!(kinds(&live, live.clone()).is_empty());

        let mut goal = game(Status::Live, "1", "0");
        goal.incidents = vec![Incident {
            clock: "23'".into(),
            kind: "goal".into(),
            home: true,
            player: "Cole Palmer".into(),
        }];
        let m = kinds(&live, goal.clone());
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].1, "Goal! Chelsea");
        assert_eq!(m[0].2, "Chelsea 1 - 0 Arsenal · Cole Palmer 23'");

        assert_eq!(kinds(&goal, live.clone())[0].1, "Goal cancelled: Chelsea");

        let mut half = goal.clone();
        half.paused = true;
        half.clock = "HT".into();
        assert_eq!(kinds(&goal, half.clone())[0].1, "Half-time");
        assert_eq!(kinds(&half, game(Status::Finished, "1", "0"))[0].0, "end");
    }

    #[test]
    fn a_goal_and_the_end_in_one_step_give_two_moments() {
        let m = kinds(
            &game(Status::Live, "0", "0"),
            game(Status::Finished, "0", "1"),
        );
        assert_eq!(
            m.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(),
            ["score", "end"]
        );
    }

    #[test]
    fn an_old_result_is_not_news() {
        let old = game(Status::Scheduled, "0", "0");
        let new = game(Status::Finished, "2", "1");
        assert!(moments(&old, &new, new.start + 3 * 86_400_000).is_empty());
        let m = kinds(&old, new);
        assert_eq!(m.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(), ["end"]);
    }

    #[test]
    fn a_match_that_does_not_take_place_is_a_change() {
        let old = game(Status::Scheduled, "", "");
        let title = |s| kinds(&old, game(s, "", ""))[0].1.clone();
        assert_eq!(title(Status::Postponed), "Postponed: Chelsea - Arsenal");
        assert_eq!(title(Status::Cancelled), "Cancelled: Chelsea - Arsenal");
    }

    #[test]
    fn cards_and_special_goals() {
        let incident = |kind: &str, home| Incident {
            clock: "60'".into(),
            kind: kind.into(),
            home,
            player: "A".into(),
        };
        let live = game(Status::Live, "0", "0");
        let mut red = live.clone();
        red.incidents = vec![incident("red", false)];
        let m = kinds(&live, red.clone());
        assert_eq!((m.len(), m[0].1.as_str()), (1, "Red card: Arsenal"));
        assert!(m[0].2.ends_with("A 60'"));
        let mut own = game(Status::Live, "1", "0");
        own.incidents = vec![incident("red", false), incident("own_goal", true)];
        let m = kinds(&red, own);
        assert_eq!(m.len(), 1, "the card is not announced again");
        assert!(m[0].2.ends_with("A 60' (own goal)"));
    }

    #[test]
    fn a_football_score_says_the_points() {
        let nfl = |h: &str| Event {
            sport: "football".into(),
            ..game(Status::Live, h, "3")
        };
        assert_eq!(kinds(&nfl("7"), nfl("14"))[0].1, "Chelsea +7");
    }

    #[test]
    fn a_source_with_only_the_day_does_not_remove_the_time() {
        let old = Event {
            start: crate::sources::time("2027-01-21T20:00Z").unwrap(),
            has_live: false,
            ..game(Status::Scheduled, "", "")
        };
        let day = |d: &str| Event {
            start: 0,
            tbd: Some(d.into()),
            ..old.clone()
        };
        let same = merge(&old, day("2027-01-21"));
        assert_eq!((same.start, same.tbd), (old.start, None));
        assert!(merge(&old, day("2027-02-21")).tbd.is_some(), "a new day");
    }

    #[test]
    fn a_new_time_is_a_change() {
        let old = Event {
            start: 9_000_000,
            ..game(Status::Scheduled, "0", "0")
        };
        let new = Event {
            start: 9_900_000,
            ..old.clone()
        };
        assert_eq!(kinds(&old, new)[0].0, "change");
    }

    fn golf(period: i64, paused: bool, top: &[(&str, &str, &str)]) -> Event {
        let entry = |&(pos, name, score): &(&str, &str, &str)| Entry {
            pos: pos.into(),
            name: name.into(),
            score: score.into(),
            ..Default::default()
        };
        Event {
            sport: "golf".into(),
            name: "The Sentry".into(),
            kind: "tournament".into(),
            start: 1_000_000,
            status: Status::Live,
            period,
            paused,
            field: top.iter().map(entry).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn golf_rounds_and_leaders() {
        let mut a = golf(1, false, &[("1", "Rory", "-5"), ("2", "Scottie", "-4")]);
        a = merge(&a.clone(), a);
        assert_eq!(a.leader, "Rory");
        // A tie does not end the lead, so the same leader is not announced again.
        let tie = merge(
            &a,
            golf(1, false, &[("T1", "Rory", "-5"), ("T1", "Scottie", "-5")]),
        );
        assert!(moments(&a, &tie, 1_100_000).is_empty());
        let m = kinds(
            &tie,
            golf(1, false, &[("1", "Scottie", "-6"), ("2", "Rory", "-5")]),
        );
        assert_eq!(m[0].1, "Scottie leads at -6");

        let pause = merge(&a, golf(1, true, &[("1", "Rory", "-5")]));
        assert_eq!(
            moments(&a, &pause, 1_100_000)[0].title,
            "End of round 1: The Sentry"
        );
        assert_eq!(kinds(&pause, golf(2, false, &[]))[0].1, "Round 2 started");
        assert_eq!(
            kinds(&pause, golf(1, false, &[]))[0].1,
            "Play started again, round 1"
        );
    }

    #[test]
    fn a_golf_round_a_tennis_set_and_a_penalty() {
        let golf = |status| Event {
            sport: "golf".into(),
            name: "The Open".into(),
            home: None,
            away: None,
            ..game(status, "", "")
        };
        let m = kinds(&golf(Status::Scheduled), golf(Status::Live));
        assert_eq!(
            (m[0].1.as_str(), m[0].2.as_str()),
            ("Round 1 started", "The Open")
        );

        let tennis = |period| Event {
            sport: "tennis".into(),
            period,
            ..game(Status::Live, "1", "0")
        };
        let m = kinds(&tennis(1), tennis(2));
        assert_eq!((m.len(), m[0].1.as_str()), (1, "Set 1 finished"));

        let mut goal = game(Status::Live, "1", "0");
        goal.incidents = vec![Incident {
            clock: "9'".into(),
            kind: "penalty".into(),
            home: true,
            player: "A".into(),
        }];
        let m = kinds(&game(Status::Live, "0", "0"), goal);
        assert!(m[0].2.ends_with("A 9' (penalty)"));
    }

    #[test]
    fn a_quarter_and_the_first_place_of_a_race() {
        let mut end = Event {
            sport: "basketball".into(),
            clock: "End of 1st".into(),
            ..game(Status::Live, "20", "18")
        };
        let old = end.clone();
        end.paused = true;
        assert_eq!(kinds(&old, end)[0].1, "End of 1st");

        let race = |who: &str| Event {
            sport: "motorsport".into(),
            group: "Monaco".into(),
            kind: "race".into(),
            name: "Race".into(),
            leader: who.into(),
            field: vec![Entry {
                name: who.into(),
                pos: "1".into(),
                ..Default::default()
            }],
            home: None,
            away: None,
            ..game(Status::Live, "", "")
        };
        let m = kinds(&race("A"), race("B"));
        assert_eq!(
            (m[0].1.as_str(), m[0].2.as_str()),
            ("B leads", "Monaco - Race")
        );
    }
}
