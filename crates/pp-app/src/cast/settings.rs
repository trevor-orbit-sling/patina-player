use crate::{CastApi, Failure, server::blocking};
use pp_cast::{Device, DeviceKind, Protocol};
use serde::{Deserialize, Serialize};
use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

const KEY: &str = "cast.outputs";

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SnapcastSettings {
    pub server: String,
    pub source: String,
    pub stream: String,
    pub rate: u32,
    pub channels: usize,
}

impl Default for SnapcastSettings {
    fn default() -> Self {
        Self {
            server: String::new(),
            source: String::new(),
            stream: "Patina".into(),
            rate: 48_000,
            channels: 2,
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CastingSettings {
    #[serde(deserialize_with = "remembered_devices")]
    pub remembered: Vec<Device>,
    pub default_output: String,
    pub snapcast: SnapcastSettings,
}

fn remembered_devices<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<Device>, D::Error> {
    // Retired device types must not discard the remaining casting settings.
    Ok(Vec::<serde_json::Value>::deserialize(deserializer)?
        .into_iter()
        .filter_map(|device| serde_json::from_value(device).ok())
        .collect())
}

impl CastingSettings {
    fn load(value: Option<serde_json::Value>) -> Self {
        let mut settings: Self = value
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default();
        if !settings
            .remembered
            .iter()
            .any(|device| device_key(device) == settings.default_output)
        {
            settings.default_output.clear();
        }
        settings
    }
}

pub fn device_key(device: &Device) -> String {
    format!("{:?}:{}", device.protocol, device.id)
}

fn failure(message: &'static str) -> Failure {
    Failure::new("casting-settings", message)
}

async fn address(value: &str, port: u16) -> Result<SocketAddr, Failure> {
    let value = value.trim();
    if let Ok(address) = value.parse() {
        return Ok(address);
    }
    if let Ok(ip) = value.parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, port));
    }
    let url = pp_audio::Url::parse(&format!("tcp://{value}"))
        .ok()
        .filter(|url| {
            url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
                && url.path().is_empty()
        })
        .ok_or_else(|| failure("Enter a hostname or IP address, with an optional port."))?;
    let host = url
        .host_str()
        .ok_or_else(|| failure("Enter a receiver address."))?;
    let mut found = tokio::time::timeout(
        Duration::from_secs(2),
        tokio::net::lookup_host((host, url.port().unwrap_or(port))),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .ok_or_else(|| failure("The receiver address could not be found."))?;
    found
        .next()
        .ok_or_else(|| failure("The receiver address could not be found."))
}

fn chromecast_address(value: &str) -> Result<SocketAddr, Failure> {
    let value = value.trim();
    value
        .parse::<SocketAddr>()
        .or_else(|_| value.parse::<IpAddr>().map(|ip| SocketAddr::new(ip, 8009)))
        .map_err(|_| failure("Enter the Chromecast’s IP address, with an optional port."))
}

#[cfg(test)]
#[test]
fn manual_chromecast_matches_the_castv2_endpoint() {
    assert_eq!(chromecast_address("192.0.2.42").unwrap().port(), 8009);
    assert_eq!(chromecast_address("192.0.2.42:9009").unwrap().port(), 9009);
    assert!(chromecast_address("living-room-tv.local").is_err());
}

#[cfg(test)]
#[test]
fn retired_receiver_settings_preserve_valid_devices_and_defaults() {
    // JSON Unicode escapes preserve the on-disk keys and variants of older profiles.
    let saved: serde_json::Value = serde_json::from_str(r#"
        {
            "send\u0073pin_experimental": true,
            "remembered": [
                {"id":"tv","name":"TV","protocol":"GoogleCast","kind":"Tv","address":"192.0.2.1:8009"},
                {"id":"old","name":"Old receiver","protocol":"Send\u0073pin","kind":"Music\u0041ssistant","address":"192.0.2.2:8927"},
                {"id":"room","name":"Room","protocol":"Snapcast","kind":"Multiroom","address":"192.0.2.3:1705"}
            ],
            "default_output": "Send\u0073pin:old",
            "snapcast": {"stream":"Kitchen","rate":44100}
        }
    "#).unwrap();
    let settings = CastingSettings::load(Some(saved.clone()));
    let keys: Vec<_> = settings.remembered.iter().map(device_key).collect();
    assert_eq!(keys, ["GoogleCast:tv", "Snapcast:room"]);
    assert!(settings.default_output.is_empty());
    assert_eq!(settings.snapcast.stream, "Kitchen");
    assert_eq!(settings.snapcast.rate, 44_100);

    let mut saved = saved;
    saved["default_output"] = "Snapcast:room".into();
    let settings = CastingSettings::load(Some(saved));
    assert_eq!(settings.default_output, "Snapcast:room");
    let rewritten = serde_json::to_value(settings).unwrap();
    assert_eq!(rewritten.as_object().unwrap().len(), 3);
    assert_eq!(rewritten["remembered"].as_array().unwrap().len(), 2);
}

impl CastApi<'_> {
    pub fn settings(&self) -> CastingSettings {
        CastingSettings::load(self.0.core.settings.get(KEY))
    }

    async fn update(
        &self,
        edit: impl FnOnce(&mut CastingSettings) + Send + 'static,
    ) -> Result<(), Failure> {
        let settings = self.0.core.settings.clone();
        blocking(move || {
            settings
                .update(KEY.into(), |current| {
                    let mut config = CastingSettings::load(current.cloned());
                    edit(&mut config);
                    serde_json::to_value(config).expect("casting settings serialize")
                })
                .map(|_| ())
        })
        .await
    }

    pub async fn remember(&self, device: Device) -> Result<(), Failure> {
        if self
            .settings()
            .remembered
            .iter()
            .any(|saved| saved == &device)
        {
            return Ok(());
        }
        self.update(move |config| {
            config
                .remembered
                .retain(|saved| device_key(saved) != device_key(&device));
            config.remembered.push(device);
        })
        .await
    }

    pub async fn default_output(&self, device: Option<Device>) -> Result<(), Failure> {
        if let Some(device) = &device {
            self.remember(device.clone()).await?;
        }
        self.update(move |config| {
            config.default_output = device.as_ref().map(device_key).unwrap_or_default()
        })
        .await
    }

    pub async fn restore_default(&self) -> Result<(), Failure> {
        let config = self.settings();
        let Some(device) = config
            .remembered
            .into_iter()
            .find(|d| device_key(d) == config.default_output)
        else {
            return Ok(());
        };
        let devices = self.discover().await;
        let device = devices
            .into_iter()
            .find(|found| device_key(found) == config.default_output)
            .unwrap_or(device);
        self.select(device).await
    }

    pub async fn add_manual(&self, protocol: Protocol, value: &str) -> Result<Device, Failure> {
        let (port, kind) = match protocol {
            Protocol::GoogleCast => (8009, DeviceKind::Tv),
            Protocol::Snapcast => (1705, DeviceKind::Multiroom),
        };
        let address = if protocol == Protocol::GoogleCast {
            chromecast_address(value)?
        } else {
            address(value, port).await?
        };
        let device = Device {
            id: format!("manual:{address}"),
            name: value.trim().into(),
            kind,
            protocol,
            address,
        };
        self.remember(device.clone()).await?;
        Ok(device)
    }

    pub async fn forget_device(&self, device: Device) -> Result<(), Failure> {
        let key = device_key(&device);
        self.update(move |config| {
            config.remembered.retain(|device| device_key(device) != key);
            if config.default_output == key {
                config.default_output.clear();
            }
        })
        .await
    }

    pub async fn set_snapcast(&self, mut settings: SnapcastSettings) -> Result<(), Failure> {
        settings.stream = settings.stream.trim().to_owned();
        if settings.stream.is_empty() {
            return Err(failure("Enter the Snapcast stream name."));
        }
        if !settings.source.trim().is_empty() {
            address(&settings.source, 4953).await?;
        }
        if !matches!(settings.rate, 44_100 | 48_000 | 96_000) || !matches!(settings.channels, 1 | 2)
        {
            return Err(failure("Choose a supported Snapcast PCM format."));
        }
        if !settings.server.trim().is_empty() {
            self.add_manual(Protocol::Snapcast, &settings.server)
                .await?;
        }
        self.update(move |config| config.snapcast = settings).await
    }

    pub(crate) async fn snapcast_source(&self) -> Result<Option<SocketAddr>, Failure> {
        let source = self.settings().snapcast.source;
        if source.trim().is_empty() {
            Ok(None)
        } else {
            address(&source, 4953).await.map(Some)
        }
    }
}
