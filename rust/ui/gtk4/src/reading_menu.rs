use super::{Message, action};
use gtk4::{self as gtk, gdk, prelude::*};
use std::sync::mpsc::Sender;
use txtreader_core::{Action, Screen, Tab, commands::mark_label, history::bookmark_slot};

pub fn install(body: &gtk::TextView, tx: Sender<Message>) {
    let click = gtk::GestureClick::new();
    click.set_button(gdk::BUTTON_SECONDARY);
    click.set_propagation_phase(gtk::PropagationPhase::Capture);
    click.connect_pressed(move |gesture, _, x, y| {
        gesture.set_state(gtk::EventSequenceState::Claimed);
        let _ = tx.send(Message::Context(x as i32, y as i32));
    });
    body.add_controller(click);
}

pub fn show(body: &gtk::TextView, screen: &Screen, tx: &Sender<Message>, x: i32, y: i32) {
    if !screen.loaded {
        return;
    }
    let (_, by) = body.window_to_buffer_coords(gtk::TextWindowType::Widget, x, y);
    let buffer = body.buffer();
    let menu = gtk::Popover::new();
    menu.set_parent(body);
    menu.set_pointing_to(Some(&gdk::Rectangle::new(x, y, 1, 1)));
    let buttons = gtk::Box::new(gtk::Orientation::Vertical, 2);
    if buffer.has_selection() {
        let copy = gtk::Button::with_label("复制");
        let clipboard = body.clipboard();
        let selection = buffer.clone();
        copy.connect_clicked(move |_| selection.copy_clipboard(&clipboard));
        buttons.append(&copy);
    }
    let (mut start, top) = body.line_at_y(by);
    if by >= top && by < top + body.line_yrange(&start).1 {
        loop {
            let mut next = start;
            if !body.forward_display_line(&mut next)
                || body.iter_location(&next).y() > by
                || next == start
            {
                break;
            }
            start = next;
        }
        let mut end = start;
        if !start.ends_line() {
            body.forward_display_line_end(&mut end);
        }
        let from = buffer.text(&buffer.start_iter(), &start, true).len();
        let line = from..from + buffer.text(&start, &end, true).trim_end_matches('\n').len();
        if line.start < screen.body.len() {
            let marked = bookmark_slot(&screen.bookmarks, line.clone()).is_ok();
            action(
                &buttons,
                tx,
                mark_label(marked),
                Action::ToggleMarkAt {
                    line,
                    revision: screen.body_revision,
                },
            );
        }
    }
    action(&buttons, tx, "书签列表", Action::Tab(Tab::Marks));
    let mut child = buttons.first_child();
    while let Some(widget) = child {
        child = widget.next_sibling();
        let weak = menu.downgrade();
        widget
            .downcast::<gtk::Button>()
            .unwrap()
            .connect_clicked(move |_| {
                if let Some(menu) = weak.upgrade() {
                    menu.popdown();
                }
            });
    }
    menu.set_child(Some(&buttons));
    menu.connect_closed(|popup| popup.unparent());
    menu.popup();
}

pub fn bookmark_menu(list: &gtk::ListBox, delete: &gtk::Button, tx: Sender<Message>) {
    let click = gtk::GestureClick::new();
    click.set_button(gdk::BUTTON_SECONDARY);
    click.set_propagation_phase(gtk::PropagationPhase::Capture);
    let delete = delete.clone();
    click.connect_pressed(move |gesture, _, x, y| {
        let Some(list) = gesture.widget().and_downcast::<gtk::ListBox>() else {
            return;
        };
        let Some(row) = list.row_at_y(y as i32).filter(|_| delete.is_visible()) else {
            return;
        };
        gesture.set_state(gtk::EventSequenceState::Claimed);
        let menu = gtk::Popover::new();
        menu.set_parent(&row);
        menu.set_pointing_to(Some(&gdk::Rectangle::new(
            x as i32,
            y as i32 - row.allocation().y(),
            1,
            1,
        )));
        let remove = gtk::Button::with_label("删除书签");
        let tx = tx.clone();
        let weak = menu.downgrade();
        let index = row.index() as usize;
        remove.connect_clicked(move |_| {
            if let Some(menu) = weak.upgrade() {
                menu.popdown();
                let _ = tx.send(Message::Act(Action::DeleteMarkAt(index)));
            }
        });
        menu.set_child(Some(&remove));
        menu.connect_closed(|popup| popup.unparent());
        menu.popup();
    });
    list.add_controller(click);
}
