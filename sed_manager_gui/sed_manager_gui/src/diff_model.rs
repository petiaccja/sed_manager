//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::cell::{Ref, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use slint::{Model, ModelNotify, ModelRc, ModelTracker as _};

/// A model that lets you alter its content while remembering the initial state.
/// You can restore the model to its initial state at any time via [`discard`],
/// or you can commit the current state so that it becomes the new initial state
/// via [`commit`].
///
/// This model is useful for situations where the GUI updates the model, and it
/// has to be written back to the device, but only when it actually changed. It
/// can also be used to prompt the user if they have uncommitted changes they are
/// about to discard.
///
/// The committed state is available as a model too via [`CommittedModel`],
/// which is useful for displaying what's on the device elsewhere in the GUI,
/// unaffected by the edits.
///
/// [`discard`]: Self::discard
/// [`commit`]: Self::commit
pub struct DiffModel<T> {
    committed: RefCell<Vec<T>>,
    current: RefCell<Vec<T>>,
    committed_notify: ModelNotify,
    current_notify: ModelNotify,
    is_dirty: AtomicBool,
}

impl<T> DiffModel<T> {
    pub fn new(data: Vec<T>) -> Self
    where
        T: Clone,
    {
        Self {
            committed: data.clone().into(),
            current: data.into(),
            committed_notify: ModelNotify::default(),
            current_notify: ModelNotify::default(),
            is_dirty: false.into(),
        }
    }

    pub fn is_any_dirty(&self) -> bool {
        self.current_notify.track_row_count_changes();
        (0..self.current.borrow().len()).for_each(|row| self.current_notify.track_row_data_changes(row));
        self.is_dirty.load(Ordering::Relaxed)
    }

    pub fn is_individual_dirty(&self, index: usize) -> bool
    where
        T: PartialEq,
    {
        self.current_notify.track_row_count_changes();
        self.current_notify.track_row_data_changes(index);
        self.committed.borrow().get(index) != self.current.borrow().get(index)
    }

    pub fn discard(&self)
    where
        T: Clone,
    {
        *self.current.borrow_mut() = self.committed.borrow().clone();
        self.is_dirty.store(false, Ordering::Relaxed);
        self.current_notify.reset();
    }

    #[allow(unused)]
    pub fn commit(&self)
    where
        T: Clone,
    {
        *self.committed.borrow_mut() = self.current.borrow().clone();
        self.is_dirty.store(false, Ordering::Relaxed);
        self.committed_notify.reset();
    }

    pub fn committed(&self) -> Ref<'_, Vec<T>> {
        self.committed.borrow()
    }
}

/// A read-only model of the committed state of a [`DiffModel`]. It only changes
/// when the [`DiffModel`] is committed, and the edits in between are not visible.
pub struct CommittedModel<T>(Rc<DiffModel<T>>);

impl<T> CommittedModel<T> {
    pub fn new(diff_model: Rc<DiffModel<T>>) -> Self {
        Self(diff_model)
    }
}

impl<T> Model for CommittedModel<T>
where
    T: Clone + 'static,
{
    type Data = T;

    fn row_count(&self) -> usize {
        self.0.committed.borrow().len()
    }

    fn row_data(&self, row: usize) -> Option<Self::Data> {
        self.0.committed.borrow().get(row).cloned()
    }

    fn model_tracker(&self) -> &dyn slint::ModelTracker {
        &self.0.committed_notify
    }

    fn as_any(&self) -> &dyn core::any::Any {
        self
    }
}

/// Returns whether the contents of the `model` have changed compared to the
/// initial contents.
///
/// # Notes
///
/// If the model is not tracking changes, it's always considered dirty and
/// true is returned.
pub fn is_any_dirty<T: 'static>(model: ModelRc<T>) -> bool {
    if let Some(diff_model) = model.as_any().downcast_ref::<DiffModel<T>>() {
        diff_model.is_any_dirty()
    } else {
        true
    }
}

/// Returns whether the row at `index` of the `model` has changed compared to
/// the initial contents.
///
/// # Notes
///
/// If the model is not tracking changes, it's always considered dirty and
/// true is returned.
pub fn is_individual_dirty<T: PartialEq + 'static>(index: i32, model: ModelRc<T>) -> bool {
    if let Some(diff_model) = model.as_any().downcast_ref::<DiffModel<T>>() {
        diff_model.is_individual_dirty(index as usize)
    } else {
        true
    }
}

/// Discards the changes in the contents of the `model`.
///
/// # Notes
///
/// If the model is not tracking changes, it returns false to signal that
/// discarding changes failed.
pub fn discard<T: Clone + 'static>(model: ModelRc<T>) -> bool {
    if let Some(diff_model) = model.as_any().downcast_ref::<DiffModel<T>>() {
        diff_model.discard();
        true
    } else {
        false
    }
}

impl<T> From<Vec<T>> for DiffModel<T>
where
    T: Clone,
{
    fn from(value: Vec<T>) -> Self {
        Self::new(value)
    }
}

impl<T> Model for DiffModel<T>
where
    T: Clone + PartialEq + 'static,
{
    type Data = T;

    fn row_count(&self) -> usize {
        self.current.borrow().len()
    }

    fn row_data(&self, row: usize) -> Option<Self::Data> {
        self.current.borrow().get(row).cloned()
    }

    fn set_row_data(&self, row: usize, data: Self::Data) {
        let mut current = self.current.borrow_mut();
        if let Some(value) = current.get_mut(row)
            && value != &data
        {
            *value = data;
            self.is_dirty.store(*current != *self.committed.borrow(), Ordering::Relaxed);
            // Must drop all mutable borrows before notify is called, or else
            // it will panic as notify also seems to borrow.
            drop(current);
            self.current_notify.row_changed(row);
        }
    }

    fn model_tracker(&self) -> &dyn slint::ModelTracker {
        &self.current_notify
    }

    fn as_any(&self) -> &dyn core::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn committed_rows<T: Clone + 'static>(model: &CommittedModel<T>) -> Vec<T> {
        model.iter().collect()
    }

    #[test]
    fn committed_model_initial_data() {
        let value = Rc::new(DiffModel::from(vec![1, 2, 3]));
        let committed = CommittedModel::new(value.clone());
        assert_eq!(committed_rows(&committed), vec![1, 2, 3]);
    }

    #[test]
    fn committed_model_ignores_edits() {
        let value = Rc::new(DiffModel::from(vec![1, 2, 3]));
        let committed = CommittedModel::new(value.clone());
        value.set_row_data(1, 5);
        assert_eq!(committed_rows(&committed), vec![1, 2, 3]);
        value.discard();
        assert_eq!(committed_rows(&committed), vec![1, 2, 3]);
    }

    #[test]
    fn committed_model_follows_commit() {
        let value = Rc::new(DiffModel::from(vec![1, 2, 3]));
        let committed = CommittedModel::new(value.clone());
        value.set_row_data(1, 5);
        value.commit();
        assert_eq!(committed_rows(&committed), vec![1, 5, 3]);
    }

    #[test]
    fn initially_not_dirty() {
        let value = DiffModel::from(vec![1, 2, 3]);
        assert!(!value.is_any_dirty());
    }

    #[test]
    fn row_count() {
        let value = DiffModel::from(vec![1, 2, 3]);
        assert_eq!(value.row_count(), 3);
    }

    #[test]
    fn set_row_data_makes_dirty() {
        let value = DiffModel::from(vec![1, 2, 3]);
        value.set_row_data(1, 5);
        assert!(value.is_any_dirty());
    }

    #[test]
    fn set_row_data_changes_value() {
        let value = DiffModel::from(vec![1, 2, 3]);
        value.set_row_data(1, 5);
        assert_eq!(value.row_data(1), Some(5));
    }

    #[test]
    fn discard_restores_data() {
        let value = DiffModel::from(vec![1, 2, 3]);
        value.set_row_data(1, 5);
        value.discard();
        assert_eq!(value.row_data(1), Some(2));
    }

    #[test]
    fn commit_makes_not_dirty() {
        let value = DiffModel::from(vec![1, 2, 3]);
        value.set_row_data(1, 5);
        value.commit();
        assert_eq!(value.row_data(1), Some(5));
        assert!(!value.is_any_dirty());
    }
}
