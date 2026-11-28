//! Runs a slow maker of in-between pictures on its own thread, so the UI never waits for it
//! (frame generation, D-020).
//!
//! Only the newest request matters: one that is still waiting when a newer one comes is dropped,
//! and a finished picture for an older request is thrown away. The maker is created on the
//! thread too, because loading it can take seconds and graphics libraries tie their state to
//! the thread that made it.

use std::fmt;
use std::io;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;

/// Makes the picture halfway between two others.
pub trait InBetweenMaker<Picture> {
    /// The picture halfway between `earlier` and `newer`.
    ///
    /// # Errors
    /// Returns why no picture could be made. The maker is not asked again after an error.
    fn make(&mut self, earlier: &Picture, newer: &Picture) -> Result<Picture, MakerError>;
}

/// Why an in-between maker cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MakerError(pub String);

impl fmt::Display for MakerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for MakerError {}

/// What [`MakerThread::collect`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MakerReply<Picture> {
    /// The newest request is not finished.
    NotYet,
    /// The picture for the newest request. Handed out once.
    Made(Picture),
    /// The maker failed and will make nothing more.
    Failed(MakerError),
}

struct Request<Picture> {
    number: u64,
    earlier: Picture,
    newer: Picture,
}

struct Finished<Picture> {
    number: u64,
    outcome: Result<Picture, MakerError>,
}

/// The UI's handle to a maker running on its own thread. Dropping it ends the thread once the
/// picture in hand is finished, without waiting for that.
pub struct MakerThread<Picture> {
    requests: Sender<Request<Picture>>,
    finished: Receiver<Finished<Picture>>,
    newest_number: u64,
}

impl<Picture: Send + 'static> MakerThread<Picture> {
    /// Starts a thread that calls `create` once and then makes the pictures asked for.
    ///
    /// # Errors
    /// Returns an error if the thread cannot be started. A failing `create` is reported by
    /// [`Self::collect`] instead.
    pub fn start<Maker: InBetweenMaker<Picture>>(
        create: impl FnOnce() -> Result<Maker, MakerError> + Send + 'static,
    ) -> io::Result<Self> {
        let (requests, request_receiver) = mpsc::channel();
        let (finished_sender, finished) = mpsc::channel();
        thread::Builder::new()
            .name("portacap-in-between".into())
            .spawn(move || run_maker(create, &request_receiver, &finished_sender))?;
        Ok(Self { requests, finished, newest_number: 0 })
    }

    /// Asks for the picture between `earlier` and `newer`, replacing any earlier request.
    /// Never blocks.
    pub fn ask(&mut self, earlier: Picture, newer: Picture) {
        self.newest_number += 1;
        let request = Request { number: self.newest_number, earlier, newer };
        // A stopped thread is reported by `collect`.
        let _ = self.requests.send(request);
    }

    /// Looks for the newest request's picture, or a failure. Never blocks.
    pub fn collect(&mut self) -> MakerReply<Picture> {
        loop {
            match self.finished.try_recv() {
                Ok(Finished { outcome: Err(error), .. }) => return MakerReply::Failed(error),
                Ok(Finished { number, outcome: Ok(picture) }) if number == self.newest_number => {
                    return MakerReply::Made(picture);
                }
                Ok(_) => {}
                Err(TryRecvError::Empty) => return MakerReply::NotYet,
                Err(TryRecvError::Disconnected) => {
                    let reason = "the in-between picture thread stopped".to_string();
                    return MakerReply::Failed(MakerError(reason));
                }
            }
        }
    }
}

/// The thread's work: until the handle is dropped or the maker fails.
fn run_maker<Picture, Maker: InBetweenMaker<Picture>>(
    create: impl FnOnce() -> Result<Maker, MakerError>,
    requests: &Receiver<Request<Picture>>,
    finished: &Sender<Finished<Picture>>,
) {
    let mut maker = match create() {
        Ok(maker) => maker,
        Err(error) => {
            let _ = finished.send(Finished { number: 0, outcome: Err(error) });
            return;
        }
    };
    while let Ok(mut request) = requests.recv() {
        while let Ok(newer_request) = requests.try_recv() {
            request = newer_request;
        }
        let outcome = maker.make(&request.earlier, &request.newer);
        let is_failed = outcome.is_err();
        let is_unwanted = finished.send(Finished { number: request.number, outcome }).is_err();
        if is_failed || is_unwanted {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// Stands for a picture with a number, and makes the number halfway between two. Each
    /// picture waits for a permit, so a test decides when the maker is busy.
    struct Halfway {
        permits: Receiver<()>,
    }

    impl InBetweenMaker<u32> for Halfway {
        fn make(&mut self, earlier: &u32, newer: &u32) -> Result<u32, MakerError> {
            self.permits.recv().map_err(|error| MakerError(error.to_string()))?;
            Ok(u32::midpoint(*earlier, *newer))
        }
    }

    fn halfway_thread() -> (MakerThread<u32>, Sender<()>) {
        let (permit_sender, permits) = mpsc::channel();
        let thread = MakerThread::start(move || Ok(Halfway { permits })).expect("thread starts");
        (thread, permit_sender)
    }

    /// Collects until something other than "not yet" comes back.
    fn wait_for(thread: &mut MakerThread<u32>) -> MakerReply<u32> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let reply = thread.collect();
            if reply != MakerReply::NotYet {
                return reply;
            }
            assert!(Instant::now() < deadline, "no reply within 5 s");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_picture_comes_back_once() {
        let (mut thread, permits) = halfway_thread();
        thread.ask(10, 20);
        assert_eq!(thread.collect(), MakerReply::NotYet);
        permits.send(()).expect("maker waits");
        assert_eq!(wait_for(&mut thread), MakerReply::Made(15));
        assert_eq!(thread.collect(), MakerReply::NotYet);
    }

    #[test]
    fn only_the_newest_request_is_answered() {
        let (mut thread, permits) = halfway_thread();
        thread.ask(10, 20);
        thread.ask(20, 30);
        thread.ask(30, 50);
        // Enough for every request, however many the thread had already taken.
        for _ in 0..3 {
            permits.send(()).expect("maker waits");
        }
        assert_eq!(wait_for(&mut thread), MakerReply::Made(40));
    }

    #[test]
    fn a_maker_that_cannot_start_reports_why() {
        let create = || Err::<Halfway, _>(MakerError("no graphics card".to_string()));
        let mut thread = MakerThread::start(create).expect("thread starts");
        let expected = MakerError("no graphics card".to_string());
        assert_eq!(wait_for(&mut thread), MakerReply::Failed(expected));
    }

    #[test]
    fn a_failed_picture_ends_the_maker() {
        let (mut thread, permits) = halfway_thread();
        drop(permits);
        thread.ask(1, 3);
        assert!(matches!(wait_for(&mut thread), MakerReply::Failed(_)));
        thread.ask(3, 5);
        assert!(matches!(wait_for(&mut thread), MakerReply::Failed(_)));
    }
}
