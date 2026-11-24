use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use pipewire::context::ContextRc;
use pipewire::loop_::Timeout;
use pipewire::main_loop::MainLoopRc;
use pipewire::metadata::{Metadata, MetadataListener};
use pipewire::types::ObjectType;

use crate::DeviceId;

/// Watches WirePlumber's resolved default sink. CPAL follows the route but
/// exposes the synthetic "sink_default" ID on its stream.
pub(crate) struct DefaultRoute {
    updates: mpsc::Receiver<Option<DeviceId>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl DefaultRoute {
    pub(crate) fn start() -> std::io::Result<Self> {
        let (send, updates) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("pp-audio-route".into())
            .spawn(move || {
                let _ = watch(send, &worker_stop);
            })?;
        Ok(Self {
            updates,
            stop,
            worker: Some(worker),
        })
    }

    pub(crate) fn initial(&self) -> Option<DeviceId> {
        self.updates
            .recv_timeout(Duration::from_millis(80))
            .ok()
            .flatten()
    }

    pub(crate) fn latest(&self) -> Option<Option<DeviceId>> {
        self.updates.try_iter().last()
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
