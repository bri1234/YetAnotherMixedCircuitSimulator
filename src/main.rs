//! CLI for checking projects and producing result directories.
#![forbid(unsafe_code)]
use std::{
    path::Path,
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use yacs::input::Job;
/// Validate the request, attach the interrupt flag and translate failures to exit codes.
fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let mut code = 2;
    let result = (|| -> anyhow::Result<()> {
        if let [verb, lib, name] = args.as_slice()
            && verb == "vectors"
        {
            let doc = yacs::input::read(Path::new(lib), "model")?;
            return yacs::logic::vectors(&doc["functions"][name], &mut std::io::stdout().lock());
        }
        if let [verb, source, dir] = args.as_slice()
            && verb == "refresh"
        {
            let delta = yacs::kicad::refresh(Path::new(source), Path::new(dir))?;
            println!("Changed components: {delta:?}");
            return Ok(());
        }
        if let [verb, source, option, output] = args.as_slice()
            && verb == "import"
            && option == "--out"
        {
            let path = Path::new(source);
            if yacs::spice::supports(path) {
                let project = yacs::spice::Project::read(path)?;
                project.save(Path::new(output))?;
                if let Some(layout) = project.ltspice_layout() {
                    for mapping in &layout.mappings {
                        eprintln!("LTspice → YACS: {mapping}")
                    }
                } else if project.uses_approximation() {
                    eprintln!(
                        "SPICE import uses approximate static YACS semiconductor models at 27 °C."
                    );
                }
                println!(
                    "Imported: {}",
                    Path::new(output).join("simulation.yacs_sim").display()
                );
                return Ok(());
            }
            return yacs::kicad::import_project(path, Path::new(output));
        }
        anyhow::ensure!(
            matches!(args.as_slice(),[cmd,_] if cmd=="check")
                || matches!(args.as_slice(),[cmd,_,opt,_] if cmd=="run"&&opt=="--out"),
            "Usage: yacs check JOB | yacs run JOB --out DIR | yacs import SCH_XML_SPICE_OR_ASC --out DIR | yacs refresh SCH_OR_XML DIR | yacs vectors LIB FUNC"
        );
        let job = Job::load(Path::new(&args[1]))?;
        let simulation = yacs::Simulation::prepare(&job)?;
        if args[0] == "check" {
            println!("OK: {}", job.circuit_file.display());
            return Ok(());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed))?;
        code = 3;
        simulation.execute(Path::new(&args[3]), cancel.as_ref())?;
        println!("Completed: {}", args[3]);
        Ok(())
    })();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:#}");
            if error.is::<std::io::Error>() {
                code = 4
            }
            if matches!(
                error.downcast_ref::<yacs::SimulationError>(),
                Some(yacs::SimulationError::Cancelled)
            ) {
                code = 130
            }
            ExitCode::from(code)
        }
    }
}
