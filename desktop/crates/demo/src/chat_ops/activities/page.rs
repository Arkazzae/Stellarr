//! A package page, which the engine renders in a helper process beside the
//! app: what the web client's `ActivityFrame` shows, with the host page
//! framing the activity. The body only shows the helper's picture and
//! passes input on; a pump thread owns the helper (`pump`), and what the
//! page asks of the room goes to the room task through `Caller`, so the
//! account's session never enters the engine. Where no engine is installed
//! a page says it cannot run here.

mod keys;
mod pump;
mod setup;

pub(crate) use setup::Setup;
