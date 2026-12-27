//! What the tray shows, as a pure function of the agent's status (`GET /status`).

use serde::Deserialize;

/// The part of the agent's status the tray reads.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Status {
    pub connected: bool,
    pub computing: u32,
    pub completed: u64,
    pub paused_here: bool,
    pub power: u32,
    /// Installed for the whole computer (spec 0051): its power is not this person's to set.
    #[serde(default)]
    pub shared: bool,
    #[serde(default)]
    pub hold: Option<serde_json::Value>,
    #[serde(default)]
    pub control: Option<serde_json::Value>,
}

/// The icon's three looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// Filled hexagon: computing, or ready for work.
    Working,
    /// Outline: paused or holding back (someone uses the computer, a low battery, the
    /// network's owner).
    Holding,
    /// Faint outline: the agent does not answer.
    Absent,
}

#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub look: Look,
    /// The menu's first line and the tooltip.
    pub line: String,
    /// Whether the pause item reads "resume".
    pub paused: bool,
    pub power: Option<u32>,
    /// Whether the agent answers, so its items make sense.
    pub reachable: bool,
    /// Whether the power can be set here.
    pub may_set_power: bool,
}

/// The menu and icon for `status`, or for an agent that does not answer.
pub fn view(status: Option<&Status>) -> View {
    let Some(s) = status else {
        return View {
            look: Look::Absent,
            line: "Рояк: агентът не работи".into(),
            paused: false,
            power: None,
            reachable: false,
            may_set_power: false,
        };
    };
    let reason = s
        .hold
        .as_ref()
        .and_then(|h| h.get("reason"))
        .and_then(|r| r.as_str());
    let control = s
        .control
        .as_ref()
        .and_then(|c| c.get("state"))
        .and_then(|r| r.as_str());
    let (look, line) = if s.paused_here {
        (Look::Holding, "на пауза".to_owned())
    } else if reason == Some("user_active") {
        (Look::Holding, "изчаква: компютърът се ползва".to_owned())
    } else if reason == Some("screen_in_use") {
        (Look::Holding, "изчаква: програма държи екрана".to_owned())
    } else if reason == Some("metered") {
        (
            Look::Holding,
            "изчаква: връзката е с ограничен трафик".to_owned(),
        )
    } else if reason == Some("low_battery") {
        let charge = s
            .hold
            .as_ref()
            .and_then(|h| h.get("charge"))
            .and_then(|c| c.as_f64());
        (
            Look::Holding,
            match charge {
                Some(c) => format!("изчаква: батерията е {:.0} %", c * 100.0),
                None => "изчаква: батерията е ниска".to_owned(),
            },
        )
    } else if !s.connected {
        (Look::Holding, "свързва се…".to_owned())
    } else if let Some(state) = control.filter(|c| *c != "running") {
        let text = match state {
            "paused_by_owner" => "собственикът на мрежата е спрял устройството",
            "network_paused" => "мрежата е на пауза",
            "outside_hours" => "извън работното време на мрежата",
            "pending_approval" => "чака одобрение",
            _ => "спрян от мрежата",
        };
        (Look::Holding, text.to_owned())
    } else if s.computing > 0 {
        (
            Look::Working,
            format!(
                "изчислява · {} {} досега",
                s.completed,
                if s.completed == 1 {
                    "част"
                } else {
                    "части"
                }
            ),
        )
    } else {
        (Look::Working, "включен, чака работа".to_owned())
    };
    View {
        look,
        line: format!("Рояк: {line}"),
        paused: s.paused_here,
        power: Some(s.power),
        reachable: true,
        may_set_power: !s.shared,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn status(v: serde_json::Value) -> Status {
        let mut base = json!({
            "connected": true, "computing": 0, "completed": 7, "paused_here": false,
            "power": 75, "hold": null, "control": {"state": "running"},
            "setup": {"version": "0.1.0"}, "accepted": 7, "network_power": 100
        });
        for (k, val) in v.as_object().unwrap() {
            base[k] = val.clone();
        }
        serde_json::from_value(base).unwrap()
    }

    #[test]
    fn reads_the_agents_status() {
        let s = status(json!({}));
        assert_eq!((s.power, s.completed, s.connected), (75, 7, true));
    }

    #[test]
    fn each_state_has_its_line_and_look() {
        let cases = [
            (
                json!({"computing": 3}),
                Look::Working,
                "Рояк: изчислява · 7 части досега",
            ),
            (json!({}), Look::Working, "Рояк: включен, чака работа"),
            (
                json!({"paused_here": true}),
                Look::Holding,
                "Рояк: на пауза",
            ),
            (
                json!({"hold": {"reason": "user_active", "idle_s": 3, "needed_s": 300}}),
                Look::Holding,
                "Рояк: изчаква: компютърът се ползва",
            ),
            (
                json!({"hold": {"reason": "low_battery", "charge": 0.2}}),
                Look::Holding,
                "Рояк: изчаква: батерията е 20 %",
            ),
            (
                json!({"hold": {"reason": "screen_in_use"}}),
                Look::Holding,
                "Рояк: изчаква: програма държи екрана",
            ),
            (
                json!({"hold": {"reason": "metered"}}),
                Look::Holding,
                "Рояк: изчаква: връзката е с ограничен трафик",
            ),
            (
                json!({"connected": false}),
                Look::Holding,
                "Рояк: свързва се…",
            ),
            (
                json!({"control": {"state": "outside_hours", "resumes_at": null}}),
                Look::Holding,
                "Рояк: извън работното време на мрежата",
            ),
        ];
        for (v, look, line) in cases {
            let got = view(Some(&status(v.clone())));
            assert_eq!((got.look, got.line.as_str()), (look, line), "{v}");
            assert!(got.reachable);
        }
        let paused = view(Some(&status(json!({"paused_here": true, "power": 50}))));
        assert!(paused.paused);
        assert_eq!(paused.power, Some(50));
        assert!(paused.may_set_power);
        assert!(!view(Some(&status(json!({"shared": true})))).may_set_power);
    }

    #[test]
    fn an_agent_that_does_not_answer() {
        let v = view(None);
        assert_eq!((v.look, v.reachable, v.power), (Look::Absent, false, None));
        assert_eq!(v.line, "Рояк: агентът не работи");
    }
}
