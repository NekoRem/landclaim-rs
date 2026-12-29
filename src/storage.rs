use std::io::Write;
use std::path::Path;

use serde::de::DeserializeOwned;

use crate::config::Config;
use crate::economy::PlayerStore;
use crate::model::ClaimStore;

pub const CLAIMS_FILE: &str = "claims.json";
pub const PLAYERS_FILE: &str = "players.json";
const CONFIG_FILE: &str = "config.json";

pub fn load_claims(dir: &Path) -> ClaimStore {
    let mut store: ClaimStore = load_json(dir, CLAIMS_FILE);
    store.rebuild_index();
    store
}

pub fn load_players(dir: &Path) -> PlayerStore {
    load_json(dir, PLAYERS_FILE)
}

pub fn load_config(dir: &Path) -> Config {
    if let Ok(data) = std::fs::read_to_string(dir.join(CONFIG_FILE)) {
        return serde_json::from_str(&data).unwrap_or_default();
    }
    let cfg = Config::default();
    if let Ok(json) = serde_json::to_string_pretty(&cfg) {
        let _ = save_json(dir, CONFIG_FILE, &json);
    }
    cfg
}

fn load_json<T: DeserializeOwned + Default>(dir: &Path, file: &str) -> T {
    let path = dir.join(file);
    let Ok(data) = std::fs::read_to_string(&path) else {
        return T::default();
    };
    serde_json::from_str(&data).unwrap_or_else(|_| {
        let _ = std::fs::rename(&path, dir.join(format!("{file}.bak")));
        T::default()
    })
}

pub fn save_json(dir: &Path, file: &str, json: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{file}.tmp"));
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(json.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, dir.join(file))?;
    if let Ok(dir_file) = std::fs::File::open(dir) {
        let _ = dir_file.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Rect, TrustLevel};
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn save(dir: &Path, store: &ClaimStore) -> std::io::Result<()> {
        save_json(
            dir,
            CLAIMS_FILE,
            &serde_json::to_string_pretty(store).unwrap(),
        )
    }

    fn unique_dir(tag: &str) -> std::path::PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("landclaim-{}-{}-{}", tag, std::process::id(), n))
    }

    #[test]
    fn round_trip_preserves_data() {
        let dir = unique_dir("rt");
        let mut store = ClaimStore::default();
        let id = store
            .try_create(
                "w".into(),
                "u1".into(),
                "Alice".into(),
                Rect::from_corners(0, 0, 9, 9),
                123,
                None,
            )
            .unwrap();
        store
            .claims
            .get_mut(&id)
            .unwrap()
            .trusts
            .insert("bob".into(), TrustLevel::Container);

        save(&dir, &store).unwrap();
        let loaded = load_claims(&dir);

        assert_eq!(loaded.next_id, store.next_id);
        let c = loaded.claims.get(&id).unwrap();
        assert_eq!(c.owner_name, "Alice");
        assert_eq!(c.created_at_epoch_s, 123);
        assert_eq!(c.trusts.get("bob"), Some(&TrustLevel::Container));
        assert_eq!(loaded.claim_at("w", 5, 5).map(|c| c.id), Some(id));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn load_missing_returns_empty() {
        let dir = unique_dir("missing");
        let store = load_claims(&dir);
        assert!(store.claims.is_empty());
        assert_eq!(store.next_id, 0);
    }

    #[test]
    fn load_garbage_backs_up_and_returns_empty() {
        let dir = unique_dir("garbage");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("claims.json"), b"this is not json {{{").unwrap();

        let store = load_claims(&dir);
        assert!(store.claims.is_empty());
        assert!(dir.join("claims.json.bak").exists());
        assert!(!dir.join("claims.json").exists());

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn loads_old_file_missing_optional_fields() {
        let dir = unique_dir("compat");
        std::fs::create_dir_all(&dir).unwrap();
        let json = r#"{
            "next_id": 1,
            "claims": {
                "0": {
                    "id": 0, "world": "w",
                    "min_x": 0, "min_z": 0, "max_x": 9, "max_z": 9,
                    "owner": "u1", "owner_name": "Alice"
                }
            }
        }"#;
        std::fs::write(dir.join("claims.json"), json).unwrap();

        let store = load_claims(&dir);
        let c = store.claims.get(&0).unwrap();
        assert!(c.trusts.is_empty());
        assert_eq!(c.created_at_epoch_s, 0);
        assert_eq!(store.claim_at("w", 5, 5).map(|c| c.id), Some(0));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn save_creates_dir_and_overwrites_on_second_save() {
        let dir = unique_dir("twice");
        let mut store = ClaimStore::default();
        store
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        save(&dir, &store).unwrap();

        store
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(20, 0, 29, 9),
                0,
                None,
            )
            .unwrap();
        save(&dir, &store).unwrap();

        let loaded = load_claims(&dir);
        assert_eq!(loaded.claims.len(), 2);
        assert!(!dir.join("claims.json.tmp").exists());

        std::fs::remove_dir_all(&dir).ok();
    }
    #[test]
    fn players_and_config_round_trip() {
        let dir = unique_dir("players_config");
        let cfg = load_config(&dir);
        assert_eq!(cfg, crate::config::Config::default());
        assert!(dir.join("config.json").exists());
        std::fs::write(
            dir.join("config.json"),
            r#"{ "claim_blocks_per_hour": 99 }"#,
        )
        .unwrap();
        assert_eq!(load_config(&dir).claim_blocks_per_hour, 99);
        let mut ps = crate::economy::PlayerStore::default();
        ps.touch("u1", "Alice", 5, &cfg);
        let json = serde_json::to_string_pretty(&ps).unwrap();
        save_json(&dir, PLAYERS_FILE, &json).unwrap();
        let loaded = load_players(&dir);
        assert_eq!(loaded.players["u1"].name, "Alice");
        assert_eq!(loaded.players["u1"].accrued_blocks, 200);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
