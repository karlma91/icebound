use crate::{Error, StatusCode};
use icebound::{
    map::{DEFAULT_MAPS, SkateMap},
    race::{HZ, RULES, Verified, campaign_layout, community_id, community_source, layout},
};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

pub struct Boards {
    db: Connection,
    layouts: [String; DEFAULT_MAPS.len()],
}

impl Boards {
    pub fn new(db: Connection) -> rusqlite::Result<Self> {
        db.execute_batch(
            "
            PRAGMA foreign_keys=ON;
            CREATE TABLE IF NOT EXISTS guests (
                guest TEXT PRIMARY KEY, name TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS bests (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                guest TEXT NOT NULL REFERENCES guests(guest),
                course TEXT NOT NULL, rules INTEGER NOT NULL, layout TEXT NOT NULL,
                ticks INTEGER NOT NULL, replay BLOB NOT NULL,
                UNIQUE(guest,course,rules,layout)
            );
            CREATE INDEX IF NOT EXISTS standings ON bests(course,rules,layout,ticks,id);
            CREATE TABLE IF NOT EXISTS courses (
                id TEXT PRIMARY KEY, guest TEXT NOT NULL REFERENCES guests(guest),
                title TEXT NOT NULL, map BLOB NOT NULL, ticks INTEGER NOT NULL,
                rules INTEGER NOT NULL, updated INTEGER NOT NULL
            );
        ",
        )?;
        Ok(Self {
            db,
            layouts: std::array::from_fn(campaign_layout),
        })
    }

    pub fn name(&self, key: Option<&str>) -> Result<Option<String>, Error> {
        Ok(self
            .db
            .query_row("SELECT name FROM guests WHERE guest=?", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn rename(&self, key: &str, name: &str) -> Result<(), Error> {
        self.db.execute(
            "INSERT INTO guests VALUES(?,?) ON CONFLICT(guest) DO UPDATE SET name=excluded.name",
            [key, name],
        )?;
        Ok(())
    }

    pub fn publish(&self, key: &str, map: &SkateMap, run: &Verified) -> Result<Value, Error> {
        let data = serde_json::to_vec(map).map_err(crate::internal)?;
        let written = self.db.execute(
            "INSERT INTO courses(id,guest,title,map,ticks,rules,updated)
            VALUES(?,?,?,?,?,?,unixepoch())
            ON CONFLICT(id) DO UPDATE SET title=excluded.title,map=excluded.map,
            ticks=excluded.ticks,rules=excluded.rules,updated=excluded.updated
            WHERE courses.guest=excluded.guest",
            params![map.id, key, map.name, data, run.ticks, run.rules],
        )?;
        if written == 0 {
            return Err(Error(
                StatusCode::FORBIDDEN,
                "Only the original creator can update this course",
            ));
        }
        Ok(json!({"verified":true,"id":map.id,"ticks":run.ticks,"hz":HZ}))
    }

    pub fn courses(&self, key: Option<&str>) -> Result<Value, Error> {
        let mut stmt=self.db.prepare("SELECT c.id,c.title,g.name,c.ticks,c.guest IS ?1,c.map
            FROM courses c JOIN guests g USING(guest) WHERE c.rules=?2 ORDER BY c.updated DESC,c.id DESC")?;
        let rows=stmt.query_map(params![key,RULES],|r|Ok(json!({
            "id":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,"creator":r.get::<_,String>(2)?,
            "ticks":r.get::<_,u32>(3)?,"mine":r.get::<_,bool>(4)?,
            "map":serde_json::from_slice::<Value>(&r.get::<_,Vec<u8>>(5)?).unwrap_or(Value::Null),
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!({"courses":rows,"hz":HZ}))
    }

    /// The current published map behind a community leaderboard id.
    pub fn community_map(&self, id: &str) -> Result<SkateMap, Error> {
        let missing = Error(StatusCode::NOT_FOUND, "Unknown course");
        let (course, _) = community_source(id).ok_or(missing)?;
        let data = self.course(course)?;
        let map: SkateMap = serde_json::from_slice(&data).map_err(crate::internal)?;
        if community_id(&map) != id {
            return Err(Error(
                StatusCode::CONFLICT,
                "This course was updated. Reopen it from Community.",
            ));
        }
        Ok(map)
    }

    pub fn course(&self, id: &str) -> Result<Vec<u8>, Error> {
        self.db
            .query_row(
                "SELECT map FROM courses WHERE id=? AND rules=?",
                params![id, RULES],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error(StatusCode::NOT_FOUND, "Course unavailable"))
    }

    pub fn rank(&mut self, key: &str, run: Verified, data: &[u8]) -> Result<Value, Error> {
        let tx = self.db.transaction()?;
        // A new best gets a new id: an old replay link must not silently change runs.
        let improved=tx.execute("INSERT OR REPLACE INTO bests(guest,course,rules,layout,ticks,replay)
            SELECT ?1,?2,?3,?4,?5,?6 WHERE NOT EXISTS(
                SELECT 1 FROM bests WHERE guest=?1 AND course=?2 AND rules=?3 AND layout=?4 AND ticks<=?5
            )",params![key,run.map_id,run.rules,run.layout,run.ticks,data])?==1;
        // Rank against the entire course, not just the public top 100. A slower
        // attempt would follow existing ties and replace (not race) our own best.
        let (ticks, rank, players, placement): (u32, u64, u64, u64) = tx.query_row(
            "SELECT mine.ticks,
                    1 + COUNT(*) FILTER (WHERE (b.ticks,b.id) < (mine.ticks,mine.id)),
                    COUNT(*),
                    1 + COUNT(*) FILTER (WHERE b.id != mine.id AND b.ticks <= ?5)
             FROM bests mine JOIN bests b USING(course,rules,layout)
             WHERE mine.guest=?1 AND mine.course=?2 AND mine.rules=?3 AND mine.layout=?4
             GROUP BY mine.id",
            params![key, run.map_id, run.rules, run.layout, run.ticks],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        tx.commit()?;
        Ok(json!({
            "verified": true, "course": run.map_id, "hz": HZ, "ticks": run.ticks,
            "best": ticks, "improved": improved, "rank": rank, "players": players,
            "run_rank": if run.ticks == ticks { rank } else { placement },
        }))
    }

    pub fn list(&self, course: &str, key: Option<&str>) -> Result<Value, Error> {
        let (name, layout) = match DEFAULT_MAPS.iter().position(|m| m.id == course) {
            Some(i) => (DEFAULT_MAPS[i].name.to_owned(), self.layouts[i].clone()),
            None => {
                let map = self.community_map(course)?;
                let tag = layout(&map);
                (map.name, tag)
            }
        };
        let mut query = self.db.prepare(
            "SELECT b.id,g.name,b.ticks,b.guest IS ?4
            FROM bests b JOIN guests g USING(guest)
            WHERE course=?1 AND rules=?2 AND layout=?3 ORDER BY ticks,id LIMIT 100",
        )?;
        let rows = query
            .query_map(params![course, RULES, layout, key], |r| {
                Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,
                "ticks":r.get::<_,u32>(2)?,"mine":r.get::<_,bool>(3)?}))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!({"name":name,"course":course,"hz":HZ,"rows":rows}))
    }

    pub fn replay(&self, id: i64) -> Result<Vec<u8>, Error> {
        self.db
            .query_row(
                "SELECT replay FROM bests WHERE id=? AND rules=?",
                params![id, RULES],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(Error(
                StatusCode::NOT_FOUND,
                "Best changed. Refresh the leaderboard.",
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn course_updates_belong_to_the_creator_not_the_display_name() {
        let db = Boards::new(Connection::open_in_memory().unwrap()).unwrap();
        for key in ["a", "b"] {
            db.rename(key, "Skater").unwrap();
        }
        let mut map = SkateMap::default_map(0);
        map.id = "custom-12".into();
        let mut race = icebound::race::Race::new(&map);
        let mut driver = Driver::for_map(&map);
        for _ in 0..40_000 {
            race.tick(&map, driver.input(&race, false));
            if race.finished() {
                break;
            }
        }
        assert!(race.finished());
        let check = |map: &SkateMap| icebound::race::verify_custom(map, race.recording().clone());
        let run = check(&map).unwrap();
        db.publish("a", &map, &run).unwrap();
        map.name = "New title".into();
        assert_eq!(
            db.publish("b", &map, &run).unwrap_err().0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(db.courses(Some("b")).unwrap()["courses"][0]["mine"], false);
        db.publish("a", &map, &run).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&db.course(&map.id).unwrap()).unwrap()["name"],
            "New title"
        );
        map.name = " ".into();
        assert!(check(&map).is_err());
        map.name = "Ice".into();
        map.cells[0].rotation = 1;
        assert!(check(&map).is_err());
        map.cells.pop();
        assert!(check(&map).is_err());
    }
    use icebound::{
        map::SkateMap,
        race::{Input, Race, verify},
    };
    /// The client tests' lane-following driver: steers along the map's own
    /// route centers with ideal-rate carve assists — a W-only bot cannot
    /// finish the racetrack courses.
    struct Driver {
        centers: Vec<(f32, f32)>,
        progress: usize,
        resync: bool,
    }

    impl Driver {
        fn with_centers(centers: Vec<(f32, f32)>) -> Self {
            assert!(centers.len() >= 2, "driver needs a centerline");
            Self {
                centers,
                progress: 0,
                resync: false,
            }
        }

        fn for_map(map: &SkateMap) -> Self {
            Self::with_centers(
                map.route_centers()
                    .into_iter()
                    .map(|c| (c.x, c.y))
                    .collect(),
            )
        }

        fn input(&mut self, race: &Race, reset: bool) -> Input {
            let pos = race.player.position;
            let speed = race.player.speed();
            let last = self.centers.len() - 1;
            if self.resync {
                self.resync = false;
                self.progress = self.nearest(pos.x, pos.z, 0, last);
            } else {
                // Only snap to a node once the kart is truly near it; a far
                // node would make the aim cut diagonally across the map.
                let cand = self.nearest(
                    pos.x,
                    pos.z,
                    self.progress.saturating_sub(4),
                    (self.progress + 12).min(last),
                );
                let (cx, cz) = self.centers[cand];
                if (cx - pos.x).powi(2) + (cz - pos.z).powi(2) < 25.0 * 25.0
                    || cand <= self.progress
                {
                    self.progress = cand;
                }
            }
            // Aim at the first node ahead of the kart, extended by the
            // lookahead.
            let mut aim = (self.progress + 1).min(last);
            let (ax, az) = self.centers[self.progress];
            let (bx, bz) = self.centers[aim];
            let mut acc = (bx - ax).hypot(bz - az);
            let want = (speed * 0.5 + 20.0).min(120.0);
            while aim < last && acc < want {
                aim += 1;
                let (ax, az) = self.centers[aim - 1];
                let (bx, bz) = self.centers[aim];
                acc += (bx - ax).hypot(bz - az);
            }
            let (tx, tz) = self.centers[aim];
            let desired = (tz - pos.z).atan2(tx - pos.x);
            let err = (desired - race.player.yaw + std::f32::consts::PI)
                .rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            let brake = speed > 45.0 && err.abs() > 0.45;
            let look = ((err * 0.4).clamp(-0.02, 0.02) / 0.002).round() * 0.002;
            if reset {
                self.resync = true;
            }
            Input::new([!brake, brake, err < -0.06, err > 0.06], [look, 0.], reset)
        }

        fn nearest(&self, x: f32, z: f32, lo: usize, hi: usize) -> usize {
            let mut best = lo;
            let mut bd = f32::MAX;
            for i in lo..=hi {
                let (cx, cz) = self.centers[i];
                let d = (cx - x).powi(2) + (cz - z).powi(2);
                if d < bd {
                    bd = d;
                    best = i;
                }
            }
            best
        }
    }
    fn finish(delay: usize) -> Vec<u8> {
        let map = SkateMap::default_map(0);
        let mut race = Race::new(&map);
        let mut driver = Driver::for_map(&map);
        for tick in 0..40_000 {
            race.tick(&map, driver.input(&race, delay > 0 && delay == tick));
            if race.finished() {
                return serde_json::to_vec(race.recording()).unwrap();
            }
        }
        panic!("no finish");
    }
    #[test]
    fn fastest_per_guest_stable_ties_and_public_playback() {
        let mut db = Boards::new(Connection::open_in_memory().unwrap()).unwrap();
        let fast = finish(0);
        let slow = finish(100);
        for key in ["a", "b"] {
            db.rename(key, "Guest").unwrap();
            db.rank(key, verify(&slow).unwrap(), &slow).unwrap();
        }
        let board = db.list("summit-01", Some("a")).unwrap();
        assert_eq!(board["rows"][0]["mine"], true);
        let old = board["rows"][1]["id"].as_i64().unwrap();
        let win = db.rank("b", verify(&fast).unwrap(), &fast).unwrap();
        assert_eq!(win["rank"], 1);
        assert_eq!(win["players"], 2);
        assert_eq!(win["run_rank"], 1);
        assert!(db.replay(old).is_err());
        let retry = db.rank("b", verify(&slow).unwrap(), &slow).unwrap();
        assert_eq!(retry["improved"], false);
        assert_eq!(retry["rank"], 1);
        assert_eq!(retry["run_rank"], 2);
        assert_eq!(retry["players"], 2);
        db.rename("b", "Leader").unwrap();
        let board = db.list("summit-01", Some("a")).unwrap();
        assert_eq!(board["rows"].as_array().unwrap().len(), 2);
        let top = &board["rows"][0];
        assert_eq!(top["name"], "Leader");
        assert_eq!(top["mine"], false);
        assert_eq!(db.replay(top["id"].as_i64().unwrap()).unwrap(), fast);
        assert_eq!(db.list("summit-02", None).unwrap()["rows"], json!([]));
    }

    #[test]
    fn community_runs_rank_on_the_published_layout_only() {
        let mut db = Boards::new(Connection::open_in_memory().unwrap()).unwrap();
        db.rename("a", "Maker").unwrap();
        let mut map = SkateMap::default_map(0);
        map.id = "custom-77".into();
        let finish = |map: &SkateMap| {
            let mut race = icebound::race::Race::new(map);
            let mut driver = Driver::for_map(map);
            for _ in 0..40_000 {
                race.tick(map, driver.input(&race, false));
                if race.finished() {
                    break;
                }
            }
            assert!(race.finished());
            race.recording().clone()
        };
        let proof = icebound::race::verify_custom(&map, finish(&map)).unwrap();
        db.publish("a", &map, &proof).unwrap();
        let listed = db.courses(None).unwrap();
        assert_eq!(listed["courses"][0]["map"]["id"], "custom-77");

        let mut played = map.clone();
        played.id = community_id(&map);
        let recording = finish(&played);
        let run = icebound::race::verify_community(
            &db.community_map(&played.id).unwrap(),
            recording.clone(),
        )
        .unwrap();
        let data = serde_json::to_vec(&recording).unwrap();
        assert_eq!(db.rank("a", run, &data).unwrap()["rank"], 1);
        let board = db.list(&played.id, Some("a")).unwrap();
        assert_eq!(board["name"], map.name);
        assert_eq!(board["rows"][0]["mine"], true);
        // The campaign verifier must not accept community runs.
        assert!(icebound::race::verify_campaign(recording).is_err());

        map.cells[0].checkpoint ^= 1;
        db.publish("a", &map, &proof).unwrap();
        assert_eq!(
            db.list(&played.id, None).unwrap_err().0,
            StatusCode::CONFLICT
        );
    }

    #[test]
    fn finish_rank_includes_guests_outside_top_100_and_preserves_ties() {
        let mut db = Boards::new(Connection::open_in_memory().unwrap()).unwrap();
        let data = finish(0);
        for n in 1..=101 {
            let key = n.to_string();
            db.rename(&key, "Skater").unwrap();
            let result = db.rank(&key, verify(&data).unwrap(), &data).unwrap();
            assert_eq!(result["players"], n);
            assert_eq!(result["rank"], n);
            assert_eq!(result["run_rank"], n);
        }
        let repeat = db.rank("1", verify(&data).unwrap(), &data).unwrap();
        assert_eq!(repeat["players"], 101);
        assert_eq!(repeat["run_rank"], 1);
        assert_eq!(repeat["improved"], false);
    }
}
