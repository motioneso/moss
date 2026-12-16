//! Test VM helper. Seals one API key the way the server stores AI provider credentials.
//! The AI secret comes from the environment, the API key from standard input, and the sealed
//! JSON goes to standard output. Used only to plant a provider for the parity runner.
use safety_core::secret::{Secret, SecretCipher, SecretFields};
use std::io::Read;

fn main() {
    let env = std::env::vars().collect();
    let cipher = SecretCipher::ai(&env).expect("JARVIS_AI_SECRET_KEY is missing or invalid");
    let mut key = String::new();
    std::io::stdin().read_to_string(&mut key).unwrap();
    let sealed = cipher.seal(&SecretFields::new().with("apiKey", Secret::new(key.trim())));
    println!("{sealed}");
}
