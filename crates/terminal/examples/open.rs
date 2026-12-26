//! Try the user's terminal: `cargo run -p terminal --example open -- top`.

fn main() {
    let command: Vec<_> = std::env::args_os().skip(1).collect();
    if command.is_empty() {
        println!("Would use {:?}", terminal::find());
        println!("This program is {:?}", terminal::this_program());
        return;
    }
    match terminal::open("Wavelab Solver console", &command) {
        Ok(used) => {
            println!("Opened {} ({})", used.name, used.found);
            if let Some(remark) = used.remark {
                println!("{remark}");
            }
        }
        Err(why) => {
            eprintln!("{why}");
            std::process::exit(1);
        }
    }
}
