//! A small pool that runs programs in the background for `ppm.spawn`.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

/// How many programs run at once.
const WORKERS: usize = 6;

pub struct Job {
    pub id: u64,
    /// A queued job is replaced by a newer one with the same key.
    pub key: Option<String>,
    pub argv: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(&'static str, OsString)>,
}

pub struct Finished {
    pub id: u64,
    pub ok: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

type Queue = Arc<(Mutex<VecDeque<Job>>, Condvar)>;

pub struct Jobs {
    queue: Queue,
    results: Receiver<Finished>,
}

/// Build a command that never waits for input nor follows an inherited repository.
pub fn command(argv0: &str) -> Command {
    let mut command = Command::new(argv0);
    command
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env("GH_PROMPT_DISABLED", "1");
    command
}

impl Jobs {
    pub fn new() -> Self {
        let queue: Queue = Arc::default();
        let (tx, results) = channel();
        for _ in 0..WORKERS {
            let (queue, tx) = (queue.clone(), tx.clone());
            thread::spawn(move || work(&queue, &tx));
        }
        Self { queue, results }
    }

    /// Queue a job, in front of the others if `urgent`. Returns the ids of jobs
    /// it replaced, which will never finish.
    pub fn push(&self, job: Job, urgent: bool) -> Vec<u64> {
        let (lock, ready) = &*self.queue;
        let mut queue = lock.lock().unwrap();
        let mut replaced = Vec::new();
        if job.key.is_some() {
            queue.retain(|queued| {
                let same = queued.key == job.key;
                if same {
                    replaced.push(queued.id);
                }
                !same
            });
        }
        if urgent {
            queue.push_front(job);
        } else {
            queue.push_back(job);
        }
        ready.notify_one();
        replaced
    }

    pub fn finished(&self) -> Option<Finished> {
        self.results.try_recv().ok()
    }
}

fn work(queue: &Queue, tx: &Sender<Finished>) {
    let (lock, ready) = &**queue;
    loop {
        let job = {
            let mut queue = ready
                .wait_while(lock.lock().unwrap(), |q| q.is_empty())
                .unwrap();
            queue.pop_front().unwrap()
        };
        let result = match job.argv.split_first() {
            Some((program, args)) => command(program)
                .args(args)
                .current_dir(&job.cwd)
                .envs(job.env)
                .env("GIT_TERMINAL_PROMPT", "0")
                .stdin(Stdio::null())
                .output()
                .map_err(|e| format!("cannot run {program}: {e}")),
            None => Err("empty command".into()),
        };
        let finished = match result {
            Ok(out) => Finished {
                id: job.id,
                ok: out.status.success(),
                stdout: out.stdout,
                stderr: out.stderr,
            },
            Err(e) => Finished {
                id: job.id,
                ok: false,
                stdout: Vec::new(),
                stderr: e.into_bytes(),
            },
        };
        if tx.send(finished).is_err() {
            return;
        }
    }
}
