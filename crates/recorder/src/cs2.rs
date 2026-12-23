//! Сообщения CS2 о ходе игры (Game State Integration). Игра сама шлёт их программам,
//! которые положили свой файл в её папку настроек; память игры никто не читает.

use serde::Deserialize;

pub const PORT: u16 = 47_815;

/// Своё убийство. В дуэльных режимах убийств много, хайлайтом серию не считаем.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kill {
    pub in_round: usize,
    pub counts: bool,
}

/// Файл настроек для игры. `token` отличает её сообщения от чужих.
pub fn config(token: &str) -> String {
    format!(
        r#""Klipin"
{{
    "uri" "http://127.0.0.1:{PORT}"
    "timeout" "2.0"
    "buffer" "0.0"
    "throttle" "0.1"
    "heartbeat" "30.0"
    "auth"
    {{
        "token" "{token}"
    }}
    "data"
    {{
        "provider" "1"
        "map" "1"
        "player_id" "1"
        "player_state" "1"
        "player_match_stats" "1"
    }}
}}
"#
    )
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Message {
    auth: Auth,
    provider: Provider,
    map: Option<Map>,
    player: Option<Player>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Auth {
    token: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Provider {
    steamid: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Map {
    name: String,
    mode: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Player {
    steamid: String,
    state: State,
    match_stats: Option<Stats>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct State {
    round_kills: usize,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Stats {
    kills: i64,
}

/// Режимы с раундами, где четыре убийства подряд это событие.
const ROUND_MODES: [&str; 3] = ["competitive", "casual", "scrimcomp2v2"];

pub struct Watcher {
    token: String,
    map: String,
    kills: Option<i64>,
}

impl Watcher {
    pub fn new(token: String) -> Self {
        Self { token, map: String::new(), kills: None }
    }

    /// Разбирает одно сообщение. `Some` — владелец кого-то убил.
    pub fn read(&mut self, body: &[u8]) -> Option<Kill> {
        let message: Message = serde_json::from_slice(body).ok()?;
        if message.auth.token != self.token {
            return None;
        }
        let Some(map) = message.map else {
            self.kills = None;
            return None;
        };
        if map.name != self.map {
            self.map = map.name;
            self.kills = None;
        }
        // После смерти игра шлёт того, за кем наблюдаешь: его убийства не наши.
        let player = message.player.filter(|p| !p.steamid.is_empty() && p.steamid == message.provider.steamid)?;
        let kills = player.match_stats?.kills;
        let before = self.kills.replace(kills)?;
        let in_round = player.state.round_kills;
        (kills > before).then(|| Kill { in_round, counts: ROUND_MODES.contains(&map.mode.as_str()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(token: &str, player: &str, mode: &str, kills: i64, round: usize) -> Vec<u8> {
        format!(
            r#"{{"provider":{{"name":"Counter-Strike: Global Offensive","appid":730,"steamid":"1"}},
            "map":{{"mode":"{mode}","name":"de_dust2","phase":"live","round":3}},
            "player":{{"steamid":"{player}","name":"x","activity":"playing","state":{{"health":100,"round_kills":{round}}},
            "match_stats":{{"kills":{kills},"assists":0,"deaths":1,"mvps":0,"score":5}}}},
            "auth":{{"token":"{token}"}}}}"#
        )
        .into_bytes()
    }

    #[test]
    fn own_kills_are_noticed_once() {
        let mut w = Watcher::new("t".into());
        assert_eq!(w.read(&message("t", "1", "competitive", 5, 0)), None);
        assert_eq!(w.read(&message("t", "1", "competitive", 6, 1)), Some(Kill { in_round: 1, counts: true }));
        assert_eq!(w.read(&message("t", "1", "competitive", 6, 1)), None);
        assert_eq!(w.read(&message("t", "1", "competitive", 8, 3)), Some(Kill { in_round: 3, counts: true }));
    }

    #[test]
    fn kills_of_the_watched_teammate_are_not_ours() {
        let mut w = Watcher::new("t".into());
        w.read(&message("t", "1", "competitive", 5, 0));
        assert_eq!(w.read(&message("t", "2", "competitive", 20, 2)), None);
        assert_eq!(w.read(&message("t", "2", "competitive", 21, 3)), None);
        assert_eq!(w.read(&message("t", "1", "competitive", 5, 0)), None);
    }

    #[test]
    fn a_new_match_does_not_start_with_a_kill() {
        let mut w = Watcher::new("t".into());
        w.read(&message("t", "1", "competitive", 20, 0));
        assert_eq!(w.read(br#"{"auth":{"token":"t"},"provider":{"steamid":"1"}}"#), None);
        assert_eq!(w.read(&message("t", "1", "competitive", 25, 0)), None);
        assert_eq!(w.read(&message("t", "1", "competitive", 0, 0)), None);
        assert!(w.read(&message("t", "1", "competitive", 1, 1)).is_some());
    }

    #[test]
    fn deathmatch_series_do_not_count() {
        let mut w = Watcher::new("t".into());
        w.read(&message("t", "1", "deathmatch", 1, 1));
        assert_eq!(w.read(&message("t", "1", "deathmatch", 9, 9)), Some(Kill { in_round: 9, counts: false }));
    }

    #[test]
    fn strangers_and_rubbish_are_ignored() {
        let mut w = Watcher::new("t".into());
        w.read(&message("t", "1", "competitive", 5, 0));
        assert_eq!(w.read(&message("чужой", "1", "competitive", 6, 1)), None);
        assert_eq!(w.read(b"not json"), None);
        assert_eq!(w.read(br#"{"auth":{"token":"t"},"map":7}"#), None);
    }
}
