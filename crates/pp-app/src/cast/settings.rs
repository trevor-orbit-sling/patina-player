use crate::{CastApi, Failure, server::blocking};
use pp_cast::{Device, DeviceKind, Pairing, Protocol, Sendspin};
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
    pub remembered: Vec<Device>,
    pub default_output: String,
    pub sendspin_experimental: bool,
    pub snapcast: SnapcastSettings,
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

fn music_assistant_url(ip: IpAddr) -> String {
    format!("http://{}/#/settings/players", SocketAddr::new(ip, 8095))
}

#[cfg(test)]
#[test]
fn music_assistant_opens_player_settings_on_the_discovered_host() {
    assert_eq!(
        music_assistant_url("192.0.2.42".parse().unwrap()),
        "http://192.0.2.42:8095/#/settings/players"
    );
    assert_eq!(
        music_assistant_url("2001:db8::42".parse().unwrap()),
        "http://[2001:db8::42]:8095/#/settings/players"
    );
}

impl CastApi<'_> {
    pub fn settings(&self) -> CastingSettings {
        self.0
            .core
            .settings
            .get(KEY)
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default()
    }

    async fn update(
        &self,
        edit: impl FnOnce(&mut CastingSettings) + Send + 'static,
    ) -> Result<(), Failure> {
        let settings = self.0.core.settings.clone();
        blocking(move || {
            settings
                .update(KEY.into(), |current| {
                    let mut config: CastingSettings = current
                        .cloned()
                        .and_then(|value| serde_json::from_value(value).ok())
                        .unwrap_or_default();
                    edit(&mut config);
                    serde_json::to_value(config).expect("casting settings serialize")
                })
                .map(|_| ())
        })
        .await
    }

    pub async fn set_sendspin_experimental(&self, enabled: bool) -> Result<(), Failure> {
        let _selection = self.0.core.cast_selection.lock().await;
        if !enabled
            && self
                .current()
                .is_some_and(|device| device.protocol == Protocol::Sendspin)
        {
            self.0.core.control.stop_casting().await?;
        }
        self.update(move |config| config.sendspin_experimental = enabled)
            .await
    }

    pub(crate) fn allow_protocol(&self, protocol: Protocol) -> Result<(), Failure> {
        if protocol == Protocol::Sendspin && !self.settings().sendspin_experimental {
            return Err(failure(
                "Enable Experimental: Music Assistant source in Casting settings.",
            ));
        }
        Ok(())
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
            self.allow_protocol(device.protocol)?;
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
        if device.protocol == Protocol::Sendspin && !config.sendspin_experimental {
            return Ok(());
        }
        let devices = self.discover().await;
        let device = devices
            .into_iter()
            .find(|found| device_key(found) == config.default_output)
            .unwrap_or(device);
        self.select(device).await
    }

    pub async fn add_manual(&self, protocol: Protocol, value: &str) -> Result<Device, Failure> {
        self.allow_protocol(protocol)?;
        let (port, kind) = match protocol {
            Protocol::GoogleCast => (8009, DeviceKind::Tv),
            Protocol::Sendspin => (8927, DeviceKind::MusicAssistant),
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

    pub fn pairing(&self, device: &Device) -> Option<Pairing> {
        if device.protocol != Protocol::Sendspin {
            return None;
        }
        let player = self.0.player().state();
        if player
            .renderer
            .as_ref()
            .is_some_and(|active| device_key(active) == device_key(device))
        {
            player.receiver_pairing
        } else {
            Sendspin::is_paired(device, self.0.core.settings.directory())
                .ok()
                .filter(|paired| *paired)
                .map(|_| Pairing::Paired)
        }
    }

    pub async fn forget_pairing(&self, device: Device) -> Result<(), Failure> {
        let _selection = self.0.core.cast_selection.lock().await;
        let key = device_key(&device);
        let profile = self.0.core.settings.directory().to_owned();
        blocking(move || {
            Sendspin::forget(&device, &profile)
                .map_err(|_| failure("Could not forget the Sendspin pairing."))
        })
        .await?;
        if self
            .current()
            .is_some_and(|active| device_key(&active) == key)
        {
            self.0.core.control.route(None).await?;
        }
        Ok(())
    }

    pub fn open_music_assistant(&self, device: &Device) -> Result<(), Failure> {
        let default = music_assistant_url(device.address.ip());
        let url = std::env::var("PATINA_MUSIC_ASSISTANT_URL").unwrap_or(default);
        let url = pp_audio::Url::parse(&url)
            .ok()
            .filter(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some())
            .ok_or_else(|| failure("The Music Assistant web address is invalid."))?;
        std::process::Command::new("xdg-open")
            .arg(url.as_str())
            .spawn()
            .map_err(|_| failure("Could not open Music Assistant."))?;
        Ok(())
    }
}
