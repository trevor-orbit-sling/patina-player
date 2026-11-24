use crate::server::Failure;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::State;

pub struct Settings {
    dir: PathBuf,
    values: Mutex<BTreeMap<String, Value>>,
}

impl Settings {
    pub fn load(dir: &Path) -> Self {
        let values = std::fs::read(dir.join("views.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            dir: dir.to_owned(),
            values: Mutex::new(values),
        }
    }

    pub(crate) fn set(&self, key: String, value: Value) -> Result<(), Failure> {
        let mut values = self.values.lock().unwrap();
        let mut next = values.clone();
        next.insert(key, value);
        let save = || -> std::io::Result<()> {
            let data = serde_json::to_vec(&next)?;
            if data.len() > 1024 * 1024 {
                return Err(std::io::Error::other("view settings exceed 1 MiB"));
            }
            let mut scratch = tempfile::NamedTempFile::new_in(&self.dir)?;
            scratch.write_all(&data)?;
            scratch.persist(self.dir.join("views.json"))?;
            Ok(())
        };
        save().map_err(|_| Failure::new("settings", "Could not save the view settings."))?;
        *values = next;
        Ok(())
    }
}

#[tauri::command]
pub fn settings_get(state: State<'_, Settings>, key: String) -> Option<Value> {
    state.values.lock().unwrap().get(&key).cloned()
}

#[tauri::command(async)]
pub fn settings_set(state: State<'_, Settings>, key: String, value: Value) -> Result<(), Failure> {
    if key.is_empty()
        || key.len() > 128
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-:/".contains(&b))
    {
        return Err(Failure::new("settings", "This setting key is invalid."));
    }
    state.set(key, value)
}
