use super::{Message, Sender};
use libui::controls::{
    Table, TableDataSource, TableModel, TableParameters, TableValue, TableValueType,
};
use std::{cell::RefCell, rc::Rc};
use txtreader_core::{Action, Screen};

#[derive(Default)]
struct Items(Vec<[String; 2]>);

impl TableDataSource for Items {
    fn num_columns(&mut self) -> i32 {
        2
    }
    fn num_rows(&mut self) -> i32 {
        self.0.len() as i32
    }
    fn column_type(&mut self, _: i32) -> TableValueType {
        TableValueType::String
    }
    fn cell(&mut self, column: i32, row: i32) -> TableValue {
        TableValue::String(
            self.0
                .get(row as usize)
                .and_then(|row| row.get(column as usize))
                .cloned()
                .unwrap_or_default(),
        )
    }
    fn set_cell(&mut self, _: i32, _: i32, _: TableValue) {}
}

pub struct Navigation {
    pub table: Table,
    #[cfg(target_os = "linux")]
    menu_id: std::ffi::c_ulong,
    items: Rc<RefCell<Items>>,
    model: Rc<RefCell<TableModel>>,
}

impl Navigation {
    pub fn new(tx: &Sender<Message>) -> Self {
        let items = Rc::new(RefCell::new(Items::default()));
        let model = Rc::new(RefCell::new(TableModel::new(items.clone())));
        let mut table = Table::new(TableParameters::new(model.clone()));
        table.append_text_column("目录", 0, Table::COLUMN_READONLY);
        table.set_header_visible(false);
        #[cfg(target_os = "linux")]
        let menu_id = super::gtk_recent::install_list(&table, tx);
        let tx = tx.clone();
        table.on_row_clicked(move |_, row| {
            if let Ok(index) = usize::try_from(row) {
                let _ = tx.send(Message::Act(Action::Item(index)));
            }
        });
        Self {
            table,
            #[cfg(target_os = "linux")]
            menu_id,
            items,
            model,
        }
    }

    pub fn update(&mut self, screen: &Screen, old: Option<&Screen>) {
        let changed = old.is_none_or(|o| o.items_revision != screen.items_revision);
        #[cfg(target_os = "linux")]
        if old.is_some_and(|s| s.tab == txtreader_core::Tab::Marks)
            != (screen.tab == txtreader_core::Tab::Marks)
        {
            super::gtk_recent::set_marks(
                &self.table,
                self.menu_id,
                screen.tab == txtreader_core::Tab::Marks,
            );
        }
        if changed {
            // 每条通知都会同步查询行数，先释放可变借用再通知原生视图。
            let len = self.items.borrow().0.len();
            let model = self.model.borrow();
            for i in (screen.items.len()..len).rev() {
                self.items.borrow_mut().0.pop();
                model.notify_row_deleted(i as i32);
            }
            for (i, title) in screen.items.iter().enumerate() {
                let hint = screen.item_hints[i]
                    .replace('\0', " ")
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;");
                let title = [title.replace('\0', " "), hint];
                if i < len {
                    self.items.borrow_mut().0[i] = title;
                    model.notify_row_changed(i as i32);
                } else {
                    self.items.borrow_mut().0.push(title);
                    model.notify_row_inserted(i as i32);
                }
            }
        }
        if changed || old.is_none_or(|o| o.selected != screen.selected) {
            let selection = screen.selected.into_iter().map(|i| i as i32).collect();
            self.table.set_selection(&selection);
        }
    }
}
