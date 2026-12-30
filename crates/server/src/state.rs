use std::sync::Arc;

use edgepanel_core::{Config, LoginThrottle, SessionStore, SliderStore};
use edgepanel_store::Store;
use edgepanel_sys::{MetricsSampler, PtyManager};
use tokio::sync::{broadcast, mpsc};

#[derive(Debug, Clone, serde::Serialize)]
pub struct TaskEvent {
    pub task_id: i64,
    pub stream: String, // "stdout" | "stderr" | "status"
    pub line: String,
    pub status: Option<i64>,
}

pub struct QueuedTask {
    pub id: i64,
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub store: Arc<Store>,
    pub sessions: Arc<SessionStore>,
    pub sliders: Arc<SliderStore>,
    pub throttle: Arc<LoginThrottle>,
    pub metrics: Arc<MetricsSampler>,
    pub ptys: Arc<PtyManager>,
    pub task_tx: mpsc::UnboundedSender<QueuedTask>,
    pub task_events: broadcast::Sender<TaskEvent>,
}

impl AppState {
    pub fn new(config: Config, store: Store) -> Self {
        let store = Arc::new(store);
        let (task_tx, mut task_rx) = mpsc::unbounded_channel::<QueuedTask>();
        let (task_events, _) = broadcast::channel::<TaskEvent>(256);

        let worker_store = store.clone();
        let worker_events = task_events.clone();
        tokio::spawn(async move {
            use tokio::io::{AsyncBufReadExt, BufReader};
            use tokio::process::Command;

            while let Some(job) = task_rx.recv().await {
                let _ = worker_store.update_task_status(job.id, 2); // running
                let _ = worker_events.send(TaskEvent {
                    task_id: job.id,
                    stream: "status".into(),
                    line: format!("开始执行: {} {}", job.program, job.args.join(" ")),
                    status: Some(2),
                });

                let spawn_res = Command::new(&job.program)
                    .args(&job.args)
                    .env("DEBIAN_FRONTEND", "noninteractive")
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped())
                    .spawn();

                let mut child = match spawn_res {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = worker_store.update_task_status(job.id, -1);
                        let _ = worker_events.send(TaskEvent {
                            task_id: job.id,
                            stream: "status".into(),
                            line: format!("启动失败: {e}"),
                            status: Some(-1),
                        });
                        continue;
                    }
                };

                let tx_out = worker_events.clone();
                let out_task = child.stdout.take().map(|out| {
                    let id = job.id;
                    tokio::spawn(async move {
                        let mut lines = BufReader::new(out).lines();
                        while let Ok(Some(line)) = lines.next_line().await {
                            let _ = tx_out.send(TaskEvent {
                                task_id: id,
                                stream: "stdout".into(),
                                line,
                                status: None,
                            });
                        }
                    })
                });

                let tx_err = worker_events.clone();
                let err_task = child.stderr.take().map(|err| {
                    let id = job.id;
                    tokio::spawn(async move {
                        let mut lines = BufReader::new(err).lines();
                        while let Ok(Some(line)) = lines.next_line().await {
                            let _ = tx_err.send(TaskEvent {
                                task_id: id,
                                stream: "stderr".into(),
                                line,
                                status: None,
                            });
                        }
                    })
                });

                let code = child.wait().await.ok().and_then(|s| s.code()).unwrap_or(-1);
                if let Some(t) = out_task {
                    let _ = t.await;
                }
                if let Some(t) = err_task {
                    let _ = t.await;
                }
                let final_status = if code == 0 { 1 } else { -1 };
                let _ = worker_store.update_task_status(job.id, final_status);
                let _ = worker_events.send(TaskEvent {
                    task_id: job.id,
                    stream: "status".into(),
                    line: if code == 0 {
                        "执行成功".into()
                    } else {
                        format!("执行失败 (退出码 {code})")
                    },
                    status: Some(final_status),
                });
            }
        });

        let metrics = Arc::new(MetricsSampler::new());
        let mon_store = store.clone();
        let mon_sampler = MetricsSampler::new();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(60));
            let mut primed = false;
            loop {
                ticker.tick().await;
                if mon_store.get_option_or("monitor_status", "close") != "open" {
                    primed = false;
                    continue;
                }
                let stat_all = mon_store.get_option_or("monitor_stat_all", "close") == "open";
                let snap = mon_sampler.sample_full(None, None, stat_all);
                if !primed {
                    // First sample establishes counter baseline so deltas aren't zero/garbage.
                    primed = true;
                    continue;
                }
                let mem_pct = if snap.memory[1] > 0 {
                    (snap.memory[0] as f64 / snap.memory[1] as f64) * 100.0
                } else {
                    0.0
                };
                let _ = mon_store.record_metric(&edgepanel_store::MetricPoint {
                    addtime: snap.timestamp,
                    cpu: snap.cpu.unwrap_or(0.0),
                    mem: mem_pct,
                    load_one: snap.load[0],
                    load_five: snap.load[1],
                    load_fifteen: snap.load[2],
                    net_up: snap.up.unwrap_or(0) as f64,
                    net_down: snap.down.unwrap_or(0) as f64,
                    disk_read_bytes: snap.disk_read_bps.unwrap_or(0) as f64,
                    disk_write_bytes: snap.disk_write_bps.unwrap_or(0) as f64,
                    disk_read_count: snap.disk_read_count_delta as i64,
                    disk_write_count: snap.disk_write_count_delta as i64,
                    disk_time_ms: snap.disk_time_ms.unwrap_or(0) as i64,
                });
                let days = mon_store
                    .get_option_or("monitor_day", "7")
                    .parse::<i64>()
                    .unwrap_or(7)
                    .clamp(1, 90);
                let _ = mon_store.prune_metrics(snap.timestamp - days * 86400);
            }
        });

        Self {
            config: Arc::new(config),
            store,
            sessions: Arc::new(SessionStore::new()),
            sliders: Arc::new(SliderStore::new()),
            throttle: Arc::new(LoginThrottle::new()),
            metrics,
            ptys: Arc::new(PtyManager::new()),
            task_tx,
            task_events,
        }
    }

    pub fn enqueue_task(
        &self,
        title: &str,
        task_type: &str,
        program: &str,
        args: Vec<String>,
    ) -> edgepanel_core::AppResult<i64> {
        let cmd_str = format!("{program} {}", args.join(" "));
        let id = self.store.add_task(title, task_type, &cmd_str)?;
        self.task_tx
            .send(QueuedTask {
                id,
                program: program.to_string(),
                args,
            })
            .map_err(|e| edgepanel_core::AppError::Internal(e.to_string()))?;
        Ok(id)
    }
}
