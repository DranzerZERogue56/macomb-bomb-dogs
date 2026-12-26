//! Sending email. Phase 2 has no email service (nothing signed up for), so
//! emails are printed to the console on a developer's computer, or captured
//! in tests. Production refuses to start without a real service (Phase 5).
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingEmail {
    pub to: String,
    pub subject: String,
    pub body: String,
}

#[derive(Clone, Debug)]
pub enum Mailer {
    /// Dev only: prints emails (including their links) to the console.
    Console,
    /// Tests: keeps emails in memory so tests can read the links.
    Capture(Arc<Mutex<Vec<OutgoingEmail>>>),
}

impl Mailer {
    pub async fn send(&self, email: OutgoingEmail) -> Result<(), String> {
        match self {
            Mailer::Console => {
                println!(
                    "\n---- EMAIL (dev only, not sent) ----\nTo: {}\nSubject: {}\n\n{}\n------------------------------------\n",
                    email.to, email.subject, email.body
                );
                Ok(())
            }
            Mailer::Capture(store) => {
                store
                    .lock()
                    .map_err(|_| "mail store poisoned".to_owned())?
                    .push(email);
                Ok(())
            }
        }
    }
}
