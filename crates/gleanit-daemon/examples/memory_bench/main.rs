#![forbid(unsafe_code)]

//! 记忆效果评测。用 `scripts/bench/memory.sh` 跑：它负责下载数据集、关掉后台回想。
//!
//! 全部经真的后台程序：公开格式灌进临时的 `GLEANIT_HOME`，再从钩子和 `recall` 工具取回。

mod data;
mod qa;
mod retrieval;
mod scenarios;
mod sea;

use std::fs;
use std::path::{Path, PathBuf};

type Outcome<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// 把报告里 `<!-- 名字:begin -->` 与 `<!-- 名字:end -->` 之间换成新的结果。
fn publish(report: &Path, section: &str, body: &str) -> Outcome<()> {
    let text = fs::read_to_string(report)?;
    let (begin, end) = (
        format!("<!-- {section}:begin -->"),
        format!("<!-- {section}:end -->"),
    );
    let (head, rest) = text.split_once(&begin).ok_or("报告里没有这一节的标记")?;
    let (_, tail) = rest.split_once(&end).ok_or("报告里这一节没有收尾标记")?;
    fs::write(
        report,
        format!("{head}{begin}\n{}\n{end}{tail}", body.trim_end()),
    )?;
    Ok(())
}

fn main() -> Outcome<()> {
    let mut args = std::env::args().skip(1);
    let cache = PathBuf::from(
        args.next()
            .ok_or("用法：memory_bench <缓存目录> <报告> [--qa]")?,
    );
    let report = PathBuf::from(args.next().ok_or("没有给报告的路径")?);
    let with_qa = args.next().as_deref() == Some("--qa");
    if std::env::var("GLEANIT_REFLECT").as_deref() != Ok("0") {
        return Err("请用 scripts/bench/memory.sh 运行：评测时后台回想必须关掉".into());
    }
    let homes = cache.join("homes");
    let _ = fs::remove_dir_all(&homes);
    fs::create_dir_all(&homes)?;

    publish(&report, "scenarios", &scenarios::run(&homes)?)?;
    let long = data::longmemeval(&cache.join("longmemeval_s_cleaned.json"))?;
    if with_qa {
        publish(
            &report,
            "qa",
            &qa::run(&long, &homes, &cache.join("answers"))?,
        )?;
    }
    let tables = retrieval::run("LongMemEval-S", &long, &homes)?;
    drop(long);
    let talks = data::locomo(&cache.join("locomo10.json"))?;
    let tables = tables + "\n" + &retrieval::run("LoCoMo", &talks, &homes)?;
    publish(&report, "retrieval", &tables)?;
    fs::remove_dir_all(&homes)?;
    println!("结果已写进 {}", report.display());
    Ok(())
}
