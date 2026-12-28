//! Slint dispatch stays in charge. The wrappers report handled events, and
//! the window hook supplies platform events and their logical coordinates.
use crate::{Context, model};
use i_slint_core::{
    accessibility::AccessibleStringProperty,
    item_tree::{ItemRc, ItemWeak, ParentItemTraversalMode},
    items::{DragArea, DropArea, Flickable, FocusScope, TextInput, TouchArea},
    lengths::{LogicalPoint, LogicalRect},
    window::{PopupWindowLocation, WindowInner, WindowKind},
};
use pp_ui::{About, Developer, HitRegion, InputDebug, MainWindow, Shell};
use slint::winit_030::{
    winit::event::{MouseScrollDelta, TouchPhase, WindowEvent},
    winit::keyboard::Key,
};
use slint::{ComponentHandle, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode};
use std::{
    cell::RefCell,
    collections::VecDeque,
    fs,
    io::{self, Write},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

const HISTORY: Duration = Duration::from_secs(120);
const SAMPLE: Duration = Duration::from_millis(66);
const PRESS_WAIT: Duration = Duration::from_millis(220);
const MAX_HISTORY: usize = 20_000;
const PANEL_EVENTS: usize = 20;

#[derive(Clone, PartialEq, Eq)]
struct Element {
    item: ItemWeak,
    label: String,
    kind: &'static str,
}

impl Element {
    fn new(item: &ItemRc, kind: &'static str) -> Self {
        Self {
            item: item.downgrade(),
            label: label(item),
            kind,
        }
    }

    fn named(&self) -> String {
        format!("{} · {}", self.label, self.kind)
    }
}

// Compiler metadata also names plain built-ins, including the Now Playing
// wrappers owned by that page. Prefer the app's accessible label when present.
fn source_name(item: &ItemRc) -> Option<String> {
    item.element_type_names_and_ids(0)?
        .into_iter()
        .find_map(|(ty, id)| {
            if id.starts_with('_') {
                return None;
            }
            (!ty.is_empty()).then(|| {
                if id.is_empty() {
                    ty.to_string()
                } else {
                    format!("{ty}/{id}")
                }
            })
        })
}

fn label(item: &ItemRc) -> String {
    let mut parent = Some(item.clone());
    while let Some(node) = parent {
        if let Some(name) = node.accessible_string_property(AccessibleStringProperty::Label)
            && !name.is_empty()
        {
            return clean(&name);
        }
        parent = node.parent_item(ParentItemTraversalMode::StopAtPopups);
    }
    source_name(item).unwrap_or_else(|| "Unnamed region".into())
}

fn clean(s: &str) -> String {
    pp_subsonic::redact_text(
        &s.chars()
            .filter(|ch| !ch.is_control())
            .take(160)
            .collect::<String>(),
    )
}

fn name(element: &Option<Element>) -> String {
    element.as_ref().map_or_else(|| "—".into(), Element::named)
}

fn visible_name(element: Option<&Element>) -> Option<(&str, &str)> {
    element.map(|element| (element.label.as_str(), element.kind))
}

#[derive(PartialEq, Eq)]
struct Popup {
    id: u32,
    title: String,
    interactive: bool,
}

struct Scan {
    cursor: Option<LogicalPoint>,
    hit: Option<Element>,
    hovered: Option<Element>,
    pressed: Option<Element>,
    wheel: Vec<(Element, (i32, i32))>,
    regions: Vec<HitRegion>,
}

impl Scan {
    fn walk(&mut self, item: ItemRc, clip: LogicalRect, popup: bool, outlines: bool) {
        let geometry = item.geometry();
        let origin = item.map_to_native_window(geometry.origin);
        let bounds = LogicalRect::new(origin, geometry.size);
        let visible = bounds.intersection(&clip);
        let child_clip = if item.borrow().as_ref().clips_children() {
            let Some(clip) = visible else {
                return;
            };
            clip
        } else {
            clip
        };

        let mut child = item.last_child();
        while let Some(next) = child {
            child = next.previous_sibling();
            self.walk(next, child_clip, popup, outlines);
        }

        let Some(bounds) = visible else {
            return;
        };
        let mut pressed = false;
        let mut hovered = false;
        let mut scroll = None;
        let kind = if let Some(touch) = item.downcast::<TouchArea>() {
            let touch = touch.as_pin_ref();
            if !touch.enabled() {
                return;
            }
            pressed = touch.pressed();
            hovered = touch.has_hover();
            if item
                .element_type_names_and_ids(0)
                .is_some_and(|sources| sources.iter().any(|(ty, _)| ty == "TraceTouch"))
            {
                "TraceTouch"
            } else {
                "TouchArea"
            }
        } else if let Some(text) = item.downcast::<TextInput>() {
            if !text.as_pin_ref().enabled() {
                return;
            }
            "TextInput"
        } else if let Some(flick) = item.downcast::<Flickable>() {
            let flick = flick.as_pin_ref();
            if flick.viewport_width().get() <= geometry.size.width
                && flick.viewport_height().get() <= geometry.size.height
            {
                return;
            }
            scroll = Some((
                flick.viewport_x().get().round() as i32,
                flick.viewport_y().get().round() as i32,
            ));
            "Flickable"
        } else if item.downcast::<DropArea>().is_some() {
            "DropArea"
        } else if let Some(drag) = item.downcast::<DragArea>() {
            if !drag.as_pin_ref().enabled() {
                return;
            }
            pressed = drag.as_pin_ref().dragging();
            "DragArea"
        } else {
            return;
        };

        if outlines && !popup && kind != "TraceTouch" {
            self.regions.push(HitRegion {
                left: bounds.origin.x,
                top: bounds.origin.y,
                width: bounds.size.width,
                height: bounds.size.height,
            });
        }
        if pressed && self.pressed.is_none() {
            self.pressed = Some(Element::new(&item, kind));
        }
        if self.cursor.is_some_and(|p| bounds.contains(p)) {
            if self.hit.is_none() {
                self.hit = Some(Element::new(&item, kind));
            }
            if hovered && self.hovered.is_none() {
                self.hovered = Some(Element::new(&item, kind));
            }
            if let Some(offset) = scroll {
                self.wheel.push((Element::new(&item, kind), offset));
            }
        }
    }
}

struct Snapshot {
    scan: Scan,
    focus: Option<Element>,
    popups: Vec<Popup>,
    route: String,
    route_id: slint::SharedString,
    queue: bool,
    developer: bool,
}

impl Snapshot {
    fn read(ui: &MainWindow, cursor: Option<LogicalPoint>, outlines: bool) -> Self {
        let window = WindowInner::from_pub(ui.window());
        let size = ui.window().size().to_logical(ui.window().scale_factor());
        let bounds = LogicalRect::new(LogicalPoint::zero(), (size.width, size.height).into());
        let popups = window
            .active_popups()
            .iter()
            .filter_map(|popup| {
                let PopupWindowLocation::ChildWindow(position) = popup.location else {
                    return None;
                };
                let interactive = !matches!(popup.window_kind, WindowKind::ToolTip);
                let item = ItemRc::new_root(popup.component.clone());
                let title = popup
                    .parent_item
                    .upgrade()
                    .and_then(|item| source_name(&item))
                    .or_else(|| source_name(&item))
                    .unwrap_or_else(|| "Popup".into());
                let rect = LogicalRect::new(position, item.geometry().size);
                Some((
                    Popup {
                        id: popup.popup_id.get(),
                        title: if interactive {
                            title
                        } else {
                            format!("Tooltip · {title}")
                        },
                        interactive,
                    },
                    item,
                    rect,
                ))
            })
            .collect::<Vec<_>>();
        let mut scan = Scan {
            cursor,
            hit: None,
            hovered: None,
            pressed: None,
            wheel: Vec::new(),
            regions: Vec::new(),
        };
        let active_popup = popups.iter().rfind(|(popup, _, _)| popup.interactive);
        if let Some((_, item, rect)) = active_popup
            && let Some(clip) = bounds.intersection(rect)
        {
            scan.walk(item.clone(), clip, true, outlines);
        }
        if let Some(root) = window.try_component() {
            // A Slint popup blocks the base hit tree, including outside its bounds.
            // Still inspect the base for outline geometry.
            let cursor = scan.cursor.take();
            if active_popup.is_none() {
                scan.cursor = cursor;
            }
            scan.walk(ItemRc::new_root(root), bounds, false, outlines);
            scan.cursor = cursor;
        }
        let focus = window
            .active()
            .then(|| window.focus_item.borrow().upgrade())
            .flatten()
            .map(|item| {
                let kind = if item.downcast::<TextInput>().is_some() {
                    "TextInput"
                } else if item.downcast::<FocusScope>().is_some() {
                    "FocusScope"
                } else {
                    "Item"
                };
                Element::new(&item, kind)
            });
        let shell = ui.global::<Shell>();
        let page = shell.get_page();
        let route = match page.as_str() {
            "Settings" => format!("Settings / {}", shell.get_page_id()),
            _ if shell.get_step() >= 0 => format!("Onboarding / step {}", shell.get_step()),
            _ => page.to_string(),
        };
        Self {
            scan,
            focus,
            popups: popups.into_iter().map(|(popup, _, _)| popup).collect(),
            route,
            route_id: shell.get_page_id(),
            queue: shell.get_queue_open(),
            developer: ui.global::<Developer>().get_open(),
        }
    }

    fn overlays(&self) -> Vec<&str> {
        let mut stack = Vec::new();
        if self.developer {
            stack.push("Developer");
        }
        if self.queue {
            stack.push("Queue");
        }
        stack.extend(self.popups.iter().map(|popup| popup.title.as_str()));
        stack
    }
}

struct Delivery {
    kind: String,
    label: String,
    widget: String,
    accepted: bool,
}

struct RawEvent {
    kind: &'static str,
    detail: String,
    deliveries: Vec<Delivery>,
}

struct DeferredPress {
    at: Instant,
    position: Option<LogicalPoint>,
    button: String,
    target: String,
}

struct Line {
    at: Instant,
    text: String,
}

struct Trace {
    started: Instant,
    position: Option<LogicalPoint>,
    inside: bool,
    raw: Option<RawEvent>,
    deferred_press: Option<DeferredPress>,
    previous: Option<Snapshot>,
    grab: Option<(String, String)>,
    recent: VecDeque<Line>,
}

impl Trace {
    fn new() -> Self {
        Self {
            started: Instant::now(),
            position: None,
            inside: false,
            raw: None,
            deferred_press: None,
            previous: None,
            grab: None,
            recent: VecDeque::new(),
        }
    }

    fn record(&mut self, kind: &str, detail: &str) {
        self.record_at(self.position, kind, detail);
    }

    fn record_at(&mut self, point: Option<LogicalPoint>, kind: &str, detail: &str) {
        let (x, y) = point.map_or((None, None), |p| (Some(p.x), Some(p.y)));
        tracing::info!(target: "input", event = kind, x, y, "{detail}");
        let position = point.map_or_else(|| "—".into(), |p| format!("{:.1},{:.1}", p.x, p.y));
        let now = Instant::now();
        let text = format!(
            "{:>8.3}  {kind:<14} {position:<15} {detail}",
            (now - self.started).as_secs_f64()
        );
        self.recent.push_back(Line { at: now, text });
        self.trim(now);
    }

    fn trim(&mut self, now: Instant) {
        while self.recent.len() > MAX_HISTORY
            || self
                .recent
                .front()
                .is_some_and(|line| now - line.at > HISTORY)
        {
            self.recent.pop_front();
        }
    }

    fn deliver(&mut self, event: Delivery) {
        if event.kind == "caret"
            && self
                .raw
                .as_ref()
                .is_none_or(|raw| !matches!(raw.kind, "key" | "press"))
        {
            return;
        }
        let receiver = || (event.label.clone(), event.widget.clone());
        let owner = self.grab.clone();
        match event.kind.as_str() {
            "press" => self.grab = Some(receiver()),
            "release" => self.grab = None,
            "cancel" if owner.as_ref() == Some(&receiver()) => self.grab = None,
            _ => {}
        }
        if event.kind == "press"
            && let Some(deferred) = self.deferred_press.take()
        {
            self.record_at(
                deferred.position,
                "press",
                &format!(
                    "{} · {} accepted={} {} (delayed)",
                    event.label, event.widget, event.accepted, deferred.button
                ),
            );
        } else if let Some(raw) = &mut self.raw {
            raw.deliveries.push(event);
        } else {
            self.record(
                &event.kind,
                &format!(
                    "{} · {} accepted={}",
                    event.label, event.widget, event.accepted
                ),
            );
        }
        if self.grab != owner {
            let detail = self.grab.as_ref().map_or_else(
                || "released".into(),
                |(label, kind)| format!("{label} · {kind}"),
            );
            self.record("grab", &detail);
        }
    }

    fn flush(&mut self, snapshot: &Snapshot) {
        if (self
            .deferred_press
            .as_ref()
            .is_some_and(|press| press.at.elapsed() >= PRESS_WAIT)
            || self
                .raw
                .as_ref()
                .is_some_and(|raw| matches!(raw.kind, "press" | "release" | "cancel")))
            && let Some(press) = self.deferred_press.take()
        {
            self.record_at(
                press.position,
                "press",
                &format!("{} accepted=unobserved {}", press.target, press.button),
            );
        }
        let Some(raw) = self.raw.take() else {
            return;
        };
        let mut observed = false;
        let edited = raw.deliveries.iter().any(|event| event.kind == "edit");
        for event in raw.deliveries {
            if edited && event.kind == "caret" {
                continue;
            }
            let matches_raw = event.kind == raw.kind
                || raw.kind == "key" && matches!(event.kind.as_str(), "edit" | "caret")
                || raw.kind == "press" && event.kind == "caret";
            observed |= matches_raw && event.accepted;
            let detail = if matches_raw { raw.detail.as_str() } else { "" };
            self.record(
                if matches_raw { raw.kind } else { &event.kind },
                &format!(
                    "{} · {} accepted={} {detail}",
                    event.label, event.widget, event.accepted
                ),
            );
        }
        if observed {
            return;
        }
        let previous = self.previous.as_ref();
        let scroll_moved = || {
            snapshot
                .scan
                .wheel
                .iter()
                .find(|(region, pos)| {
                    previous.is_some_and(|before| {
                        before
                            .scan
                            .wheel
                            .iter()
                            .any(|(old, from)| old == region && from != pos)
                    })
                })
                .map(|(region, _)| region)
        };
        let old_press = previous
            .and_then(|old| old.scan.pressed.as_ref())
            .filter(|element| element.kind != "DragArea");
        let hit = snapshot.scan.hit.as_ref();
        let (receiver, accepted) = match raw.kind {
            "key" => (
                previous.and_then(|old| old.focus.as_ref()),
                (raw.detail == "Tab" && previous.is_some_and(|old| old.focus != snapshot.focus))
                    .then_some(true),
            ),
            "press" if snapshot.scan.pressed.is_some() => {
                (snapshot.scan.pressed.as_ref(), Some(true))
            }
            "release" if old_press.is_some() => (old_press, Some(true)),
            "scroll" if scroll_moved().is_some() => (scroll_moved(), Some(true)),
            "press"
                if previous.is_some_and(|old| {
                    old.popups
                        .iter()
                        .any(|popup| popup.interactive && !snapshot.popups.contains(popup))
                }) =>
            {
                self.record(
                    raw.kind,
                    &format!("Popup outside dismissal accepted=true {}", raw.detail),
                );
                return;
            }
            _ => (hit, None),
        };
        let target = receiver.map_or_else(|| "Window".into(), Element::named);
        if raw.kind == "press" && accepted.is_none() {
            // Flickable waits for the drag threshold before delivering a press
            // to its child. Keep the original coordinates and reconcile it.
            self.deferred_press = Some(DeferredPress {
                at: Instant::now(),
                position: self.position,
                button: raw.detail,
                target,
            });
            return;
        }
        let status = accepted.map_or(
            "unobserved",
            |accepted| if accepted { "true" } else { "false" },
        );
        self.record(
            raw.kind,
            &format!("{target} accepted={status} {}", raw.detail),
        );
    }

    fn sample(&mut self, ui: &MainWindow) {
        let debug = ui.global::<InputDebug>();
        let outlines = debug.get_outlines();
        let cursor = self.position.filter(|_| self.inside);
        let mut next = Snapshot::read(ui, cursor, outlines);
        self.flush(&next);

        let current = next.scan.hit.as_ref().or(next.scan.hovered.as_ref());
        let previous = self.previous.take();
        let prior = previous
            .as_ref()
            .and_then(|snap| snap.scan.hit.as_ref().or(snap.scan.hovered.as_ref()));
        if visible_name(current) != visible_name(prior) {
            if let Some(prior) = prior {
                self.record("leave", &prior.named());
            }
            if let Some(current) = current {
                self.record("enter", &current.named());
            }
            if let (Some(old), Some(new)) = (previous.as_ref(), current)
                && old.scan.cursor == next.scan.cursor
                && old.route == next.route
                && let Some(prior) = prior
            {
                self.record(
                    "target-changed",
                    &format!("{} → {}", prior.named(), new.named()),
                );
            }
        }
        if previous.as_ref().is_none_or(|old| old.focus != next.focus) {
            self.record("focus", &name(&next.focus));
        }
        if previous
            .as_ref()
            .is_none_or(|old| old.route != next.route || old.route_id != next.route_id)
        {
            self.record("navigate", &next.route);
        }
        let stack = next.overlays();
        let old_stack = previous
            .as_ref()
            .map(Snapshot::overlays)
            .unwrap_or_default();
        for old in old_stack.iter().rev().filter(|name| !stack.contains(name)) {
            self.record("overlay-close", old);
        }
        for new in stack.iter().filter(|name| !old_stack.contains(name)) {
            self.record("overlay-open", new);
        }
        if let Some(old) = previous.as_ref()
            && old.popups != next.popups
            && old_stack == stack
        {
            self.record("popup-replaced", &stack.join(" → "));
        }

        if let Some((label, _)) = self.grab.as_ref()
            && next.scan.pressed.is_none()
            && previous
                .as_ref()
                .is_some_and(|old| old.scan.pressed.is_some())
        {
            // A destroyed delegate can no longer emit Cancel.
            let label = label.clone();
            self.grab = None;
            self.record(
                "grab",
                &format!("{label} released (target removed or cancelled)"),
            );
        }
        let native_grab = |snap: &Snapshot| {
            snap.scan
                .pressed
                .clone()
                .filter(|owner| owner.kind != "TraceTouch")
        };
        let owner = native_grab(&next);
        if owner != previous.as_ref().and_then(native_grab) {
            self.record("grab", &format!("{} (native)", name(&owner)));
        }
        if debug.get_inspecting() {
            let hovered = current.cloned();
            set_text(debug.get_hover(), name(&hovered), |text| {
                debug.set_hover(text)
            });
            set_text(debug.get_focus(), name(&next.focus), |text| {
                debug.set_focus(text)
            });
            let grab = if owner.is_some() {
                name(&owner)
            } else {
                self.grab
                    .as_ref()
                    .map(|(label, kind)| format!("{label} · {kind}"))
                    .unwrap_or_else(|| name(&next.scan.pressed))
            };
            set_text(debug.get_grab(), grab, |text| debug.set_grab(text));
            set_text(
                debug.get_overlays(),
                if stack.is_empty() {
                    "—".into()
                } else {
                    stack.join(" → ")
                },
                |text| debug.set_overlays(text),
            );
            let lines = self
                .recent
                .iter()
                .rev()
                .take(PANEL_EVENTS)
                .map(|line| line.text.as_str().into())
                .collect::<Vec<slint::SharedString>>();
            use slint::Model;
            if !debug.get_events().iter().eq(lines.iter().cloned()) {
                debug.set_events(model(lines));
            }
        }
        if outlines {
            use slint::Model;
            let same = debug
                .get_regions()
                .iter()
                .eq(next.scan.regions.iter().cloned());
            if !same {
                debug.set_regions(model(std::mem::take(&mut next.scan.regions)));
            }
        }
        next.scan.regions.clear();
        self.previous = Some(next);
    }
}

fn set_text(current: slint::SharedString, next: String, set: impl FnOnce(slint::SharedString)) {
    if current.as_str() != next {
        set(next.into());
    }
}

#[derive(Clone, Default)]
pub(crate) struct Monitor(Rc<RefCell<Option<Trace>>>);

impl Monitor {
    pub fn observe(&self, ui: &MainWindow, event: &WindowEvent) {
        let mut state = self.0.borrow_mut();
        let Some(trace) = state.as_mut() else {
            return;
        };
        let (kind, detail) = match event {
            WindowEvent::CursorMoved { position, .. } => {
                if trace.raw.is_some() {
                    trace.sample(ui);
                }
                let scale = ui.window().scale_factor();
                let point = position.to_logical::<f32>(f64::from(scale));
                trace.position = Some(LogicalPoint::new(point.x, point.y));
                if !trace.inside {
                    trace.record(
                        "cursor-position",
                        &format!(
                            "physical=({:.2}, {:.2}) scale={scale}",
                            position.x, position.y
                        ),
                    );
                }
                trace.inside = true;
                return;
            }
            WindowEvent::CursorEntered { .. } => {
                trace.record_at(None, "cursor-enter", "Pointer entered window");
                return;
            }
            WindowEvent::CursorLeft { .. } => {
                if trace.raw.is_some() {
                    trace.sample(ui);
                }
                trace.record("cursor-leave", "Pointer left window");
                trace.inside = false;
                return;
            }
            WindowEvent::Focused(focused) => {
                trace.sample(ui);
                trace.record_at(
                    trace.position.filter(|_| trace.inside),
                    "window-focus",
                    &format!("focused={focused}"),
                );
                return;
            }
            WindowEvent::Resized(size) => {
                trace.record(
                    "window-resize",
                    &format!("{}×{} physical pixels", size.width, size.height),
                );
                return;
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                trace.record("window-scale", &format!("scale={scale_factor}"));
                return;
            }
            WindowEvent::Touch(touch) => {
                if trace.raw.is_some() {
                    trace.sample(ui);
                }
                let point = touch
                    .location
                    .to_logical::<f32>(f64::from(ui.window().scale_factor()));
                trace.position = Some(LogicalPoint::new(point.x, point.y));
                trace.inside = !matches!(touch.phase, TouchPhase::Cancelled);
                let kind = match touch.phase {
                    TouchPhase::Started => "press",
                    TouchPhase::Ended => "release",
                    TouchPhase::Cancelled => "cancel",
                    TouchPhase::Moved => return,
                };
                (kind, format!("Touch {}", touch.id))
            }
            WindowEvent::MouseInput { state, button, .. } => (
                if state.is_pressed() {
                    "press"
                } else {
                    "release"
                },
                format!("{button:?}"),
            ),
            WindowEvent::MouseWheel { delta, .. } => {
                let detail = match delta {
                    MouseScrollDelta::LineDelta(x, y) => format!("lines {x:.2},{y:.2}"),
                    MouseScrollDelta::PixelDelta(p) => format!("pixels {:.1},{:.1}", p.x, p.y),
                };
                ("scroll", detail)
            }
            WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed() => {
                // Printable key values, physical codes, and IME text are never recorded.
                (
                    "key",
                    match &event.logical_key {
                        Key::Named(key) => format!("{key:?}"),
                        _ => "text key".into(),
                    },
                )
            }
            _ => return,
        };
        trace.sample(ui);
        trace.raw = Some(RawEvent {
            kind,
            detail,
            deliveries: Vec::new(),
        });
    }

    pub fn shortcut(&self, name: &str) {
        if let Some(trace) = self.0.borrow_mut().as_mut() {
            trace.deliver(Delivery {
                kind: "key".into(),
                label: name.into(),
                widget: "Window shortcut".into(),
                accepted: true,
            });
        }
    }
}

pub(crate) fn install(ui: &MainWindow, ctx: &Context) -> Monitor {
    let monitor = Monitor::default();
    let timer = Timer::default();
    let debug = ui.global::<InputDebug>();

    let state = monitor.clone();
    debug.on_delivered(move |kind, label, widget, accepted| {
        if let Ok(mut state) = state.0.try_borrow_mut()
            && let Some(trace) = state.as_mut()
        {
            trace.deliver(Delivery {
                kind: kind.to_string(),
                label: clean(&label),
                widget: widget.to_string(),
                accepted,
            });
        }
    });

    let state = monitor.clone();
    let weak = ui.as_weak();
    debug.on_toggle(move |enabled| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let debug = ui.global::<InputDebug>();
        if debug.get_enabled() == enabled {
            return;
        }
        if enabled {
            let mut trace = Trace::new();
            trace.record("trace-start", "Input tracing on");
            state.0.replace(Some(trace));
            debug.set_enabled(true);
            let state = state.clone();
            let weak = ui.as_weak();
            timer.start(TimerMode::Repeated, SAMPLE, move || {
                if let Some(ui) = weak.upgrade()
                    && let Some(trace) = state.0.borrow_mut().as_mut()
                {
                    trace.sample(&ui);
                }
            });
        } else {
            timer.stop();
            debug.set_enabled(false);
            debug.set_outlines(false);
            debug.set_regions(Default::default());
            debug.set_events(Default::default());
            if let Some(mut trace) = state.0.take() {
                trace.record("trace-stop", "Input tracing off");
            }
        }
    });

    let weak = ui.as_weak();
    let state = monitor.clone();
    let ctx = ctx.clone();
    ui.global::<About>().on_record_bug(move || {
        // Capture after the button release and its trace callbacks finish.
        let weak = weak.clone();
        let state = state.clone();
        let ctx = ctx.clone();
        Timer::single_shot(Duration::ZERO, move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let text = if let Some(trace) = state.0.borrow_mut().as_mut() {
                trace.sample(&ui);
                trace.trim(Instant::now());
                trace
                    .recent
                    .iter()
                    .map(|line| line.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                String::from("Input tracing was off when this recording was saved.")
            };
            let about = ui.global::<About>();
            let screenshot = match ui.window().take_snapshot() {
                Ok(screenshot) => screenshot,
                Err(error) => {
                    about.set_recording(false);
                    about.set_record_status(
                        format!("Could not capture the Patina window: {error}").into(),
                    );
                    return;
                }
            };
            about.set_recording(true);
            ctx.submit(move |_, view| async move {
                let result = tokio::task::spawn_blocking(move || save(&text, screenshot)).await;
                view.update(move |ui| {
                    let about = ui.global::<About>();
                    about.set_recording(false);
                    about.set_record_status(
                        match result {
                            Ok(Ok(path)) => format!("Saved to {}", path.display()),
                            Ok(Err(error)) => format!("Could not save the recording: {error}"),
                            Err(error) => format!("Could not finish the recording: {error}"),
                        }
                        .into(),
                    );
                });
                Ok(())
            });
        });
    });
    if std::env::var("PATINA_DEBUG_INPUT").as_deref() == Ok("1") {
        debug.invoke_toggle(true);
    }
    monitor
}

fn save(trace: &str, pixels: SharedPixelBuffer<Rgba8Pixel>) -> io::Result<PathBuf> {
    let dir = pp_app::desktop::report_dir()
        .ok_or_else(|| io::Error::other("Patina's state directory is unavailable"))?;
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    // Reports can show private details. Windows profiles are already private to the user.
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir)?;
    let stamp = time::OffsetDateTime::now_utc().unix_timestamp();
    let mut file = tempfile::Builder::new()
        .prefix(&format!("patina-input-{stamp}-"))
        .suffix(".tmp")
        .tempfile_in(dir)?;
    let mut archive = zip::ZipWriter::new(file.as_file_mut());
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    archive.start_file("input.log", options)?;
    writeln!(
        archive,
        "Patina Player {} · UTC timestamp {stamp}",
        env!("CARGO_PKG_VERSION")
    )?;
    writeln!(
        archive,
        "Times are seconds from when tracing was enabled. Coordinates are logical window pixels."
    )?;
    writeln!(archive, "{trace}")?;
    archive.start_file("window.png", zip::write::SimpleFileOptions::default())?;
    use image::ImageEncoder;
    image::codecs::png::PngEncoder::new(&mut archive)
        .write_image(
            pixels.as_bytes(),
            pixels.width(),
            pixels.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(io::Error::other)?;
    archive.finish()?;
    file.as_file().sync_all()?;
    let path = file.path().with_extension("zip");
    file.persist_noclobber(&path).map_err(|error| error.error)?;
    Ok(path)
}
