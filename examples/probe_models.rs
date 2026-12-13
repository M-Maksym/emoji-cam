use ort::session::Session;
fn main() -> anyhow::Result<()> {
    let env = ort::init().with_name("probe").build()?;
    for f in std::fs::read_dir(std::env::args().nth(1).unwrap_or("assets/models".into()))? {
        let p = f?.path();
        if p.extension().map(|e| e == "onnx") != Some(true) {
            continue;
        }
        let s = Session::builder(&env)?.commit_from_file(&p)?;
        println!("== {}", p.display());
        for i in s.inputs() {
            println!("  in  {} {:?}", i.name(), i.dtype());
        }
        for o in s.outputs() {
            println!("  out {} {:?}", o.name(), o.dtype());
        }
    }
    Ok(())
}
