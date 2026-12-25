use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};

use ueye::host::WindowWaker;

use super::{Release, Restart};

const FIRST_CHECK: Duration = Duration::from_secs(5);
const INTERVAL: Duration = Duration::from_secs(4 * 60 * 60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Current,
    Checking,
    Available(Release),
    Installing,
    Failed(String),
}

enum Request {
    Check,
    Install(Release),
}

enum Reply {
    Checked(Result<Option<Release>, String>),
    /// A check that nobody asked for.
    Found(Release),
    Ready(Result<Restart, String>),
}

/// The state of updates, kept current by a worker.
pub struct Updates {
    pub status: Status,
    /// The verified replacement, to launch once the window is gone.
    pub restart: Option<Restart>,
    dismissed: Option<String>,
    requests: Sender<Request>,
    replies: Receiver<Reply>,
}

impl Updates {
    /// Never looks for updates.
    pub fn idle() -> Self {
        let (requests, _) = mpsc::channel();
        let (_, replies) = mpsc::channel();
        Self::new(requests, replies)
    }

    pub fn start(waker: WindowWaker) -> Self {
        let (requests, inbox) = mpsc::channel();
        let (outbox, replies) = mpsc::channel();
        thread::spawn(move || {
            let mut wait = FIRST_CHECK;
            loop {
                let reply = match inbox.recv_timeout(wait) {
                    Ok(Request::Check) => Some(Reply::Checked(super::check())),
                    Ok(Request::Install(release)) => Some(Reply::Ready(super::install(&release))),
                    // Stay quiet about a missing connection.
                    Err(RecvTimeoutError::Timeout) => {
                        super::check().ok().flatten().map(Reply::Found)
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                wait = INTERVAL;
                if let Some(reply) = reply {
                    if outbox.send(reply).is_err() {
                        return;
                    }
                    waker.wake();
                }
            }
        });
        Self::new(requests, replies)
    }

    fn new(requests: Sender<Request>, replies: Receiver<Reply>) -> Self {
        Self {
            status: Status::Current,
            restart: None,
            dismissed: None,
            requests,
            replies,
        }
    }

    pub fn release(&self) -> Option<&Release> {
        match &self.status {
            Status::Available(release) => Some(release),
            _ => None,
        }
    }

    pub fn is_dismissed(&self) -> bool {
        self.release()
            .is_some_and(|release| self.dismissed.as_ref() == Some(&release.version))
    }

    pub fn dismiss(&mut self) {
        self.dismissed = self.release().map(|release| release.version.clone());
    }

    pub fn check(&mut self) {
        if !matches!(self.status, Status::Installing) {
            self.request(Request::Check, Status::Checking);
        }
    }

    pub fn install(&mut self) {
        if let Some(release) = self.release().cloned() {
            self.request(Request::Install(release), Status::Installing);
        }
    }

    fn request(&mut self, request: Request, status: Status) {
        self.status = match self.requests.send(request) {
            Ok(()) => status,
            Err(_) => Status::Failed("The updater stopped. Please restart WideShift.".into()),
        };
    }

    /// Takes in what the worker found. Returns whether anything changed.
    pub fn receive(&mut self) -> bool {
        let mut changed = false;
        while let Ok(reply) = self.replies.try_recv() {
            changed = true;
            self.status = match reply {
                Reply::Checked(Ok(Some(release))) => Status::Available(release),
                Reply::Checked(Ok(None)) => Status::Current,
                Reply::Checked(Err(error)) | Reply::Ready(Err(error)) => Status::Failed(error),
                Reply::Found(_) if matches!(self.status, Status::Checking | Status::Installing) => {
                    continue;
                }
                Reply::Found(release) => Status::Available(release),
                Reply::Ready(Ok(restart)) => {
                    self.restart = Some(restart);
                    Status::Installing
                }
            };
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(version: &str) -> Release {
        Release {
            version: version.into(),
            changes: Vec::new(),
            obstacle: None,
        }
    }

    #[test]
    fn a_background_find_never_interrupts_a_request() {
        let (requests, inbox) = mpsc::channel();
        let (outbox, replies) = mpsc::channel();
        let mut updates = Updates::new(requests, replies);
        assert!(!updates.receive());
        outbox.send(Reply::Found(release("5.0.0"))).unwrap();
        assert!(updates.receive());
        updates.dismiss();
        assert!(updates.is_dismissed());

        updates.install();
        assert!(matches!(inbox.try_recv(), Ok(Request::Install(r)) if r.version == "5.0.0"));
        outbox.send(Reply::Found(release("6.0.0"))).unwrap();
        updates.receive();
        assert_eq!(updates.status, Status::Installing);
        updates.check();
        assert!(inbox.try_recv().is_err());

        outbox.send(Reply::Ready(Err("offline".into()))).unwrap();
        updates.receive();
        assert_eq!(updates.status, Status::Failed("offline".into()));
        outbox.send(Reply::Found(release("6.0.0"))).unwrap();
        updates.receive();
        assert!(!updates.is_dismissed(), "a newer version shows again");
    }
}
