//! A list model that only knows how many rows there are. The rows' content
//! stays where it is, so a folder with a million files costs nothing extra.

use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use std::cell::Cell;

mod inner {
    use super::*;
    use gtk::gio;
    #[derive(Default)]
    pub struct Rows(pub Cell<u32>);
    #[glib::object_subclass]
    impl ObjectSubclass for Rows {
        const NAME: &'static str = "BifoldRows";
        type Type = super::Rows;
        type Interfaces = (gio::ListModel,);
    }
    impl ObjectImpl for Rows {}
    impl ListModelImpl for Rows {
        fn item_type(&self) -> glib::Type {
            glib::Object::static_type()
        }
        fn n_items(&self) -> u32 {
            self.0.get()
        }
        fn item(&self, i: u32) -> Option<glib::Object> {
            (i < self.0.get()).then(|| glib::BoxedAnyObject::new(i).upcast())
        }
    }
}
glib::wrapper! {
    pub struct Rows(ObjectSubclass<inner::Rows>) @implements gtk::gio::ListModel;
}
impl Rows {
    pub fn new() -> Rows {
        glib::Object::new()
    }
    /// Rows come and go at the end; what the others show is drawn again by
    /// their owner. So the list does not jump.
    pub fn resize(&self, n: usize) {
        let n = u32::try_from(n).unwrap_or(u32::MAX - 1);
        let old = self.imp().0.replace(n);
        let same = old.min(n);
        if old != n {
            self.items_changed(same, old - same, n - same);
        }
    }
}
