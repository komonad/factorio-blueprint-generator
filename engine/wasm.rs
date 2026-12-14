//! One byte buffer and one incremental search per worker. Clients copy the
//! response before the next call, as any export can grow the linear memory.

use crate::search::Search;
use serde_json::json;
use std::cell::RefCell;

const MAX_REQUEST: usize = 1 << 20;
thread_local! {
    static IO: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static RUN: RefCell<Option<Search>> = const { RefCell::new(None) };
}

#[no_mangle]
pub extern "C" fn fbg_alloc(n: usize) -> *mut u8 {
    if n > MAX_REQUEST {
        return std::ptr::null_mut();
    }
    IO.with(|buf| {
        let mut buf = buf.borrow_mut();
        buf.resize(n, 0);
        buf.as_mut_ptr()
    })
}

fn dispatch(op: u32) -> Result<String, String> {
    if op == 0 {
        return Ok(crate::catalog());
    }
    if matches!(op, 4 | 10) {
        return RUN.with(|run| {
            let mut state = run.borrow_mut();
            let job = state.as_mut().ok_or("没有正在运行的任务")?;
            if op == 4 {
                job.step();
            }
            if op == 4 && job.n < job.steps {
                return Ok(job.progress()?.to_string());
            }
            job.finish()
        });
    }
    IO.with(|buf| {
        let s = buf.borrow();
        let config = std::str::from_utf8(&s).map_err(|_| "配置需要 UTF-8 编码")?;
        match op {
            1 => crate::plan(config),
            2 => crate::generate(config),
            11 => crate::equipment(config),
            3 => {
                let job = Search::new(config)?;
                let steps = job.steps;
                RUN.with(|v| v.replace(Some(job)));
                Ok(json!({"step":0,"steps":steps}).to_string())
            }
            5 => crate::recipes(config),
            6 => crate::network(config, false),
            7 => crate::network(config, true),
            8 => {
                let source: serde_json::Value =
                    serde_json::from_str(config).map_err(|_| "需要蓝图交换串")?;
                crate::inspect(source["blueprint"].as_str().ok_or("缺少蓝图交换串")?)
            }
            9 => {
                #[derive(serde::Deserialize)]
                struct More {
                    attempts: usize,
                }
                let more: More = serde_json::from_str(config).map_err(|_| "请指定追加轮数")?;
                RUN.with(|run| {
                    let mut state = run.borrow_mut();
                    let job = state.as_mut().ok_or("没有正在运行的任务")?;
                    job.extend(more.attempts)?;
                    Ok(json!({"step":job.n,"steps":job.steps}).to_string())
                })
            }
            _ => Err("未知操作".into()),
        }
    })
}

#[no_mangle]
pub extern "C" fn fbg_run(op: u32) -> usize {
    let s = dispatch(op).unwrap_or_else(|err| json!({"error":err}).to_string());
    let n = s.len();
    IO.with(|buf| buf.replace(s.into_bytes()));
    n
}

#[no_mangle]
pub extern "C" fn fbg_output() -> *const u8 {
    IO.with(|buf| buf.borrow().as_ptr())
}
