//! Open and Save through the iPadOS document picker.
//!
//! SolidCraft asks for a file with a future and keeps drawing until it resolves
//! (`file_picker.rs` in solidcraft-ui-egui). Here each ask becomes a [`Request`] the UIKit view
//! takes after a frame (`trigon_take_picker`) and presents; its answer comes back through
//! `trigon_picker_done` and resolves the future on the next frame. Everything runs on the main
//! thread, as the rest of the C API does.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use solidcraft_ui_egui::FilePickerFuture;
use solidcraft_ui_egui::Services;

/// What the view should show. Serialised for the view as JSON (`trigon.h`).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Request {
    pub id: u64,
    /// `open`: one existing file. `save`: a folder to write `name` into.
    pub kind: &'static str,
    /// The suggested file name (save), or what is being asked for (open).
    pub name: String,
    /// Extensions without the dot; empty means any file.
    pub extensions: Vec<String>,
}

#[derive(Default)]
struct Slot {
    answer: Option<Option<String>>,
    waker: Option<Waker>,
}

/// Requests not yet shown, and the futures waiting on an answer.
#[derive(Default)]
pub struct Bridge {
    next: u64,
    requests: VecDeque<Request>,
    waiting: HashMap<u64, Rc<RefCell<Slot>>>,
}

pub type Shared = Rc<RefCell<Bridge>>;

impl Bridge {
    /// The next request to present, left in place (the view may need a larger buffer).
    pub fn peek(&self) -> Option<&Request> {
        self.requests.front()
    }

    pub fn pop(&mut self) -> Option<Request> {
        self.requests.pop_front()
    }

    /// The user chose `path` (`None`: cancelled). False for an id nobody waits on.
    pub fn answer(&mut self, id: u64, path: Option<String>) -> bool {
        let Some(slot) = self.waiting.remove(&id) else { return false };
        let mut slot = slot.borrow_mut();
        slot.answer = Some(path);
        if let Some(waker) = slot.waker.take() {
            waker.wake();
        }
        true
    }

    fn ask(&mut self, kind: &'static str, name: &str, extensions: &[&str]) -> FilePickerFuture {
        self.next += 1;
        let id = self.next;
        let slot = Rc::new(RefCell::new(Slot::default()));
        self.waiting.insert(id, slot.clone());
        let extensions = extensions.iter().map(|e| e.trim_start_matches('.').to_string()).filter(|e| !e.is_empty()).collect();
        self.requests.push_back(Request { id, kind, name: name.to_string(), extensions });
        Box::pin(Answer(slot))
    }
}

struct Answer(Rc<RefCell<Slot>>);

impl Future for Answer {
    type Output = Option<String>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut slot = self.0.borrow_mut();
        match slot.answer.take() {
            Some(path) => Poll::Ready(path),
            None => {
                slot.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

/// Route SolidCraft's Open, Save and "choose a file" through `bridge`. There is no program
/// picker: iPadOS apps can't launch other programs.
pub fn install(services: &mut Services, bridge: &Shared) {
    let b = bridge.clone();
    services.pick_open = Some(Box::new(move |ext| b.borrow_mut().ask("open", "", ext)));
    let b = bridge.clone();
    services.pick_file = Some(Box::new(move |label, ext| b.borrow_mut().ask("open", label, ext)));
    let b = bridge.clone();
    services.pick_save = Some(Box::new(move |name, ext| b.borrow_mut().ask("save", name, ext)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::task::Wake;

    struct Flag(std::sync::atomic::AtomicBool);
    impl Wake for Flag {
        fn wake(self: Arc<Self>) {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    fn poll(f: &mut FilePickerFuture, flag: &Arc<Flag>) -> Poll<Option<String>> {
        let waker = Waker::from(flag.clone());
        f.as_mut().poll(&mut Context::from_waker(&waker))
    }

    #[test]
    fn a_save_waits_for_the_view_and_resolves_with_its_answer() {
        let bridge: Shared = Rc::default();
        let mut services = Services::default();
        install(&mut services, &bridge);
        let pick_save = services.pick_save.as_ref().map(|p| p("part.solidcraft", &[".solidcraft"]));
        let mut future = pick_save.into_iter().next().unwrap_or_else(|| Box::pin(std::future::ready(None)));
        let flag = Arc::new(Flag(false.into()));
        assert_eq!(poll(&mut future, &flag), Poll::Pending);

        let request = bridge.borrow_mut().pop();
        let expected = Request { id: 1, kind: "save", name: "part.solidcraft".into(), extensions: vec!["solidcraft".into()] };
        assert_eq!(request.as_ref(), Some(&expected));
        assert!(bridge.borrow().peek().is_none());

        assert!(bridge.borrow_mut().answer(1, Some("/docs/part.solidcraft".into())));
        assert!(flag.0.load(std::sync::atomic::Ordering::SeqCst), "the answer wakes the frame loop");
        assert_eq!(poll(&mut future, &flag), Poll::Ready(Some("/docs/part.solidcraft".into())));
        assert!(!bridge.borrow_mut().answer(1, None), "an id is answered once");
    }

    #[test]
    fn open_and_choose_a_file_both_ask_for_an_existing_file_and_cancel_resolves_none() {
        let bridge: Shared = Rc::default();
        let mut services = Services::default();
        install(&mut services, &bridge);
        let open = services.pick_open.as_ref().map(|p| p(&["step", "stp"]));
        let file = services.pick_file.as_ref().map(|p| p("Image", &["png"]));
        let mut futures: Vec<FilePickerFuture> = open.into_iter().chain(file).collect();
        assert_eq!(futures.len(), 2);
        let kinds: Vec<(&str, String)> = std::iter::from_fn(|| bridge.borrow_mut().pop()).map(|r| (r.kind, r.name)).collect();
        assert_eq!(kinds, [("open", String::new()), ("open", "Image".into())]);

        let flag = Arc::new(Flag(false.into()));
        assert!(bridge.borrow_mut().answer(2, None));
        assert!(futures.iter_mut().skip(1).all(|f| poll(f, &flag) == Poll::Ready(None)));
        assert!(futures.iter_mut().take(1).all(|f| poll(f, &flag) == Poll::Pending));
    }

    #[test]
    fn requests_serialise_for_the_view() {
        let r = Request { id: 7, kind: "open", name: String::new(), extensions: vec!["png".into()] };
        assert_eq!(serde_json::to_string(&r).ok().as_deref(), Some(r#"{"id":7,"kind":"open","name":"","extensions":["png"]}"#));
    }
}
