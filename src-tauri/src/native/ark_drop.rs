//! Drops from Ark, KDE's archive manager (issue #8).
//!
//! Ark doesn't drag files. It offers its D-Bus name and an object path, and
//! the drop target asks it to extract the dragged items into a folder
//! (`org.kde.ark.DndExtract.extractSelectedFilesTo`), which is what Dolphin
//! does. wry only handles drags that carry file URIs, so this hooks the
//! webview's GTK drag signals for Ark's drags and forwards them as `file-drag`
//! events with `ark` set; the frontend picks the folder and calls
//! [`super::ark_extract`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;
use tauri::{Emitter, PhysicalPosition, WebviewWindow};

use super::{ArkSource, EVENT_FILE_DRAG, FileDrag};

const SERVICE: &str = "application/x-kde-ark-dndextract-service";
const OBJECT_PATH: &str = "application/x-kde-ark-dndextract-path";

#[derive(Default)]
struct State {
    inside: Cell<bool>,
    /// GTK sends `drag-leave` right before `drag-drop`; a real leave is only
    /// reported if no drop follows (like wry does for file drags).
    leaving: Cell<bool>,
    position: Cell<Option<PhysicalPosition<f64>>>,
    service: RefCell<Option<String>>,
}

fn is_ark(ctx: &gdk::DragContext) -> bool {
    ctx.list_targets().iter().any(|a| a.name() == SERVICE)
}

/// GTK reports logical pixels; the frontend expects physical ones.
fn physical(widget: &gtk::Widget, x: i32, y: i32) -> PhysicalPosition<f64> {
    let scale = f64::from(widget.scale_factor());
    PhysicalPosition::new(f64::from(x) * scale, f64::from(y) * scale)
}

/// Hook the window's webview. Call once per window, after it is built.
pub fn install(window: &WebviewWindow) {
    let emitter = window.clone();
    let _ = window.with_webview(move |platform| {
        let widget: gtk::Widget = platform.inner().upcast();
        connect(&widget, emitter);
    });
}

fn connect(widget: &gtk::Widget, window: WebviewWindow) {
    let state = Rc::new(State::default());
    let emit = move |kind: &'static str, position: Option<PhysicalPosition<f64>>, ark: Option<ArkSource>| {
        let _ = window.emit(EVENT_FILE_DRAG, FileDrag { kind, paths: Vec::new(), position, ark });
    };
    let emit = Rc::new(emit);

    // Accept Ark's drags (WebKit would refuse them: no page handler takes them).
    {
        let (state, emit) = (state.clone(), emit.clone());
        widget.connect_drag_motion(move |w, ctx, x, y, time| {
            if !is_ark(ctx) {
                return false;
            }
            let pos = physical(w, x, y);
            state.leaving.set(false);
            let kind = if state.inside.replace(true) { "over" } else { "enter" };
            emit(kind, Some(pos), None);
            ctx.drag_status(gdk::DragAction::COPY, time);
            true
        });
    }
    {
        let (state, emit) = (state.clone(), emit.clone());
        widget.connect_drag_leave(move |_, ctx, _| {
            if !is_ark(ctx) || !state.inside.get() {
                return;
            }
            state.leaving.set(true);
            let (state, emit) = (state.clone(), emit.clone());
            glib::idle_add_local_once(move || {
                if state.leaving.replace(false) {
                    state.inside.set(false);
                    emit("leave", None, None);
                }
            });
        });
    }
    // On drop, fetch the service name, then the object path.
    {
        let state = state.clone();
        widget.connect_drag_drop(move |w, ctx, x, y, time| {
            if !is_ark(ctx) {
                return false;
            }
            state.leaving.set(false);
            state.position.set(Some(physical(w, x, y)));
            state.service.replace(None);
            w.drag_get_data(ctx, &gdk::Atom::intern(SERVICE), time);
            true
        });
    }
    widget.connect_drag_data_received(move |w, ctx, _, _, data, _, time| {
        if !is_ark(ctx) {
            return;
        }
        let target = data.target().name();
        if target != SERVICE && target != OBJECT_PATH {
            return;
        }
        // Ours, not WebKit's.
        w.stop_signal_emission_by_name("drag-data-received");
        let text = String::from_utf8_lossy(&data.data()).trim_end_matches('\0').trim().to_string();
        if target == SERVICE {
            state.service.replace(Some(text).filter(|s| !s.is_empty()));
            w.drag_get_data(ctx, &gdk::Atom::intern(OBJECT_PATH), time);
            return;
        }
        let service = state.service.take();
        let ok = service.is_some() && !text.is_empty();
        ctx.drop_finish(ok, time);
        state.inside.set(false);
        if let Some(service) = service.filter(|_| ok) {
            emit("drop", state.position.take(), Some(ArkSource { service, object_path: text }));
        } else {
            emit("leave", None, None);
        }
    });
}
