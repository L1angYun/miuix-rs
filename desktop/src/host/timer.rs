// SPDX-License-Identifier: GPL-3.0-only

//! A single deadline for an attached window. Wry retains its own ControlFlow.
//! The worker only posts an empty event, it never accesses UI state.

use super::{AppEvent, EventLoopProxy, Message};
use std::{
    io,
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread,
    time::Instant,
};

pub(super) struct Timer {
    sender: Sender<Option<Instant>>,
    deadline: Option<Instant>,
}

impl Timer {
    pub fn new(proxy: &EventLoopProxy<Message<AppEvent>>) -> io::Result<Self> {
        let proxy = proxy.clone();
        Self::spawn(move || {
            let _ = proxy.send_event(Message::Task(Box::new(|| {})));
        })
    }

    fn spawn(post: impl Fn() + Send + 'static) -> io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        // Dropping the last sender also interrupts recv_timeout on shutdown.
        thread::Builder::new()
            .name("miuix-frame".into())
            .spawn(move || {
                let mut next: Option<Instant> = None;
                loop {
                    if let Some(t) = next {
                        match receiver.recv_timeout(t.saturating_duration_since(Instant::now())) {
                            Ok(update) => next = update,
                            Err(RecvTimeoutError::Disconnected) => break,
                            Err(RecvTimeoutError::Timeout) => {
                                next = None;
                                post();
                            }
                        }
                    } else if let Ok(update) = receiver.recv() {
                        next = update;
                    } else {
                        break;
                    }
                }
            })?;
        Ok(Self {
            sender,
            deadline: None,
        })
    }

    pub fn schedule(&mut self, next: Option<Instant>) -> io::Result<()> {
        if self.deadline == next && next.is_none_or(|t| t > Instant::now()) {
            return Ok(());
        }
        self.deadline = next;
        self.sender
            .send(next)
            .map_err(|_| io::Error::other("Miuix frame timer stopped"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_new_deadline_wakes_once_and_cancellation_returns_to_idle() {
        let (send, receive) = mpsc::channel();
        let mut timer = Timer::spawn(move || {
            let _ = send.send(());
        })
        .unwrap();
        let late = Instant::now() + Duration::from_secs(30);
        timer.schedule(Some(late)).unwrap();
        timer.schedule(None).unwrap();
        timer.schedule(Some(Instant::now())).unwrap();
        receive.recv_timeout(Duration::from_secs(3)).unwrap();
        timer.schedule(Some(late)).unwrap();
        drop(timer);
        assert_eq!(
            receive.recv_timeout(Duration::from_secs(3)),
            Err(RecvTimeoutError::Disconnected)
        );
    }
}
