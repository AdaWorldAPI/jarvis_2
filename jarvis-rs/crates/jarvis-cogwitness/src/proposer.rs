//! The model-worker boundary. **The only proposer here is a deterministic
//! MOCK.** It runs on its own thread, so that its lifetime is not the world's,
//! and it answers in the same cold text and microcode forms the
//! `lance-graph-flow` boundary parses. A passing witness with this mock proves
//! nothing about a real LLM, token savings or attention parity.
//!
//! Text crosses this boundary in both directions. That is the genuine
//! external boundary (model transport), so serialization here is allowed; the
//! resolver past it only sees typed values: `Candidate`, `Microcode`.

use std::sync::mpsc;
use std::thread;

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
    /// Bytes of question text sent (a proxy; a mock has no tokens).
    pub bytes_out: u64,
    /// Bytes of answer text received.
    pub bytes_in: u64,
    /// Workers started (the first start included).
    pub starts: u32,
}

/// The resolver's handle on the (mock) model worker.
pub struct ProposerHandle {
    tx: Option<mpsc::Sender<Msg>>,
    join: Option<thread::JoinHandle<()>>,
    script: MockScript,
    stats: ProposerStats,
}

impl ProposerHandle {
    /// Start a MOCK worker thread with `script`.
    #[must_use]
    pub fn spawn_mock(script: MockScript) -> Self {
        let mut h = ProposerHandle {
            tx: None,
            join: None,
            script,
            stats: ProposerStats::default(),
        };
        h.start();
        h
    }

    fn start(&mut self) {
        let (tx, rx) = mpsc::channel::<Msg>();
        let script = self.script;
        let join = thread::Builder::new()
            .name("jarvis0-mock-proposer".into())
            .spawn(move || {
                while let Ok(Msg::Ask(ask, reply)) = rx.recv() {
                    let _ = reply.send(mock_answer(script, &ask));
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
    /// [`Unavailable::Terminated`] when no worker is running.
    pub fn ask(&mut self, ask: Ask) -> Result<Answer, Unavailable> {
        self.stats.requests += 1;
        self.stats.bytes_out += match &ask {
            Ask::Candidate { question } | Ask::Microcode { question, .. } => question.len() as u64,
        };
        let Some(tx) = &self.tx else {
            self.stats.unavailable += 1;
            return Err(Unavailable::Terminated);
        };
        let (rtx, rrx) = mpsc::channel();
        if tx.send(Msg::Ask(ask, rtx)).is_err() {
            self.stats.unavailable += 1;
            return Err(Unavailable::Terminated);
        }
        let a = rrx.recv().map_err(|_| {
            self.stats.unavailable += 1;
            Unavailable::Terminated
        })?;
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

impl Drop for ProposerHandle {
    fn drop(&mut self) {
        self.terminate();
    }
}

/// The mock's whole behaviour. Pure.
fn mock_answer(script: MockScript, ask: &Ask) -> Answer {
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
