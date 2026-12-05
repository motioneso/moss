//! Test-only driver for the phase 8 pending-jobs proof: maps one scratch database's pg-boss
//! rows and prints the report counts as JSON. Never point it at a real install.
fn main() {
    let url = std::env::var("FIXTURE_ADMIN_URL").expect("FIXTURE_ADMIN_URL");
    let installation = std::env::args().nth(1).expect("installation");
    let mut client = postgres::Client::connect(&url, postgres::NoTls).expect("connect");
    match moss_backup::import::pending::map(&mut client, &installation) {
        Ok(report) => println!("{report}"),
        Err(error) => {
            eprintln!("map failed: {}", error.code());
            std::process::exit(1);
        }
    }
}
