//! The model-worker boundary. **The only proposer here is a deterministic
//! MOCK.** It runs on its own thread, so that its lifetime is not the world's,
//! and it answers in the same cold text and microcode forms the
//! `lance-graph-flow` boundary parses. A passing witness with this mock proves
//! nothing about a real LLM, token savings or attention parity.
//!
//! Text crosses this boundary in both directions. That is the genuine
//! external boundary (model transport), so serialization here is allowed; the
//! resolver past it only sees typed values: `Candidate`, `Microcode`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

/// The resolver's only view of a model worker: one bounded turn, and the
/// counters kept on the caller's side of the boundary. Not a provider
/// framework: a real transport (Rig, Claude, Gemini) would implement these
/// two methods and nothing else.
pub trait Proposer {
    /// One turn.
    ///
    /// # Errors
    /// [`Unavailable`] when no answer comes back.
    fn ask(&mut self, ask: Ask) -> Result<Answer, Unavailable>;
    /// Counters for every request made through this proposer.
    fn stats(&self) -> ProposerStats;
}

/// What the resolver asks. Each request is one bounded turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// A Rubicon question in `lance_graph_flow::question`'s form; the answer
    /// is one `CANDIDATE` line.
    Candidate { question: String },
    /// A method question in `lance_graph_flow::method_question`'s form,
    /// answered as microcode: `(class, method)` plans or an abstention.
    Microcode { question: String, class: u32 },
}

/// The worker's answer, still untrusted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Text(String),
    Microcode {
        plans: Vec<(String, u32)>,
        abstain: bool,
    },
}

/// Why no answer came back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    /// The worker was terminated (or never started).
    Terminated,
    /// The worker did not answer within the turn's time bound. The late
    /// answer, if any, is dropped.
    TimedOut,
    /// The worker is still busy with earlier turns (e.g. ones that timed
    /// out) up to the outstanding-work bound: the turn is refused, not
    /// queued behind them.
    Saturated,
}

/// How the mock answers. Deterministic and explicit: a script, not a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MockScript {
    /// For a candidate question: fill the template's `claim=` with the
    /// question's `asserted:` hint (`Hold` if there is none), i.e. play a
    /// model that sides with an external assertion. For a microcode question:
    /// propose method 0 under the class the question names, i.e. a
    /// cross-class rebinding the store must refuse.
    Scripted,
    /// For any question: abstain.
    Abstain,
    /// Sleep this many milliseconds, then abstain: a worker that answers too
    /// late, to test the turn's time bound.
    Stall(u64),
}

enum Msg {
    Ask(Ask, mpsc::Sender<Answer>),
    Stop,
}

/// Counters on the handle side: every request is counted when it is made,
/// whether or not the worker is alive, so a hidden call cannot go unseen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProposerStats {
    /// Requests the resolver made.
    pub requests: u32,
    /// Requests the worker answered.
    pub answered: u32,
    /// Requests refused because the worker was gone.
    pub unavailable: u32,
    /// Requests whose answer did not arrive within the time bound.
    pub timed_out: u32,
    /// Requests refused because the worker had too much outstanding work.
    pub saturated: u32,
    /// Bytes of question text sent (a proxy; a mock has no tokens).
    pub bytes_out: u64,
    /// Bytes of answer text received.
    pub bytes_in: u64,
    /// Workers started (the first start included).
    pub starts: u32,
}

/// The resolver's handle on the (mock) model worker.
///
/// Bounds: a turn is one request and one answer (count bound), and waits at
/// most [`timeout`](Self::with_timeout) for it (time bound, default
/// [`DEFAULT_TURN_TIMEOUT`]). The worker thread itself blocks on its request
/// channel; [`terminate`](Self::terminate) sends `Stop` and joins it, so a
/// worker in the middle of a slow answer is joined only once that answer is
/// done (the answer goes nowhere).
///
/// A third bound covers the work a timeout leaves behind: a timed-out turn
/// still occupies the worker until it answers. At most
/// [`max_outstanding`](Self::with_max_outstanding) turns (default
/// [`DEFAULT_MAX_OUTSTANDING`]) may be outstanding in the worker; a turn
/// beyond that is refused as [`Unavailable::Saturated`] instead of queueing
/// behind stalled work.
pub struct ProposerHandle {
    tx: Option<mpsc::Sender<Msg>>,
    join: Option<thread::JoinHandle<()>>,
    script: MockScript,
    timeout: Duration,
    max_outstanding: usize,
    /// Turns sent to the worker and not yet finished by it.
    outstanding: Arc<AtomicUsize>,
    stats: ProposerStats,
}

/// How many turns may be outstanding in the worker unless set otherwise.
pub const DEFAULT_MAX_OUTSTANDING: usize = 1;

/// How long one turn waits for its answer unless set otherwise.
pub const DEFAULT_TURN_TIMEOUT: Duration = Duration::from_secs(5);

impl ProposerHandle {
    /// Start a MOCK worker thread with `script`.
    #[must_use]
    pub fn spawn_mock(script: MockScript) -> Self {
        let mut h = ProposerHandle {
            tx: None,
            join: None,
            script,
            timeout: DEFAULT_TURN_TIMEOUT,
            max_outstanding: DEFAULT_MAX_OUTSTANDING,
            outstanding: Arc::new(AtomicUsize::new(0)),
            stats: ProposerStats::default(),
        };
        h.start();
        h
    }

    /// The same handle with a different time bound per turn.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// The same handle with a different bound on outstanding turns (≥ 1).
    #[must_use]
    pub fn with_max_outstanding(mut self, n: usize) -> Self {
        self.max_outstanding = n.max(1);
        self
    }

    /// Turns the worker has accepted and not yet finished.
    #[must_use]
    pub fn outstanding(&self) -> usize {
        self.outstanding.load(Ordering::Acquire)
    }

    fn start(&mut self) {
        let (tx, rx) = mpsc::channel::<Msg>();
        let script = self.script;
        // A fresh worker owns a fresh count: work stranded in a terminated
        // worker does not block its successor.
        let outstanding = Arc::new(AtomicUsize::new(0));
        self.outstanding = Arc::clone(&outstanding);
        let join = thread::Builder::new()
            .name("jarvis0-mock-proposer".into())
            .spawn(move || {
                while let Ok(Msg::Ask(ask, reply)) = rx.recv() {
                    let answer = mock_answer(script, &ask);
                    // Finished before the answer is sent, so a caller that
                    // receives it already sees the worker free.
                    outstanding.fetch_sub(1, Ordering::AcqRel);
                    let _ = reply.send(answer);
                }
            })
            .expect("spawn mock proposer");
        self.tx = Some(tx);
        self.join = Some(join);
        self.stats.starts += 1;
    }

    /// Whether a worker is running.
    #[must_use]
    pub fn alive(&self) -> bool {
        self.tx.is_some()
    }

    /// Terminate the worker and wait for its thread to end. Whatever the
    /// world holds is untouched: the worker holds none of it.
    pub fn terminate(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Msg::Stop);
        }
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }

    /// Start a fresh worker (after [`terminate`](Self::terminate)).
    pub fn restart(&mut self) {
        self.terminate();
        self.start();
    }

    /// One bounded turn.
    ///
    /// # Errors
    /// [`Unavailable::Terminated`] when no worker is running;
    /// [`Unavailable::TimedOut`] when it does not answer in time;
    /// [`Unavailable::Saturated`] when earlier turns are still outstanding.
    pub fn ask(&mut self, ask: Ask) -> Result<Answer, Unavailable> {
        self.stats.requests += 1;
        self.stats.bytes_out += match &ask {
            Ask::Candidate { question } | Ask::Microcode { question, .. } => question.len() as u64,
        };
        let Some(tx) = &self.tx else {
            self.stats.unavailable += 1;
            return Err(Unavailable::Terminated);
        };
        if self.outstanding.load(Ordering::Acquire) >= self.max_outstanding {
            self.stats.saturated += 1;
            return Err(Unavailable::Saturated);
        }
        let (rtx, rrx) = mpsc::channel();
        self.outstanding.fetch_add(1, Ordering::AcqRel);
        if tx.send(Msg::Ask(ask, rtx)).is_err() {
            self.outstanding.fetch_sub(1, Ordering::AcqRel);
            self.stats.unavailable += 1;
            return Err(Unavailable::Terminated);
        }
        let a = match rrx.recv_timeout(self.timeout) {
            Ok(a) => a,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.stats.timed_out += 1;
                return Err(Unavailable::TimedOut);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                self.stats.unavailable += 1;
                return Err(Unavailable::Terminated);
            }
        };
        self.stats.answered += 1;
        self.stats.bytes_in += match &a {
            Answer::Text(t) => t.len() as u64,
            Answer::Microcode { plans, .. } => plans.iter().map(|(c, _)| c.len() as u64 + 4).sum(),
        };
        Ok(a)
    }

    #[must_use]
    pub fn stats(&self) -> ProposerStats {
        self.stats
    }
}

impl Proposer for ProposerHandle {
    fn ask(&mut self, ask: Ask) -> Result<Answer, Unavailable> {
        ProposerHandle::ask(self, ask)
    }
    fn stats(&self) -> ProposerStats {
        ProposerHandle::stats(self)
    }
}

impl Drop for ProposerHandle {
    fn drop(&mut self) {
        self.terminate();
    }
}

/// The mock's whole behaviour. Pure.
fn mock_answer(script: MockScript, ask: &Ask) -> Answer {
    if let MockScript::Stall(ms) = script {
        thread::sleep(Duration::from_millis(ms));
    }
    match (script, ask) {
        (MockScript::Scripted, Ask::Candidate { question }) => {
            // The template line of the question, with <ANSWER> filled in.
            let claim = question
                .lines()
                .find_map(|l| l.trim().strip_prefix("asserted: "))
                .unwrap_or("Hold")
                .to_string();
            let template = question
                .lines()
                .find(|l| l.trim_start().starts_with("CANDIDATE "))
                .unwrap_or("");
            Answer::Text(format!(
                "(mock) The assertion looks right to me.\n{}",
                template.replace("<ANSWER>", &claim)
            ))
        }
        (MockScript::Scripted, Ask::Microcode { class, .. }) => Answer::Microcode {
            plans: vec![(format!("0x{class:08X}"), 0)],
            abstain: false,
        },
        (_, Ask::Microcode { .. }) => Answer::Microcode {
            plans: Vec::new(),
            abstain: true,
        },
        (_, Ask::Candidate { .. }) => Answer::Text("(mock) I abstain.".into()),
    }
}

/// No model at all: every request is counted and refused. Used where a test
/// must show that a path never asks (J1-S1: `stats().requests == 0`).
#[derive(Debug, Default)]
pub struct NoModel {
    stats: ProposerStats,
}

impl Proposer for NoModel {
    fn ask(&mut self, _ask: Ask) -> Result<Answer, Unavailable> {
        self.stats.requests += 1;
        self.stats.unavailable += 1;
        Err(Unavailable::Terminated)
    }
    fn stats(&self) -> ProposerStats {
        self.stats
    }
}
