//! Single owner for the archive and texture caches. Superseded selections
//! are discarded both before decoding and before presenting a result.
use crate::{
    names::Names,
    session::{Preview, Session},
    types::*,
};
use anyhow::{Context, Result};
use eframe::egui;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Map,
    Thumbnail,
    Detail,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageRequest {
    pub key: u64,
    pub limit: u32,
    pub layer: u32,
    pub purpose: Purpose,
}

pub enum Action {
    Open { source: PathBuf, root: PathBuf },
    Browse(Location, Option<usize>),
    Select(Item),
    Image(ImageRequest),
}
pub struct Library {
    pub root: PathBuf,
    pub archives: Vec<Item>,
    pub names: usize,
    pub stores: usize,
}
pub enum Output {
    Open(Library, Listing),
    Browse(Listing, Option<usize>),
    Preview(Preview),
    Image(ImageRequest, Result<Arc<ImageData>, String>),
}
#[derive(Default)]
struct Backend {
    names: Option<Arc<Names>>,
    session: Option<Session>,
}
impl Backend {
    fn run(&mut self, action: Action) -> Result<Output> {
        if let Action::Open { source, root } = action {
            if self.names.is_none() {
                self.names = Some(Arc::new(Names::bundled()?));
            }
            let names = Arc::clone(self.names.as_ref().unwrap());
            let mut session = Session::open(&root, &source, names)?;
            let catalog = &mut session.catalog;
            let info = Library {
                root: catalog.root.clone(),
                archives: catalog.archives.clone(),
                names: catalog.names.len(),
                stores: catalog.stores.len(),
            };
            let listing = catalog.listing(&if source.is_file() {
                info.archives.clone()
            } else {
                Vec::new()
            })?;
            self.session = Some(session);
            return Ok(Output::Open(info, listing));
        }
        let session = self.session.as_mut().context("Open a game folder first")?;
        Ok(match action {
            Action::Open { .. } => unreachable!(),
            Action::Browse(path, i) => Output::Browse(session.catalog.listing(&path)?, i),
            Action::Select(item) => Output::Preview(session.preview(&item)?),
            Action::Image(r) => Output::Image(
                r,
                session
                    .images
                    .read(r.key, r.limit, r.layer)
                    .map(Arc::new)
                    .map_err(|e| format!("{e:#}")),
            ),
        })
    }
}

pub struct Worker {
    send: mpsc::Sender<(u64, Action)>,
    receive: mpsc::Receiver<(u64, Result<Output, String>)>,
    current: Arc<AtomicU64>,
}
impl Worker {
    pub fn spawn(ctx: egui::Context) -> Self {
        let (send, commands) = mpsc::channel();
        let (results, receive) = mpsc::channel();
        let current = Arc::new(AtomicU64::default());
        let ticket = current.clone();
        thread::spawn(move || {
            let mut backend = Backend::default();
            for (id, job) in commands {
                if ticket.load(Ordering::Acquire) != id {
                    continue;
                }
                let image = match &job {
                    Action::Image(r) => Some(*r),
                    _ => None,
                };
                let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    backend.run(job)
                })) {
                    Ok(r) => r.map_err(|e| format!("{e:#}")),
                    Err(_) => {
                        // Complete the individual request so a broken texture cannot
                        // leave every subsequent image waiting on the same slot.
                        let error = "Unexpected data in the selected resource".to_owned();
                        match image {
                            Some(r) => Ok(Output::Image(r, Err(error))),
                            None => Err(error),
                        }
                    }
                };
                if results.send((id, result)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self {
            send,
            receive,
            current,
        }
    }
    pub fn cancel(&self) {
        self.current.fetch_add(1, Ordering::AcqRel);
    }
    pub fn post(&self, action: Action) {
        let _ = self
            .send
            .send((self.current.load(Ordering::Acquire), action));
    }
    pub fn poll(&self) -> Option<Result<Output, String>> {
        let now = self.current.load(Ordering::Acquire);
        self.receive.try_iter().find(|r| r.0 == now).map(|r| r.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignore_stale_preview_and_cancelled_errors() {
        let (tx, rx) = mpsc::channel();
        let w = Worker {
            send: mpsc::channel().0,
            receive: rx,
            current: Arc::default(),
        };
        tx.send((0, Err("old".into()))).unwrap();
        w.cancel();
        tx.send((1, Ok(Output::Browse(Listing::default(), None))))
            .unwrap();
        assert!(matches!(w.poll(), Some(Ok(Output::Browse(..)))));
        assert!(w.poll().is_none());
    }
}
