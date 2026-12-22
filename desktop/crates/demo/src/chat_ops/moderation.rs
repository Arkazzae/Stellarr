use super::*;
use stellarr_client::chat_ops::moderation::View;
impl Tools {
    pub(super) fn moderation(&mut self, view: View) {
        match view {
            // Only the server settings sheet reads these lists, and it takes
            // its own answers first.
            View::Members(..) | View::Invites(_) | View::Created(_) | View::Bans(_) => {}
            // What was asked for is done, and its card closes.
            View::Done | View::ChannelDeleted => *self = Self::default(),
        }
    }
}
