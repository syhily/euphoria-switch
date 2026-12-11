use std::path::PathBuf;

const USAGE: &str = "\
usage: pack-translation [--input <dir>] [--output <file>]

Defaults: input switch/assets/translate, output target/translate/translate.json.
Input layout: metadata.json + <group>/<group>.jsonl + scenes/s<scene>.jsonl
(*.jp.jsonl and *.human.jsonl under scenes/ are review references and are ignored).";

fn main() {
    if let Err(error) = run() {
        eprintln!("pack-translation: {error}");
        std::process::exit(2);
    }
}

fn run() -> Result<(), String> {
    let mut input = PathBuf::from("switch/assets/translate");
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
            other => return Err(format!("unknown argument `{other}`\n{USAGE}")),
        }
    }

    let counts = yu_translate::pack(&input, &output)?;
    println!(
        "wrote {} (characters={} choices={} literals={} text={} scenes={})",
        output.display(),
        counts.characters,
        counts.choices,
        counts.literals,
        counts.text,
        counts.scenes
    );
    Ok(())
}

fn value(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    args.next()
        .ok_or_else(|| format!("{flag} requires an argument\n{USAGE}"))
}
