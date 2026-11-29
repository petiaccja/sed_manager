use sed_manager_gui_slint as ui;

//------------------------------------------------------------------------------
// Toasts
//------------------------------------------------------------------------------

use std::fmt::Display;

use crate::command_::{Command, Update, UpdateContext, UpdateGeneral};

pub struct Toast<Title: Display, Message: Display> {
    title: Title,
    message: Message,
    level: ui::ToastLevel,
}

impl<Title: Display, Message: Display> Toast<Title, Message> {
    pub fn success(title: Title, message: Message) -> Self {
        Self { title, message, level: ui::ToastLevel::Success }
    }

    pub fn warning(title: Title, message: Message) -> Self {
        Self { title, message, level: ui::ToastLevel::Warning }
    }

    pub fn error(title: Title, message: Message) -> Self {
        Self { title, message, level: ui::ToastLevel::Error }
    }
}

impl<Title: Display, Message: Display> UpdateGeneral for Toast<Title, Message> {
    fn apply(self: Box<Self>, ctx: &mut UpdateContext) {
        ctx.toast(self.title, self.message, self.level);
    }
}

impl<Title, Message> Into<Update> for Toast<Title, Message>
where
    Title: Display + Send + 'static,
    Message: Display + Send + 'static,
{
    fn into(self) -> Update {
        Update::general(self)
    }
}

//------------------------------------------------------------------------------
// Follow-up commands
//------------------------------------------------------------------------------

pub struct NextCommand {
    pub command: Command,
}

impl UpdateGeneral for NextCommand {
    fn apply(self: Box<Self>, ctx: &mut UpdateContext) {
        ctx.enqueue(self.command)
    }
}

impl Into<Update> for NextCommand {
    fn into(self) -> Update {
        Update::general(self)
    }
}
