//! A question that goes on while its loop waits for another answer.
use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll},
};
use tokio::task::JoinHandle;

/// The answer to come. A future the loop only looks at between two commands
/// stands still while a command waits for the server: its connection is open
/// and says nothing, and its time runs out unasked. A task of its own goes
/// on. Dropped, it is asked no more.
pub(crate) struct Beside<T>(JoinHandle<T>);

impl<T: Send + 'static> Beside<T> {
    pub fn ask(question: impl Future<Output = T> + Send + 'static) -> Self {
        Self(tokio::spawn(question))
    }
}
impl<T> Future for Beside<T> {
    type Output = T;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        // Only a drop ends it early, so what is left is its own panic.
        let done = std::task::ready!(Pin::new(&mut self.0).poll(cx));
        Poll::Ready(done.unwrap_or_else(|error| std::panic::resume_unwind(error.into_panic())))
    }
}
impl<T> Drop for Beside<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}
