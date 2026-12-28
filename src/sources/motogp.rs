//! The calendar and live timing behind motogp.com, for MotoGP, Moto2 and Moto3.

use serde_json::Value;

use super::{list, text, time, title_case};
use crate::{
    catalog::{self, Source},
    model::{Entry, Event, Status},
};

pub const LIVE_URL: &str =
    "https://api.motogp.pulselive.com/motogp/v1/timing-gateway/livetiming-lite";

pub fn events_url(year: i16) -> String {
    format!("https://api.motogp.pulselive.com/motogp/v1/events?seasonYear={year}")
}

/// The sessions of all three classes.
pub fn events(root: &Value) -> Vec<Event> {
    let mut out = Vec::new();
    for gp in list(root, "").iter().filter(|e| e["kind"] == "GP") {
        for b in list(gp, "/broadcasts")
            .iter()
            .filter(|b| b["type"] == "SESSION")
        {
            let class = text(b, "/category/acronym");
            let Some(league) =
                catalog::leagues().find(|l| matches!(l.source, Source::MotoGp(c) if c == class))
            else {
                continue;
            };
            let Some(start) = time(&text(b, "/date_start")) else {
                continue;
            };
            let short = text(b, "/shortname");
            let kind = match short.as_str() {
                "RAC" => "race",
                "SPR" => "sprint",
                s if s.starts_with('Q') || s == "SPQ" => "qualifying",
                _ => "practice",
            };
            // The names repeat in a weekend for each class, and an id is not always there.
            let gp_key = text(gp, "/timing_id");
            let season = text(gp, "/season/year");
            out.push(Event {
                id: format!("motogp:{season}-{gp_key}-{class}-{short}"),
                league: league.id.into(),
                sport: "motorsport".into(),
                name: text(b, "/name"),
                start,
                end: time(&text(b, "/date_end")).filter(|e| *e > start),
                status: match text(b, "/status").as_str() {
                    "CANCELLED" | "CANCELED" => Status::Cancelled,
                    _ => Status::Scheduled,
                },
                kind: kind.into(),
                group: title_case(&text(gp, "/name")),
                venue: text(gp, "/circuit/name"),
                live_key: format!("{gp_key}/{class}/{short}"),
                ..Default::default()
            });
        }
    }
    out
}

/// Puts the live timing on the event that it is about.
pub fn live(e: &Event, root: &Value) -> Option<Event> {
    let class = match text(root, "/head/category").as_str() {
        "MotoGP" => "MGP",
        "Moto2" => "MT2",
        "Moto3" => "MT3",
        _ => return None,
    };
    let key = format!(
        "{}/{class}/{}",
        text(root, "/head/event_id"),
        text(root, "/head/session_shortname")
    );
    if e.live_key != key {
        return None;
    }
    let mut out = e.clone();
    out.status = match text(root, "/head/session_status_id").as_str() {
        "F" => Status::Finished,
        // Not started: the calendar knows more.
        "N" => return None,
        _ => Status::Live,
    };
    // From now on, the timing says when the session ends.
    out.has_live = true;
    let mut riders: Vec<&Value> = root["rider"]
        .as_object()
        .map_or(vec![], |r| r.values().collect());
    riders.sort_by_key(|r| r["order"].as_i64().unwrap_or(i64::MAX));
    out.field = riders
        .into_iter()
        .map(|r| Entry {
            id: format!("motogp:{}", text(r, "/rider_id")),
            pos: text(r, "/pos"),
            name: format!(
                "{} {}",
                text(r, "/rider_name"),
                title_case(&text(r, "/rider_surname"))
            ),
            flag: String::new(),
            score: text(r, "/lap_time"),
            detail: Some(text(r, "/gap_first"))
                .filter(|g| !g.is_empty() && g != "0.000")
                .map_or(String::new(), |g| format!("+{g}")),
        })
        .collect();
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(file: &str) -> Value {
        let path = format!("{}/tests/data/{file}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn a_weekend_has_all_classes() {
        let all = events(&load("motogp_events.json"));
        assert_eq!(all.len(), 20);
        let gp = all
            .iter()
            .find(|e| e.league == "motogp/mgp" && e.kind == "race")
            .unwrap();
        assert_eq!(gp.group, "Grand Prix of Thailand");
        assert_eq!(Some(gp.start), time("2027-03-07T08:00:00Z"));
        let ids: std::collections::HashSet<_> = all.iter().map(|e| &e.id).collect();
        assert_eq!(ids.len(), all.len());
    }

    #[test]
    fn live_timing_changes_only_its_own_session() {
        let timing = load("motogp_live.json");
        let mut e = Event {
            live_key: "600/MGP/FP2".into(),
            ..Default::default()
        };
        let now = live(&e, &timing).unwrap();
        assert_eq!(now.status, Status::Finished);
        assert_eq!(now.field[0].name, "Fabio Quartararo");
        e.live_key = "600/MGP/RAC".into();
        assert!(live(&e, &timing).is_none());
    }

    #[test]
    fn other_classes_and_states() {
        let b = |class: &str, date: &str| {
            serde_json::json!({"type": "SESSION", "category": {"acronym": class}, "shortname": "RAC",
                "date_start": date, "status": "CANCELLED"})
        };
        let day = "2027-03-07T08:00:00+0000";
        let root = serde_json::json!([{"kind": "GP", "timing_id": "600",
            "broadcasts": [b("MT2", day), b("OLD", day), b("MT3", "")]}]);
        let all = events(&root);
        assert_eq!((all.len(), all[0].status), (1, Status::Cancelled));

        let state = |category: &str, class: &str, state: &str| {
            let e = Event {
                live_key: format!("600/{class}/RAC"),
                ..Default::default()
            };
            let root = serde_json::json!({"head": {"category": category, "event_id": "600",
                "session_shortname": "RAC", "session_status_id": state}});
            live(&e, &root).map(|e| e.status)
        };
        assert_eq!(state("Moto2", "MT2", "S"), Some(Status::Live));
        assert_eq!(state("Moto3", "MT3", "F"), Some(Status::Finished));
        assert_eq!(state("Moto3", "MT3", "N"), None);
        assert_eq!(state("MotoE", "MTE", "S"), None);
    }
}
