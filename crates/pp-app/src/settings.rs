use crate::server::Failure;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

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

    pub(crate) fn directory(&self) -> &Path {
        &self.dir
    }

    pub(crate) fn set(&self, key: String, value: Value) -> Result<(), Failure> {
        self.update(key, |_| value).map(|_| ())
    }

    pub(crate) fn get(&self, key: &str) -> Option<Value> {
        self.values.lock().unwrap().get(key).cloned()
    }

    pub(crate) fn update(
        &self,
        key: String,
        change: impl FnOnce(Option<&Value>) -> Value,
    ) -> Result<Value, Failure> {
        let mut values = self.values.lock().unwrap();
        let mut next = values.clone();
        let value = change(values.get(&key));
        next.insert(key, value.clone());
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
        Ok(value)
    }
}

impl crate::SettingsApi<'_> {
    pub fn get(&self, key: String) -> Option<Value> {
        let state = &self.0.core.settings;
        state.get(&key)
    }

    pub async fn set(&self, key: String, value: Value) -> Result<(), Failure> {
        if key.is_empty()
            || key.len() > 128
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-:/".contains(&b))
        {
            return Err(Failure::new("settings", "This setting key is invalid."));
        }
        let state = self.0.core.settings.clone();
        crate::server::blocking(move || state.set(key, value)).await
    }
}
