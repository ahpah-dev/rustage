mod app;
mod app_render;
mod theme;

use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use rustage::Project;
use rustage::video::VideoOptions;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("rustage: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first().map(String::as_str) else {
        return launch(None, None);
    };
    match command {
        "-h" | "--help" | "help" => {
            print_help();
            Ok(())
        }
        "-V" | "--version" => {
            println!("rustage {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "demo" => {
            let path = args
                .get(1)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("rustage-demo.rustage"));
            Project::demo()
                .save(&path)
                .map_err(|error| error.to_string())?;
            println!("Wrote demo project to {}", path.display());
            Ok(())
        }
        "validate" => {
            let path = required_path(&args, 1, "validate <PROJECT.rustage>")?;
            let project = Project::load(&path).map_err(|error| error.to_string())?;
            let elements: usize = project
                .slides
                .iter()
                .map(|slide| slide.elements.len())
                .sum();
            println!(
                "Valid: {} | {} slides | {} elements | {:.2}s | {}x{} @ {} fps",
                project.name,
                project.slides.len(),
                elements,
                project.total_duration(),
                project.width,
                project.height,
                project.fps
            );
            Ok(())
        }
        "export" => {
            let input = required_path(&args, 1, "export <PROJECT.rustage> <OUTPUT.avi> [options]")?;
            let output =
                required_path(&args, 2, "export <PROJECT.rustage> <OUTPUT.avi> [options]")?;
            rustage::video::validate_export_paths(&input, &output)
                .map_err(|error| error.to_string())?;
            let project = Project::load(&input).map_err(|error| error.to_string())?;
            let mut options = VideoOptions {
                width: 640,
                height: 360,
                fps: project.fps,
                jpeg_quality: 80,
            };
            parse_export_options(&args[3..], &mut options)?;
            let mut last_percent = 0usize;
            rustage::video::export_video_to_path(&project, &output, options, |progress| {
                let percent = progress
                    .frame
                    .saturating_mul(100)
                    .checked_div(progress.total_frames)
                    .unwrap_or(100);
                if percent >= last_percent + 5 || progress.frame == progress.total_frames {
                    print!(
                        "\rExporting frame {}/{} ({percent}%)",
                        progress.frame, progress.total_frames
                    );
                    let _ = std::io::stdout().flush();
                    last_percent = percent;
                }
            })
            .map_err(|error| error.to_string())?;
            println!("\nWrote {}", output.display());
            Ok(())
        }
        "open" => {
            let path = required_path(&args, 1, "open <PROJECT.rustage>")?;
            let project = Project::load(&path).map_err(|error| error.to_string())?;
            launch(Some(project), Some(path))
        }
        _ if args.len() == 1 => {
            let path = PathBuf::from(command);
            let project = Project::load(&path).map_err(|error| error.to_string())?;
            launch(Some(project), Some(path))
        }
        _ => Err(format!("Unknown command: {command}\n\n{}", help_text())),
    }
}

fn launch(project: Option<Project>, source_path: Option<PathBuf>) -> Result<(), String> {
    app::run(project, source_path).map_err(|error| error.to_string())
}

fn required_path(args: &[String], index: usize, usage: &str) -> Result<PathBuf, String> {
    args.get(index)
        .map(PathBuf::from)
        .ok_or_else(|| format!("Usage: rustage {usage}"))
}

fn parse_export_options(args: &[String], options: &mut VideoOptions) -> Result<(), String> {
    let mut index = 0;
    while index < args.len() {
        let flag = args[index].as_str();
        let value = args
            .get(index + 1)
            .ok_or_else(|| format!("Missing value after {flag}"))?;
        match flag {
            "--width" => options.width = parse_number(flag, value)?,
            "--height" => options.height = parse_number(flag, value)?,
            "--fps" => options.fps = parse_number(flag, value)?,
            "--quality" => options.jpeg_quality = parse_number(flag, value)?,
            _ => return Err(format!("Unknown export option: {flag}")),
        }
        index += 2;
    }
    Ok(())
}

fn parse_number<T: std::str::FromStr>(flag: &str, value: &str) -> Result<T, String> {
    value
        .parse()
        .map_err(|_| format!("Invalid numeric value for {flag}: {value}"))
}

fn print_help() {
    println!("{}", help_text());
}

fn help_text() -> &'static str {
    "Rustage — pure-Rust slides, animation, video, and 2D games\n\n\
Usage:\n\
  rustage                         Launch the desktop studio with the demo\n\
  rustage <PROJECT.rustage>       Open a project in the desktop studio\n\
  rustage open <PROJECT.rustage>  Open a project in the desktop studio\n\
  rustage demo [OUTPUT]           Write the demo project (default: rustage-demo.rustage)\n\
  rustage validate <PROJECT>      Validate and summarize a project\n\
  rustage export <PROJECT> <AVI> [options]\n\
                                  Export a real MJPEG AVI without FFmpeg\n\n\
Export options:\n\
  --width <PIXELS>                Output width (default: 640)\n\
  --height <PIXELS>               Output height (default: 360)\n\
  --fps <FRAMES>                  Frames per second (default: project fps)\n\
  --quality <1-100>               JPEG quality (default: 80)\n\n\
Desktop controls:\n\
  F1: shortcuts/display | Ctrl/Cmd+S/O/N: save/open/new\n\
  Ctrl/Cmd+Z: undo | Ctrl/Cmd+Shift+Z or Y: redo\n\
  Ctrl/Cmd+D: duplicate element | Delete/Backspace: delete element\n\
  F5: present | F6: play | Esc: leave presentation/play or cancel dialog\n\
  Present: Right/Space/Enter: next | Left: previous\n\
  Play: A/D or arrows: move | Space/W/Up: jump | R: reset"
}
