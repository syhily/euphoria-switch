//! `pack-translation`:把 `patch/translate/*.jsonl` 合并成运行时 `translate.json`。

use std::path::PathBuf;

const USAGE: &str = "\
用法: pack-translation [--input <目录>] [--output <文件>]

默认输入 patch/translate,默认输出 target/translate/translate.json。";

fn main() {
    if let Err(error) = run() {
        eprintln!("pack-translation: {error}");
        std::process::exit(2);
    }
}

fn run() -> Result<(), String> {
    let mut input = PathBuf::from("patch/translate");
    let mut output = PathBuf::from("target/translate/translate.json");
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--input" => input = value(&mut args, "--input")?.into(),
            "--output" => output = value(&mut args, "--output")?.into(),
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => return Err(format!("未知参数 `{other}`\n{USAGE}")),
        }
    }

    let counts = yu_translate::pack(&input, &output)?;
    println!(
        "wrote {} (characters={} choices={} literals={} text={})",
        output.display(),
        counts.characters,
        counts.choices,
        counts.literals,
        counts.text
    );
    Ok(())
}

fn value(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    args.next()
        .ok_or_else(|| format!("{flag} 缺少参数\n{USAGE}"))
}
