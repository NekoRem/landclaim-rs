use std::path::Path;

use serde::Serialize;

use crate::storage;

use super::state::state;

pub fn save_all(dir: &Path) {
    {
        let mut st = state();
        st.dirty = true;
        st.players_dirty = true;
    }
    save_changed(dir);
}

pub fn save_changed(dir: &Path) {
    let claims = {
        let mut st = state();
        std::mem::take(&mut st.dirty).then(|| to_json(&st.store))
    };
    if let Some(json) = claims
        && !write(dir, storage::CLAIMS_FILE, json)
    {
        state().dirty = true;
    }

    let players = {
        let mut st = state();
        std::mem::take(&mut st.players_dirty).then(|| to_json(&st.players))
    };
    if let Some(json) = players
        && !write(dir, storage::PLAYERS_FILE, json)
    {
        state().players_dirty = true;
    }
}

fn to_json(value: &impl Serialize) -> std::io::Result<String> {
    serde_json::to_string_pretty(value).map_err(std::io::Error::other)
}

fn write(dir: &Path, file: &str, json: std::io::Result<String>) -> bool {
    match json.and_then(|json| storage::save_json(dir, file, &json)) {
        Ok(()) => true,
        Err(e) => {
            tracing::error!("LandClaim could not save {file}: {e}");
            false
        }
    }
}
