use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use pipewire::context::ContextRc;
use pipewire::loop_::Timeout;
use pipewire::main_loop::MainLoopRc;
use pipewire::metadata::{Metadata, MetadataListener};
use pipewire::node::Node;
use pipewire::types::ObjectType;

use cpal::traits::{DeviceTrait, HostTrait};

use crate::{DeviceId, OutputDevice};

pub(crate) fn outputs(host: &cpal::Host) -> crate::Result<Vec<OutputDevice>> {
    if host.id() == cpal::HostId::PipeWire {
        return Ok(pipewire_outputs()?);
    }
    let default = host
        .default_output_device()
        .and_then(|device| device.id().ok());
    let mut outputs = Vec::new();
    for device in host.output_devices()? {
        let id = device.id()?;
        if default.as_ref() == Some(&id) {
            continue;
        }
        let description = device.description()?;
        let mut name = description.name().to_owned();
        if let Some(detail) = description.extended().nth(1) {
            name = format!("{name} — {detail}");
        }
        outputs.push(OutputDevice { id, name });
    }
    Ok(outputs)
}

pub(crate) fn label(id: &DeviceId) -> String {
    id.id().to_owned()
}

/// CPAL also exposes stream nodes and synthetic devices. The device picker needs
/// only real sink targets and their full node properties.
fn pipewire_outputs() -> std::io::Result<Vec<OutputDevice>> {
    fn collect() -> Result<Vec<OutputDevice>, pipewire::Error> {
        let main = MainLoopRc::new(None)?;
        let context = ContextRc::new(&main, None)?;
        let core = context.connect_rc(None)?;
        let registry = core.get_registry_rc()?;
        let nodes = Rc::new(RefCell::new(BTreeMap::new()));
        let outputs = Rc::new(RefCell::new(BTreeMap::new()));
        let add_node = Rc::clone(&nodes);
        let add_output = Rc::clone(&outputs);
        let remove_node = Rc::clone(&nodes);
        let remove_output = Rc::clone(&outputs);
        let bind_registry = registry.clone();
        let _registry_listener = registry
            .add_listener_local()
            .global(move |global| {
                if global.type_ != ObjectType::Node
                    || !global.props.is_some_and(|props| {
                        matches!(
                            props.get("media.class"),
                            Some("Audio/Sink" | "Audio/Duplex")
                        )
                    })
                {
                    return;
                }
                let Ok(node) = bind_registry.bind::<Node, _>(global) else {
                    return;
                };
                let global_id = global.id;
                let outputs = Rc::clone(&add_output);
                let listener = node
                    .add_listener_local()
                    .info(move |info| {
                        let Some(props) = info.props() else { return };
                        let Some(id) = props.get("node.name").filter(|name| !name.is_empty())
                        else {
                            return;
                        };
                        let description = props
                            .get("node.description")
                            .or_else(|| props.get("node.nick"))
                            .unwrap_or(id);
                        let detail = props
                            .get("port.name")
                            .or_else(|| props.get("device.profile.description"))
                            .or_else(|| props.get("device.profile.name"));
                        let name = match detail {
                            Some(detail) if !detail.is_empty() && !description.contains(detail) => {
                                format!("{description} — {detail}")
                            }
                            _ => description.to_owned(),
                        };
                        outputs.borrow_mut().insert(
                            global_id,
                            OutputDevice {
                                id: DeviceId::new(cpal::HostId::PipeWire, id),
                                name,
                            },
                        );
                    })
                    .register();
                add_node.borrow_mut().insert(global_id, (listener, node));
            })
            .global_remove(move |id| {
                remove_node.borrow_mut().remove(&id);
                remove_output.borrow_mut().remove(&id);
            })
            .register();

        let done = Rc::new(Cell::new(None));
        let received = Rc::clone(&done);
        let _core_listener = core
            .add_listener_local()
            .done(move |id, seq| {
                if id == pipewire::core::PW_ID_CORE {
                    received.set(Some(seq));
                }
            })
            .register();
        let deadline = Instant::now() + Duration::from_secs(2);
        // Once for the globals, then for initial info on the nodes bound by those callbacks.
        for _ in 0..2 {
            let pending = core.sync(0)?;
            while done.get() != Some(pending) {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(pipewire::Error::CreationFailed);
                }
                main.loop_().iterate(Timeout::Finite(remaining));
            }
        }
        Ok(std::mem::take(&mut *outputs.borrow_mut())
            .into_values()
            .collect())
    }

    collect().map_err(|error| std::io::Error::other(error.to_string()))
}

/// Watches WirePlumber's resolved default sink. CPAL follows the route but
/// exposes the synthetic "sink_default" ID on its stream.
pub(crate) struct DefaultRoute {
    updates: mpsc::Receiver<Option<DeviceId>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl DefaultRoute {
    /// ALSA has no route to watch.
    pub(crate) fn start(host: cpal::HostId) -> std::io::Result<Option<Self>> {
        if host != cpal::HostId::PipeWire {
            return Ok(None);
        }
        let (send, updates) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("pp-audio-route".into())
            .spawn(move || {
                let _ = watch(send, &worker_stop);
            })?;
        Ok(Some(Self {
            updates,
            stop,
            worker: Some(worker),
        }))
    }

    pub(crate) fn initial(&self) -> Option<DeviceId> {
        self.updates
            .recv_timeout(Duration::from_millis(80))
            .ok()
            .flatten()
    }

    /// The watcher reports changes itself, so CPAL's notice is not needed.
    pub(crate) fn latest(&self, _rerouted: bool) -> Option<crate::Result<Option<DeviceId>>> {
        self.updates.try_iter().last().map(Ok)
    }
}

impl Drop for DefaultRoute {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn watch(send: mpsc::Sender<Option<DeviceId>>, stop: &AtomicBool) -> Result<(), pipewire::Error> {
    let main = MainLoopRc::new(None)?;
    let context = ContextRc::new(&main, None)?;
    let core = context.connect_rc(None)?;
    let registry = core.get_registry_rc()?;
    let metadata = Rc::new(RefCell::<Option<(u32, MetadataListener, Metadata)>>::new(
        None,
    ));
    let acquire = Rc::clone(&metadata);
    let remove = Rc::clone(&metadata);
    let event_sender = send.clone();
    let bind_registry = registry.clone();
    let _registry_listener = registry
        .add_listener_local()
        .global(move |global| {
            if global.type_ != ObjectType::Metadata
                || !global
                    .props
                    .is_some_and(|props| props.get("metadata.name") == Some("default"))
            {
                return;
            }
            let Ok(object) = bind_registry.bind::<Metadata, _>(global) else {
                return;
            };
            let send = send.clone();
            let listener = object
                .add_listener_local()
                .property(move |subject, key, _, value| {
                    if subject == 0 && matches!(key, None | Some("default.audio.sink")) {
                        let id = value.and_then(|value| {
                            #[derive(serde::Deserialize)]
                            struct Sink {
                                name: String,
                            }
                            let sink = serde_json::from_str::<Sink>(value).ok()?;
                            (!sink.name.is_empty())
                                .then(|| DeviceId::new(cpal::HostId::PipeWire, sink.name))
                        });
                        let _ = send.send(id);
                    }
                    0
                })
                .register();
            *acquire.borrow_mut() = Some((global.id, listener, object));
        })
        .global_remove(move |id| {
            if remove.borrow().as_ref().is_some_and(|entry| entry.0 == id) {
                remove.borrow_mut().take();
                let _ = event_sender.send(None);
            }
        })
        .register();
    while !stop.load(Relaxed) {
        main.loop_()
            .iterate(Timeout::Finite(Duration::from_millis(20)));
    }
    Ok(())
}
